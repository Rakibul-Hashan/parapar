//! Whole engines talking over real encrypted sockets, with fake desktops.
use parapar::clipboard::{Content, Format};
use parapar::engine::{Engine, Pairing};
use parapar::geometry::{Point, Rect, Screen};
use parapar::layout::NodeId;
use parapar::platform::{InputEvent, Platform, PointerCommand};
use parapar::protocol::{Button, Key};
use parapar::scan::DeviceKind;
use parapar::settings::Settings;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
enum Seen {
    Pointer(PointerCommand),
    Move(Point),
    Button(Button, bool),
    Key(u16, bool),
}

struct Desktop {
    size: (i32, i32),
    seen: Mutex<Vec<Seen>>,
    clipboard: Mutex<(u32, Option<Content>)>,
}

impl Desktop {
    fn record(&self, event: Seen) {
        self.seen.lock().unwrap().push(event);
    }
    fn has(&self, event: Seen) -> bool {
        self.seen.lock().unwrap().contains(&event)
    }
}

impl Platform for Desktop {
    fn screen(&self) -> Option<Screen> {
        Some(Screen { monitors: vec![Rect { left: 0, top: 0, right: self.size.0, bottom: self.size.1 }] })
    }
    fn is_full_screen_app_active(&self) -> bool {
        false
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
    fn wheel(&self, _: i16, _: i16) {}
    fn key(&self, key: Key, down: bool) {
        self.record(Seen::Key(key.scan, down));
    }
    fn clipboard_version(&self) -> u32 {
        self.clipboard.lock().unwrap().0
    }
    fn read_clipboard(&self) -> Option<Content> {
        self.clipboard.lock().unwrap().1.clone()
    }
    fn write_clipboard(&self, content: &Content) {
        let mut clipboard = self.clipboard.lock().unwrap();
        *clipboard = (clipboard.0 + 1, Some(content.clone()));
    }
    fn device_kind(&self) -> DeviceKind {
        DeviceKind::WindowsLaptop
    }
    fn neighbours(&self) -> Vec<Ipv4Addr> {
        Vec::new()
    }
    fn gateway(&self) -> Option<Ipv4Addr> {
        None
    }
}

/// One simulated computer. Its files are removed at the end.
struct Pc {
    engine: Arc<Engine>,
    desktop: Arc<Desktop>,
    id: NodeId,
    address: String,
    folder: PathBuf,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Pc {
    fn start(name: &str, size: (i32, i32)) -> Pc {
        // Ask the system for a free port, so tests can run side by side.
        let port = TcpListener::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
        let settings = Settings { name: name.into(), port, ..Settings::default() };
        let folder = std::env::temp_dir().join(format!("parapar-pc-{:x}", settings.id));
        let path = folder.join("settings.toml");
        settings.save(&path).unwrap();
        let desktop =
            Arc::new(Desktop { size, seen: Mutex::default(), clipboard: Mutex::new((0, None)) });
        let engine = Engine::new(path, folder.join("received"), desktop.clone(), Box::new(|| ()));
        engine.start();
        Pc { engine, desktop, id: settings.id, address: format!("127.0.0.1:{port}"), folder }
    }

    fn pair_with(&self, other: &Pc) {
        self.engine.pair_with(other.address.clone());
        eventually("PIN prompt", || matches!(self.engine.snapshot().pairing, Pairing::EnterPin { .. }));
        let Pairing::ShowPin { pin, .. } = other.engine.snapshot().pairing else { panic!("no PIN shown") };
        self.engine.enter_pin(pin);
        eventually("connection", || self.sees(other) && other.sees(self));
    }

    fn sees(&self, other: &Pc) -> bool {
        self.engine.snapshot().computers.iter().any(|c| c.placement.id == other.id && c.online)
    }

    fn push(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        let point = |(x, y)| Point { x, y };
        self.engine.handle(InputEvent::Move { current: point(from), to: point(to) })
    }
}

fn eventually(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn text(text: &str) -> Content {
    Content::Formats(vec![(Format::Text, text.encode_utf16().flat_map(u16::to_le_bytes).collect())])
}

const KEY: Key = Key { scan: 30, extended: false, vk: 0x41 };

#[test]
fn either_computer_can_control_the_other() {
    let (desk, laptop) = (Pc::start("desk", (1920, 1080)), Pc::start("laptop", (1280, 720)));
    laptop.pair_with(&desk);

    // The laptop joined, so it sits to the right of the desk.
    assert!(desk.push((1900, 300), (1919, 300)));
    assert!(desk.engine.handle(InputEvent::Key { key: KEY, down: true }));
    eventually("input on the laptop", || {
        laptop.desktop.has(Seen::Move(Point { x: 2, y: 300 })) && laptop.desktop.has(Seen::Key(30, true))
    });
    assert_eq!(laptop.engine.snapshot().controlled_by.as_deref(), Some("desk"));
    desk.push((960, 540), (900, 540));
    assert!(desk.desktop.has(Seen::Pointer(PointerCommand::Unpark(Point { x: 1917, y: 300 }))));
    eventually("release of the held key", || laptop.desktop.has(Seen::Key(30, false)));

    assert!(laptop.push((20, 200), (0, 200)));
    assert!(laptop.engine.handle(InputEvent::Button { button: Button::Right, down: true }));
    eventually("input on the desk", || {
        desk.desktop.has(Seen::Move(Point { x: 1917, y: 200 }))
            && desk.desktop.has(Seen::Button(Button::Right, true))
    });
}

#[test]
fn three_computers_share_one_layout_and_clipboard() {
    let (a, b, c) = (Pc::start("a", (1000, 800)), Pc::start("b", (1000, 800)), Pc::start("c", (1000, 800)));
    b.pair_with(&a);
    c.pair_with(&a);
    // b and c never met; here they find each other by address.
    b.engine.add_address(c.address.clone());
    eventually("b and c connected", || b.sees(&c) && c.sees(&b));

    b.engine.move_computer(c.id, Point { x: 0, y: -900 });
    let position = |pc: &Pc| {
        pc.engine.snapshot().computers.iter().find(|x| x.placement.id == c.id).unwrap().placement.offset
    };
    eventually("same layout", || [&a, &b, &c].iter().all(|pc| position(pc) == Point { x: 0, y: -800 }));

    b.desktop.write_clipboard(&text("সবাই পাবে"));
    eventually("clipboard", || {
        [&a, &c].iter().all(|pc| pc.desktop.read_clipboard() == Some(text("সবাই পাবে")))
    });
    let versions = || [&a, &b, &c].map(|pc| pc.desktop.clipboard_version());
    let before = versions();
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(before, versions(), "nobody echoes it back");
}

#[test]
fn files_and_folders_arrive_intact() {
    let (a, b) = (Pc::start("a", (1000, 800)), Pc::start("b", (1000, 800)));
    b.pair_with(&a);
    let source = a.folder.join("ছবি");
    std::fs::create_dir_all(source.join("empty")).unwrap();
    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
    std::fs::write(source.join("big.bin"), &big).unwrap();
    std::fs::write(source.join("zero"), b"").unwrap();
    std::fs::write(a.folder.join("note.txt"), b"hi").unwrap();

    a.desktop.write_clipboard(&Content::Files(vec![source, a.folder.join("note.txt")]));
    eventually("files", || matches!(b.desktop.read_clipboard(), Some(Content::Files(_))));
    let Some(Content::Files(files)) = b.desktop.read_clipboard() else { unreachable!() };
    assert_eq!(files.len(), 2);
    assert_eq!(std::fs::read(files[0].join("big.bin")).unwrap(), big);
    assert_eq!(std::fs::read(files[0].join("zero")).unwrap(), b"");
    assert!(files[0].join("empty").is_dir());
    assert_eq!(std::fs::read(&files[1]).unwrap(), b"hi");
}

#[test]
fn wrong_pin_does_not_connect_and_leaving_the_group_is_final() {
    let (a, b) = (Pc::start("a", (1000, 800)), Pc::start("b", (1000, 800)));
    b.engine.pair_with(a.address.clone());
    eventually("PIN prompt", || matches!(b.engine.snapshot().pairing, Pairing::EnterPin { .. }));
    let Pairing::ShowPin { pin, .. } = a.engine.snapshot().pairing else { panic!("no PIN shown") };
    b.engine.enter_pin(if pin == "111111" { "222222" } else { "111111" }.into());
    eventually("failure", || matches!(b.engine.snapshot().pairing, Pairing::Failed(_)));
    assert!(!b.sees(&a));
    a.engine.dismiss_pairing();
    b.engine.dismiss_pairing();

    b.pair_with(&a);
    b.engine.leave_group();
    eventually("disconnect", || !a.sees(&b) && b.engine.snapshot().computers.len() == 1);
    std::thread::sleep(Duration::from_secs(6));
    assert!(!a.sees(&b) && !b.sees(&a), "must not reconnect");
}

/// Forwards one address to another and can freeze, like a computer going to sleep.
fn freezable_cable(target: String) -> (String, Arc<Mutex<bool>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let frozen = Arc::new(Mutex::new(false));
    let shared = frozen.clone();
    std::thread::spawn(move || {
        for from in listener.incoming().flatten() {
            let Ok(to) = TcpStream::connect(&target) else { continue };
            for (mut input, mut output) in
                [(from.try_clone().unwrap(), to.try_clone().unwrap()), (to, from)]
            {
                let frozen = shared.clone();
                std::thread::spawn(move || {
                    use std::io::{Read, Write};
                    let mut buffer = [0; 4096];
                    while let Ok(n @ 1..) = input.read(&mut buffer) {
                        while *frozen.lock().unwrap() {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        if output.write_all(&buffer[..n]).is_err() {
                            break;
                        }
                    }
                    let _ = output.shutdown(std::net::Shutdown::Both);
                });
            }
        }
    });
    (address, frozen)
}

#[test]
fn a_frozen_computer_loses_control_and_reconnects() {
    let (a, mut b) = (Pc::start("a", (1000, 800)), Pc::start("b", (1000, 800)));
    let (cable, frozen) = freezable_cable(b.address.clone());
    b.address = cable;
    a.pair_with(&b);
    // b showed the PIN, so a joined it and sits on its right.
    assert!(a.push((20, 300), (0, 300)));
    a.engine.handle(InputEvent::Key { key: KEY, down: true });
    eventually("press", || b.desktop.has(Seen::Key(30, true)));

    *frozen.lock().unwrap() = true;
    eventually("control returns", || {
        a.desktop.has(Seen::Pointer(PointerCommand::Unpark(Point { x: 8, y: 300 })))
    });
    eventually("release", || b.desktop.has(Seen::Key(30, false)));
    *frozen.lock().unwrap() = false;
    eventually("reconnection", || a.sees(&b) && b.sees(&a));
}
