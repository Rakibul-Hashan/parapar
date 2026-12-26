//! Host and peer talking over a real encrypted socket, with fake desktops.
use parapar::geometry::{Point, Rect, Screen, Side};
use parapar::host::Host;
use parapar::net::{secure, Handshake};
use parapar::peer::Peer;
use parapar::platform::{InputEvent, Platform, PointerCommand};
use parapar::protocol::{Button, Key, Message, VERSION};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
enum Seen {
    Pointer(PointerCommand),
    Move(Point),
    Button(Button, bool),
    Wheel(i16, i16),
    Key(u16, bool),
}

struct Desktop {
    size: (i32, i32),
    seen: Mutex<Vec<Seen>>,
    clipboard: Mutex<(u32, String)>,
}

impl Desktop {
    fn new(width: i32, height: i32) -> Arc<Self> {
        Arc::new(Self { size: (width, height), seen: Mutex::default(), clipboard: Mutex::default() })
    }
    fn record(&self, event: Seen) {
        self.seen.lock().unwrap().push(event);
    }
    fn has(&self, event: Seen) -> bool {
        self.seen.lock().unwrap().contains(&event)
    }
    fn copy(&self, text: &str) {
        let mut clipboard = self.clipboard.lock().unwrap();
        *clipboard = (clipboard.0 + 1, text.to_owned());
    }
    fn pasted(&self) -> String {
        self.clipboard.lock().unwrap().1.clone()
    }
}

impl Platform for Desktop {
    fn screen(&self) -> Screen {
        Screen { monitors: vec![Rect { left: 0, top: 0, right: self.size.0, bottom: self.size.1 }] }
    }
    fn pointer(&self, command: PointerCommand) {
        self.record(Seen::Pointer(command));
    }
    fn move_to(&self, point: Point) {
        self.record(Seen::Move(point));
    }
    fn button(&self, button: Button, down: bool) {
        self.record(Seen::Button(button, down));
    }
    fn wheel(&self, dx: i16, dy: i16) {
        self.record(Seen::Wheel(dx, dy));
    }
    fn key(&self, key: Key, down: bool) {
        self.record(Seen::Key(key.scan, down));
    }
    fn clipboard_version(&self) -> u32 {
        self.clipboard.lock().unwrap().0
    }
    fn clipboard_text(&self) -> Option<String> {
        Some(self.pasted())
    }
    fn set_clipboard_text(&self, text: &str) {
        self.copy(text);
    }
}

const KEY: [u8; 32] = [9; 32];
const EDGE: InputEvent =
    InputEvent::Move { current: Point { x: 1900, y: 540 }, to: Point { x: 1919, y: 540 } };

fn eventually(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn start_host() -> (Arc<Host>, Arc<Desktop>, SocketAddr) {
    let desktop = Desktop::new(1920, 1080);
    let host = Host::new("desk".into(), KEY, true, desktop.clone());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = host.clone();
    std::thread::spawn(move || server.serve(listener));
    (host, desktop, address)
}

/// Returns the peer's desktop and a socket handle that can cut its connection.
fn start_peer(address: SocketAddr, name: &str, side: Side) -> (Arc<Desktop>, TcpStream) {
    let desktop = Desktop::new(1280, 720);
    let peer = Peer {
        name: name.into(),
        key: KEY,
        side,
        port: address.port(),
        host_address: None,
        sync_clipboard: true,
        platform: desktop.clone(),
    };
    let stream = TcpStream::connect(address).unwrap();
    let cable = stream.try_clone().unwrap();
    std::thread::spawn(move || peer.connection(stream));
    (desktop, cable)
}

fn key(scan: u16) -> Key {
    Key { scan, extended: false, vk: 0x41 }
}

#[test]
fn input_reaches_the_peer_and_comes_back() {
    let (host, local, address) = start_host();
    let (remote, _cable) = start_peer(address, "laptop", Side::Right);
    eventually("switch", || host.handle(EDGE));
    assert!(local.has(Seen::Pointer(PointerCommand::Park)));

    assert!(host.handle(InputEvent::Key { key: key(30), down: true }));
    assert!(host.handle(InputEvent::Button { button: Button::Left, down: true }));
    assert!(host.handle(InputEvent::Wheel { dx: 0, dy: -120 }));
    eventually("events", || {
        remote.has(Seen::Move(Point { x: 2, y: 360 }))
            && remote.has(Seen::Key(30, true))
            && remote.has(Seen::Button(Button::Left, true))
            && remote.has(Seen::Wheel(0, -120))
    });

    // Ctrl+Alt+Shift+Backspace returns even in the middle of a drag.
    for (scan, vk) in [(29, 0xA2), (56, 0xA4), (42, 0xA0), (14, 0x08)] {
        host.handle(InputEvent::Key { key: Key { scan, extended: false, vk }, down: true });
    }
    // Both were still held when control left.
    eventually("release", || {
        remote.has(Seen::Key(30, false)) && remote.has(Seen::Button(Button::Left, false))
    });
    assert!(local.has(Seen::Pointer(PointerCommand::Unpark(Point { x: 1917, y: 540 }))));
    assert!(!host.handle(InputEvent::Key { key: key(31), down: true }));
}

#[test]
fn a_cut_connection_frees_both_sides() {
    let (host, local, address) = start_host();
    let (remote, cable) = start_peer(address, "laptop", Side::Right);
    eventually("switch", || host.handle(EDGE));
    host.handle(InputEvent::Key { key: key(30), down: true });
    eventually("press", || remote.has(Seen::Key(30, true)));

    cable.shutdown(std::net::Shutdown::Both).unwrap();
    eventually("release", || remote.has(Seen::Key(30, false)));
    eventually("control", || {
        local.has(Seen::Pointer(PointerCommand::Unpark(Point { x: 1917, y: 540 })))
    });
}

#[test]
fn clipboard_reaches_every_computer_without_echo() {
    let (host, local, address) = start_host();
    let (right, _a) = start_peer(address, "laptop", Side::Right);
    let (left, _b) = start_peer(address, "tablet", Side::Left);
    eventually("both connected", || host.handle(EDGE));
    std::thread::sleep(Duration::from_millis(300));

    local.copy("from the host");
    eventually("host copy", || right.pasted() == "from the host" && left.pasted() == "from the host");

    let long = "বাংলা লেখা ".repeat(3000);
    right.copy(&long);
    eventually("peer copy", || local.pasted() == long && left.pasted() == long);

    let versions = [&local, &right, &left].map(|d| d.clipboard_version());
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(versions, [&local, &right, &left].map(|d| d.clipboard_version()), "echo");
}

#[test]
fn a_frozen_peer_loses_control() {
    let (host, local, address) = start_host();
    let stream = TcpStream::connect(address).unwrap();
    let (_receiver, outbox) = secure(stream, &KEY, Handshake::Initiator).unwrap();
    // Says hello, then never answers a ping, like a computer that went to sleep.
    outbox.send(Message::Hello {
        version: VERSION,
        name: "laptop".into(),
        side: Side::Right,
        screen: Desktop::new(1280, 720).screen(),
    });
    eventually("switch", || host.handle(EDGE));
    eventually("control", || {
        local.has(Seen::Pointer(PointerCommand::Unpark(Point { x: 1917, y: 540 })))
    });
}
