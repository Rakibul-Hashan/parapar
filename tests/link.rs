//! Whole engines talking over real encrypted sockets, with fake desktops.
use anyhow::Result;
use parapar::clipboard::{Content, Format};
use parapar::engine::{Engine, Pairing, PhoneUse};
use parapar::geometry::{Point, Rect, Screen};
use parapar::knock::{knock, Answer, Caller};
use parapar::layout::NodeId;
use parapar::platform::{
    Blocked, Capture, ExtraMonitors, InputEvent, Notice, Platform, PointerCommand, Projection, RemoteEvent, RemoteView, Viewer,
    WindowEvent,
};
use parapar::protocol::{Button, Key, Message, PhoneButton, PointerShape};
use parapar::scan::DeviceKind;
use parapar::settings::{GroupKey, Settings};
use parapar::stage::Stage;
use std::io::{BufRead, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "link/remote.rs"]
mod remote;

#[derive(Debug, Clone, PartialEq)]
enum Seen {
    Pointer(PointerCommand),
    Move(Point),
    Button(Button, bool),
    Key(u16, bool),
    Text(String),
}

/// What an open viewer shows, and what its user calls by closing it.
type OpenViewer = (Arc<Mutex<Stage>>, Box<dyn Fn() + Send>);
type PhoneWindow = (Arc<Mutex<Stage>>, Box<dyn Fn(WindowEvent) + Send>);

struct Desktop {
    size: (i32, i32),
    seen: Mutex<Vec<Seen>>,
    clipboard: Mutex<(u32, Option<Content>)>,
    blocked: Mutex<Option<Blocked>>,
    capture_position: Mutex<Option<Point>>,
    viewer: Mutex<Option<OpenViewer>>,
    phone: Mutex<Option<PhoneWindow>>,
    remote: Mutex<Option<remote::Opened>>,
    notice: Arc<Mutex<Option<remote::Sign>>>,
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
    fn blocked(&self) -> Option<Blocked> {
        *self.blocked.lock().unwrap()
    }
    fn button(&self, button: Button, down: bool) {
        self.record(Seen::Button(button, down));
    }
    fn wheel(&self, _: i16, _: i16) {}
    fn key(&self, key: Key, down: bool) {
        self.record(Seen::Key(key.scan, down));
    }
    fn text(&self, text: &str) {
        self.record(Seen::Text(text.into()));
    }
    fn open_phone_window(
        &self,
        stage: Arc<Mutex<Stage>>,
        _: &str,
        events: Box<dyn Fn(WindowEvent) + Send>,
    ) -> Result<Box<dyn Viewer>> {
        *self.phone.lock().unwrap() = Some((stage, events));
        Ok(Box::new(Window))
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
    fn extra_monitors(&self) -> ExtraMonitors {
        ExtraMonitors::Available(1)
    }
    fn open_capture(&self, projection: Projection, size: (u32, u32), position: Point) -> Result<Box<dyn Capture>> {
        let size = match projection {
            Projection::Extend => size,
            Projection::Duplicate => (self.size.0 as u32, self.size.1 as u32),
        };
        *self.capture_position.lock().unwrap() = Some(position);
        Ok(Box::new(Stripes { size, step: 0 }))
    }
    fn open_viewer(&self, stage: Arc<Mutex<Stage>>, closed: Box<dyn Fn() + Send>) -> Result<Box<dyn Viewer>> {
        *self.viewer.lock().unwrap() = Some((stage, closed));
        Ok(Box::new(Window))
    }
    /// A second monitor of half the size is on the left.
    fn open_monitor(&self, number: usize) -> Result<(Box<dyn Capture>, Point)> {
        let (width, height) = (self.size.0 as u32, self.size.1 as u32);
        let (size, x) = if number == 0 { ((width, height), 0) } else { ((width / 2, height / 2), -self.size.0 / 2) };
        Ok((Box::new(Stripes { size, step: 0 }), Point { x, y: 0 }))
    }
    fn open_remote_window(
        &self,
        stage: Arc<Mutex<Stage>>,
        view: RemoteView,
        events: Box<dyn Fn(RemoteEvent) + Send>,
    ) -> Result<Box<dyn Viewer>> {
        *self.remote.lock().unwrap() = Some(remote::Opened { stage, view, events });
        Ok(Box::new(Window))
    }
    fn open_notice(&self, text: &str, _: &str, stop: Box<dyn Fn() + Send>) -> Result<Box<dyn Notice>> {
        *self.notice.lock().unwrap() = Some(remote::Sign { text: text.into(), stop });
        Ok(Box::new(remote::Shown(self.notice.clone())))
    }
}

/// A monitor with a picture that changes all the time.
struct Stripes {
    size: (u32, u32),
    step: u8,
}

impl Capture for Stripes {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn next(&mut self, wait: Duration, image: &mut Vec<u8>) -> Result<bool> {
        std::thread::sleep(wait);
        self.step = self.step.wrapping_add(1);
        image.clear();
        image.resize((self.size.0 * self.size.1 * 4) as usize, self.step);
        Ok(true)
    }
    fn pointer(&mut self) -> Option<Point> {
        Some(Point { x: self.step.into(), y: 7 })
    }
    fn pointer_shape(&mut self) -> Option<PointerShape> {
        (self.step == 1).then(|| PointerShape { width: 2, height: 1, pixels: vec![9; 8] })
    }
}

struct Window;

impl Viewer for Window {
    fn refresh(&self, _: &[Rect]) {}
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
        let desktop = Arc::new(Desktop {
            size,
            seen: Mutex::default(),
            clipboard: Mutex::new((0, None)),
            blocked: Mutex::default(),
            capture_position: Mutex::default(),
            viewer: Mutex::default(),
            phone: Mutex::default(),
            remote: Mutex::default(),
            notice: Arc::default(),
        });
        let engine = Engine::new(path, folder.join("received"), desktop.clone(), Box::new(|| ()));
        engine.start();
        Pc { engine, desktop, id: settings.id, address: format!("127.0.0.1:{port}"), folder }
    }

    fn pair_with(&self, other: &Pc) {
        self.engine.pair_with(other.address.clone());
        eventually("PIN prompt", || {
            matches!(self.engine.snapshot().pairing, Pairing::EnterPin { .. })
                && matches!(other.engine.snapshot().pairing, Pairing::ShowPin { .. })
        });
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

#[test]
fn the_pointer_returns_when_the_other_computer_blocks_it() {
    let (a, b) = (Pc::start("a", (1000, 800)), Pc::start("b", (1000, 800)));
    a.pair_with(&b);
    // Nobody controls it yet, so this changes nothing.
    *b.desktop.blocked.lock().unwrap() = Some(Blocked::ByProgram);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(a.desktop.notice.lock().unwrap().is_none());

    assert!(a.push((20, 300), (0, 300)));
    let home = Seen::Pointer(PointerCommand::Unpark(Point { x: 8, y: 300 }));
    eventually("control returns", || a.desktop.has(home.clone()));
    eventually("reason", || a.desktop.notice.lock().unwrap().as_ref().is_some_and(|sign| sign.text.contains("b shows")));
    eventually("end of control", || b.engine.snapshot().controlled_by.is_none());
    assert!(a.sees(&b) && b.sees(&a), "the connection stays");

    *b.desktop.blocked.lock().unwrap() = None;
    assert!(a.push((20, 300), (0, 300)));
    eventually("control", || b.engine.snapshot().controlled_by.is_some());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(b.engine.snapshot().controlled_by.is_some(), "nothing blocks it any more");
}

#[test]
fn another_computer_becomes_a_monitor_until_either_side_ends_it() {
    let (desk, laptop) = (Pc::start("desk", (640, 400)), Pc::start("laptop", (320, 200)));
    laptop.pair_with(&desk);
    let projection = |pc: &Pc| pc.engine.snapshot().computers.iter().find_map(|c| c.projection);
    let start = || {
        *laptop.desktop.viewer.lock().unwrap() = None;
        desk.engine.start_projection(laptop.id, Projection::Extend);
        eventually("the picture", || {
            let viewer = laptop.desktop.viewer.lock().unwrap();
            viewer.as_ref().is_some_and(|(stage, _)| {
                let stage = stage.lock().unwrap();
                let size = (stage.picture.width, stage.picture.height);
                size == (320, 200) && stage.pointer.is_some_and(|p| p.x > 20) && stage.picture.pixels[0] > 20
            })
        });
    };

    start();
    assert_eq!(projection(&desk), Some((Projection::Extend, true)));
    assert_eq!(laptop.engine.snapshot().showing.as_deref(), Some("desk"));
    // On the right of the main monitor, like in the layout.
    assert_eq!(*desk.desktop.capture_position.lock().unwrap(), Some(Point { x: 640, y: 0 }));
    assert!(!desk.push((600, 100), (639, 100)), "the pointer belongs to the additional monitor");
    desk.engine.stop_projection(laptop.id);
    eventually("the end", || projection(&desk).is_none() && laptop.engine.snapshot().showing.is_none());
    assert_eq!(desk.engine.snapshot().notice, None);

    start();
    let (_, close) = laptop.desktop.viewer.lock().unwrap().take().unwrap();
    close();
    eventually("the end", || projection(&desk).is_none() && laptop.engine.snapshot().showing.is_none());
    assert!(desk.engine.snapshot().notice.unwrap().contains("closed there"));

    start();
    let escape = |down| InputEvent::Key { key: Key { scan: 1, extended: false, vk: 0x1B }, down };
    assert!(laptop.engine.handle(escape(true)));
    eventually("the end", || projection(&desk).is_none() && laptop.engine.snapshot().showing.is_none());
    assert!(!laptop.engine.handle(escape(true)), "Esc works as usual again");

    laptop.engine.update_settings(&Settings { accept_screens: false, ..laptop.engine.settings() });
    desk.engine.start_projection(laptop.id, Projection::Duplicate);
    eventually("the refusal", || projection(&desk).is_none());
    assert!(desk.engine.snapshot().notice.unwrap().contains("switched off"));
    assert!(desk.push((600, 100), (639, 100)), "the pointer can cross again");
}

/// The Java code of the Android app, playing a phone.
struct Phone {
    process: std::process::Child,
    lines: std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
}

impl Phone {
    fn start(port: &str) -> Phone {
        let classes = std::env::var("PARAPAR_CLASSES").expect("android/check.sh sets the class path");
        let mut process = Command::new("java")
            .args(["-cp", &classes, "app.parapar.link.Check", port])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = std::io::BufReader::new(process.stdout.take().unwrap()).lines();
        Phone { process, lines }
    }

    fn tell(&mut self, command: &str) {
        writeln!(self.process.stdin.as_ref().unwrap(), "{command}").unwrap();
    }

    fn next(&mut self) -> String {
        let said = self.lines.next().expect("the phone stopped").unwrap();
        println!("phone: {said}");
        said
    }

    fn expect(&mut self, line: &str) {
        assert_eq!(self.next(), line);
    }

    /// Asks for a PIN and enters it after `change`.
    fn pair(&mut self, pc: &Pc, change: impl Fn(String) -> String) {
        self.tell("pair");
        self.expect("name desk");
        eventually("PIN", || matches!(pc.engine.snapshot().pairing, Pairing::ShowPin { .. }));
        let Pairing::ShowPin { pin, .. } = pc.engine.snapshot().pairing else { panic!("no PIN shown") };
        self.tell(&format!("pin {}", change(pin)));
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
#[ignore = "needs Java; run android/check.sh"]
fn the_android_code_works_with_this_engine() {
    let desk = Pc::start("desk", (640, 400));
    let mut phone = Phone::start(desk.address.rsplit(':').next().unwrap());
    let phones = || desk.engine.snapshot().phones;
    phone.pair(&desk, |pin| if pin == "000000" { "000001".into() } else { "000000".into() });
    phone.expect("refused");
    phone.pair(&desk, |pin| pin);
    phone.expect("paired");

    phone.tell("show");
    let corner = |last: bool| {
        let window = desk.desktop.phone.lock().unwrap();
        let picture = &window.as_ref()?.0.lock().unwrap().picture;
        let start = if last { picture.pixels.len().checked_sub(4)? } else { 0 };
        picture.pixels.get(start..start + 3).map(|p| (p[0] > 240, p[1] < 15, p[2] > 240))
    };
    eventually("the phone's screen", || {
        corner(false) == Some((false, true, true)) && corner(true) == Some((true, true, false))
    });
    assert!(matches!(&phones()[..], [(_, name, PhoneUse::Shown)] if name == "Pixel"));
    let act = |event| desk.desktop.phone.lock().unwrap().as_ref().unwrap().1(event);
    act(WindowEvent::Input(Message::Move(Point { x: -5, y: 300 })));
    phone.expect("input 5 -5 300 false null");
    act(WindowEvent::Input(Message::Wheel { dx: 0, dy: -120 }));
    phone.expect("input 7 0 -120 false null");
    act(WindowEvent::Input(Message::Text("héé".into())));
    phone.expect("input 25 0 0 false héé");
    act(WindowEvent::Input(Message::Key { key: KEY, down: true }));
    phone.expect("input 8 65 0 true null");
    act(WindowEvent::Input(Message::PhoneButton(PhoneButton::Recents)));
    phone.expect("input 26 2 0 false null");
    // Longer than the time after which a silent connection is given up.
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(phones().len(), 1);
    act(WindowEvent::Closed);
    phone.expect("ended The computer ended the connection.");
    eventually("the end", || phones().is_empty());

    phone.tell("control");
    phone.expect("pointer 2x1 9090909");
    phone.expect("picture 640x400");
    phone.tell("input");
    eventually("input from the phone", || {
        let desktop = &desk.desktop;
        desktop.has(Seen::Move(Point { x: 12, y: 34 }))
            && desktop.has(Seen::Button(Button::Left, true))
            && desktop.has(Seen::Text("বাংলা ok".into()))
            && desktop.has(Seen::Key(30, true))
    });
    phone.tell("stop");
    phone.expect("ended without a reason");
    eventually("release of what was held", || {
        desk.desktop.has(Seen::Button(Button::Left, false)) && desk.desktop.has(Seen::Key(30, false))
    });

    // Opened from the PC, without anybody at the phone.
    phone.tell("wait free");
    let port: u16 = phone.next().strip_prefix("waiting ").unwrap().parse().unwrap();
    let known = || desk.engine.snapshot().known_phones;
    eventually("the waiting phone", || !known().is_empty());
    let id = known()[0].0;
    assert_eq!(known(), [(0xFEDC_BA98_7654_3210, "Pixel".to_owned(), false)]);
    desk.engine.open_phone(id);
    phone.expect("opened by desk 127.0.0.1 true");
    assert!(known()[0].2, "it is being opened");
    phone.tell("show");
    eventually("the opened phone", || phones().len() == 1 && known().is_empty());
    act(WindowEvent::Closed);
    phone.expect("ended The computer ended the connection.");
    eventually("the end", || known().len() == 1);
    assert_eq!(desk.engine.snapshot().notice, None);

    // Somebody else on the network, and somebody who asks for another phone.
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let key = desk.engine.settings().group_key;
    let caller = |key| Caller { key, name: "desk", port: 1 };
    assert!(knock(address, id, &caller(&GroupKey([7; 32]))).is_err());
    phone.expect("refused the keys do not match");
    assert_eq!(knock(address, id ^ 1, &caller(&key)).unwrap(), Answer::OtherPhone);

    phone.tell("wait busy");
    phone.next();
    desk.engine.open_phone(id);
    phone.expect("opened by desk 127.0.0.1 true");
    eventually("the reason", || desk.engine.snapshot().notice.is_some_and(|n| n.contains("already")));
    desk.engine.forget_phone(id);
    assert!(known().is_empty());

    desk.engine.update_settings(&Settings { accept_phones: false, ..desk.engine.settings() });
    phone.tell("control");
    phone.expect("ended Phones are switched off in the settings of this computer.");
}
