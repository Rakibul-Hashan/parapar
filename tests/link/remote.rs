//! Teammates who see and control each other's computers.
use super::*;
use parapar::engine::{Dialog, IncomingStage, InternetStatus};

pub struct Opened {
    pub stage: Arc<Mutex<Stage>>,
    pub view: RemoteView,
    pub events: Box<dyn Fn(RemoteEvent) + Send>,
}

pub struct Sign {
    pub text: String,
    pub stop: Box<dyn Fn() + Send>,
}

/// Takes the sign away on drop.
pub struct Shown(pub Arc<Mutex<Option<Sign>>>);

impl Notice for Shown {}

impl Drop for Shown {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

const CTRL: Key = Key { scan: 29, extended: false, vk: 0xA2 };
const C: Key = Key { scan: 46, extended: false, vk: 0x43 };
const V: Key = Key { scan: 47, extended: false, vk: 0x56 };

impl Pc {
    fn stage(&self) -> Option<IncomingStage> {
        self.engine.snapshot().incoming.map(|incoming| incoming.stage)
    }

    fn sign(&self) -> Option<String> {
        self.desktop.notice.lock().unwrap().as_ref().map(|sign| sign.text.clone())
    }

    fn act(&self, event: RemoteEvent) {
        (self.desktop.remote.lock().unwrap().as_ref().unwrap().events)(event);
    }

    fn picture(&self) -> Option<(u32, u32, u8)> {
        let window = self.desktop.remote.lock().unwrap();
        let picture = &window.as_ref()?.stage.lock().unwrap().picture;
        Some((picture.width, picture.height, *picture.pixels.first()?))
    }

    /// Asks for access and passes on the code.
    fn ask_with_code(&self, other: &Pc, change: impl Fn(String) -> String) {
        self.engine.visit(other.address.clone());
        eventually("the code", || {
            matches!(self.engine.snapshot().dialog, Dialog::EnterCode { .. })
                && matches!(other.stage(), Some(IncomingStage::ShowCode(_)))
        });
        let Some(IncomingStage::ShowCode(code)) = other.stage() else { panic!("no code") };
        self.engine.enter_code(change(code));
    }

    fn is_asked(&self) -> bool {
        self.stage() == Some(IncomingStage::Asking)
    }

    fn sessions(&self) -> usize {
        self.engine.snapshot().team.iter().filter(|mate| mate.session.is_some()).count()
    }
}

fn wrong(code: String) -> String {
    if code == "111111" { "222222".into() } else { "111111".into() }
}

fn over(a: &Pc, b: &Pc) -> bool {
    a.sessions() == 0 && b.stage().is_none() && b.sign().is_none()
}

#[test]
fn a_teammate_controls_a_computer_after_a_code_and_a_yes() {
    let (zero, mate) = (Pc::start("zero", (640, 400)), Pc::start("mate", (320, 200)));
    zero.ask_with_code(&mate, |code| code);
    eventually("the question", || mate.is_asked());
    assert_eq!(mate.engine.snapshot().incoming.unwrap().name, "zero");
    eventually("waiting", || matches!(zero.engine.snapshot().dialog, Dialog::Waiting { name } if name == "mate"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(zero.desktop.remote.lock().unwrap().is_none(), "nothing is shown before the answer");
    assert_eq!(mate.sign(), None);

    mate.engine.answer_visitor(Some(true), false);
    eventually("the picture", || zero.picture().is_some_and(|(w, h, color)| (w, h) == (320, 200) && color > 20));
    assert_eq!(mate.sign().as_deref(), Some("zero controls this computer"));
    assert_eq!(zero.engine.snapshot().dialog, Dialog::Idle);
    assert!(!zero.sees(&mate) && !mate.sees(&zero), "they do not join a group");

    zero.act(RemoteEvent::Input(Message::Move(Point { x: 30, y: 40 })));
    zero.act(RemoteEvent::Input(Message::Button { button: Button::Left, down: true }));
    eventually("a click", || {
        mate.desktop.has(Seen::Move(Point { x: 30, y: 40 })) && mate.desktop.has(Seen::Button(Button::Left, true))
    });

    // Keys go there only while the window has the keyboard.
    let press = |key, down| zero.engine.handle(InputEvent::Key { key, down });
    assert!(!press(CTRL, true));
    zero.act(RemoteEvent::Focus(true));
    assert!(!press(CTRL, false), "it went down here");
    assert!(press(KEY, true));
    eventually("a key", || mate.desktop.has(Seen::Key(30, true)));
    zero.act(RemoteEvent::Focus(false));
    eventually("the key's release", || mate.desktop.has(Seen::Key(30, false)));
    assert!(!press(KEY, false));

    // The other monitor is on the left.
    zero.act(RemoteEvent::Monitor(1));
    eventually("the other monitor", || zero.picture().is_some_and(|(w, h, _)| (w, h) == (160, 100)));
    zero.act(RemoteEvent::Input(Message::Move(Point { x: 5, y: 6 })));
    eventually("a move there", || mate.desktop.has(Seen::Move(Point { x: -155, y: 6 })));

    // Longer than the time after which a silent connection is given up.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(zero.sessions(), 1);
    (mate.desktop.notice.lock().unwrap().as_ref().unwrap().stop)();
    eventually("the end", || over(&zero, &mate));
    assert!(mate.desktop.has(Seen::Button(Button::Left, false)), "nothing stays pressed");
    eventually("the reason", || zero.engine.snapshot().notice.is_some_and(|text| text.contains("ended there")));
}

#[test]
fn known_teammates_need_no_code_but_always_a_yes() {
    let (zero, mate) = (Pc::start("zero", (640, 400)), Pc::start("mate", (320, 200)));
    zero.ask_with_code(&mate, |code| code);
    eventually("the question", || mate.is_asked());
    mate.engine.answer_visitor(Some(false), false);
    eventually("the picture", || zero.picture().is_some_and(|(_, _, color)| color > 5));
    assert_eq!(mate.sign().as_deref(), Some("zero sees this computer"));
    assert!(!zero.desktop.remote.lock().unwrap().as_ref().unwrap().view.control);
    zero.act(RemoteEvent::Focus(true));
    assert!(!zero.engine.handle(InputEvent::Key { key: KEY, down: true }));
    zero.act(RemoteEvent::Input(Message::Move(Point { x: 1, y: 1 })));
    std::thread::sleep(Duration::from_millis(300));
    assert!(mate.desktop.seen.lock().unwrap().is_empty(), "seeing is not controlling");
    zero.act(RemoteEvent::Closed);
    eventually("the end", || over(&zero, &mate));
    assert_eq!(zero.engine.snapshot().notice, None);

    // The keys of the pair are used in the other direction as well.
    mate.engine.visit(zero.address.clone());
    eventually("the question", || zero.is_asked());
    assert_eq!(zero.engine.snapshot().incoming.unwrap().name, "mate");
    zero.engine.answer_visitor(None, false);
    let refused = |pc: &Pc, why: &str| {
        matches!(pc.engine.snapshot().dialog, Dialog::Failed { reason, .. } if reason.contains(why))
    };
    eventually("the no", || refused(&mate, "declined"));
    mate.engine.dismiss_visit();
    mate.engine.visit(zero.address.clone());
    eventually("a pause", || refused(&mate, "does not take requests"));

    // Whoever forgets a teammate needs a code again.
    mate.engine.forget_teammate(zero.id);
    zero.ask_with_code(&mate, |code| code);
    eventually("the question", || mate.is_asked());
    zero.engine.dismiss_visit();
    eventually("the question goes away", || mate.stage().is_none());

    mate.engine.update_settings(&Settings { accept_remote: false, ..mate.engine.settings() });
    zero.engine.visit(mate.address.clone());
    eventually("the refusal", || refused(&zero, "switched off"));
}

#[test]
fn wrong_codes_do_not_connect_and_are_limited() {
    let (zero, mate) = (Pc::start("zero", (640, 400)), Pc::start("mate", (320, 200)));
    let failed = || matches!(zero.engine.snapshot().dialog, Dialog::Failed { .. });
    for _ in 0..3 {
        zero.ask_with_code(&mate, wrong);
        eventually("the failure", || failed() && mate.stage().is_none());
        zero.engine.dismiss_visit();
    }
    zero.engine.visit(mate.address.clone());
    eventually("the refusal", failed);
    assert!(mate.engine.settings().teammates.is_empty() && zero.engine.settings().teammates.is_empty());
    assert_eq!(mate.stage(), None);
}

#[test]
fn text_is_copied_only_when_the_visitor_copies_or_pastes() {
    let (zero, mate) = (Pc::start("zero", (640, 400)), Pc::start("mate", (320, 200)));
    zero.desktop.write_clipboard(&text("from zero, আগে থেকে"));
    zero.ask_with_code(&mate, |code| code);
    eventually("the question", || mate.is_asked());
    mate.engine.answer_visitor(Some(true), false);
    eventually("the picture", || zero.picture().is_some_and(|(_, _, color)| color > 5));
    mate.desktop.write_clipboard(&text("private"));
    zero.act(RemoteEvent::Focus(true));
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(zero.desktop.read_clipboard(), Some(text("from zero, আগে থেকে")));
    assert_eq!(mate.desktop.read_clipboard(), Some(text("private")));

    let press = |key| zero.engine.handle(InputEvent::Key { key, down: true });
    assert!(press(CTRL) && press(V));
    eventually("the paste", || mate.desktop.has(Seen::Key(47, true)));
    assert_eq!(mate.desktop.read_clipboard(), Some(text("from zero, আগে থেকে")));

    assert!(press(C));
    eventually("the copy", || mate.desktop.has(Seen::Key(46, true)));
    let long = "ক".repeat(40_000);
    mate.desktop.write_clipboard(&text(&long));
    eventually("the copied text", || zero.desktop.read_clipboard() == Some(text(&long)));
}

#[test]
fn computers_of_one_group_need_no_code() {
    let (desk, laptop) = (Pc::start("desk", (640, 400)), Pc::start("laptop", (320, 200)));
    laptop.pair_with(&desk);
    desk.engine.visit(laptop.address.clone());
    eventually("the question", || laptop.is_asked());
    assert_eq!(laptop.engine.snapshot().incoming.unwrap().name, "desk");
    laptop.engine.end_visitor();
    eventually("the end", || matches!(desk.engine.snapshot().dialog, Dialog::Failed { .. }) && laptop.stage().is_none());
}

#[test]
fn a_teammate_can_be_allowed_for_good_and_asked_again_later() {
    let (zero, mate) = (Pc::start("zero", (640, 400)), Pc::start("mate", (320, 200)));
    zero.ask_with_code(&mate, |code| code);
    eventually("the question", || mate.is_asked());
    mate.engine.answer_visitor(Some(true), true);
    let is_in = || mate.stage() == Some(IncomingStage::Active { control: true }) && zero.sessions() == 1;
    eventually("the session", is_in);
    zero.engine.end_visit(mate.id);
    eventually("the end", || over(&zero, &mate));

    zero.engine.visit(mate.address.clone());
    eventually("the session without a question", is_in);
    assert_eq!(mate.sign().as_deref(), Some("zero controls this computer"), "the sign is still there");

    // Stop keeps them out for a moment, although they are not asked for.
    mate.engine.end_visitor();
    eventually("the end", || over(&zero, &mate));
    zero.engine.visit(mate.address.clone());
    let failed = |pc: &Pc| matches!(pc.engine.snapshot().dialog, Dialog::Failed { .. });
    eventually("a pause", || failed(&zero));
    zero.engine.dismiss_visit();

    // It is not mutual.
    mate.engine.visit(zero.address.clone());
    eventually("the question", || zero.is_asked());
    mate.engine.dismiss_visit();

    mate.engine.set_always(zero.id, None);
    std::thread::sleep(Duration::from_secs(20));
    zero.engine.visit(mate.address.clone());
    eventually("the question", || mate.is_asked());
}

#[test]
fn only_the_key_of_the_pair_gets_in_without_a_question() {
    let (desk, laptop) = (Pc::start("desk", (640, 400)), Pc::start("laptop", (320, 200)));
    laptop.pair_with(&desk);
    desk.engine.visit(laptop.address.clone());
    eventually("the question", || laptop.is_asked());
    laptop.engine.answer_visitor(Some(false), true);
    eventually("the session", || desk.sessions() == 1);
    desk.engine.end_visit(laptop.id);
    eventually("the end", || over(&desk, &laptop));
    // Without its own key, the desk is only known as a member of the group.
    desk.engine.forget_teammate(laptop.id);
    desk.engine.visit(laptop.address.clone());
    eventually("the question", || laptop.is_asked());
}

#[test]
#[ignore = "build with PARAPAR_RELAY=http://127.0.0.1:3340 while iroh-relay --dev runs"]
fn teammates_meet_over_the_internet() {
    let (zero, mate) = (Pc::start("zero", (640, 400)), Pc::start("mate", (320, 200)));
    for pc in [&zero, &mate] {
        pc.engine.update_settings(&Settings { internet: true, ..pc.engine.settings() });
    }
    eventually("the relay", || {
        [&zero, &mate].iter().all(|pc| pc.engine.snapshot().internet == InternetStatus::Online)
    });
    let address = parapar::internet::address(&mate.engine.settings().internet_key);
    zero.engine.visit(address.clone());
    eventually("the code", || matches!(mate.stage(), Some(IncomingStage::ShowCode(_))));
    eventually("the prompt", || matches!(zero.engine.snapshot().dialog, Dialog::EnterCode { .. }));
    assert_eq!(mate.engine.snapshot().incoming.unwrap().address, "the internet");
    let Some(IncomingStage::ShowCode(code)) = mate.stage() else { panic!("no code") };
    zero.engine.enter_code(code);
    eventually("the question", || mate.is_asked());
    mate.engine.answer_visitor(Some(true), true);
    eventually("the picture", || zero.picture().is_some_and(|(w, h, color)| (w, h) == (320, 200) && color > 20));
    std::thread::sleep(Duration::from_secs(5));
    zero.act(RemoteEvent::Input(Message::Move(Point { x: 9, y: 8 })));
    eventually("a move", || mate.desktop.has(Seen::Move(Point { x: 9, y: 8 })));
    mate.engine.end_visitor();
    eventually("the end", || over(&zero, &mate));
    eventually("the reason", || zero.engine.snapshot().notice.is_some_and(|text| text.contains("ended there")));

    // Both know now where the other one is.
    let internet = |pc: &Pc| pc.engine.settings().teammates[0].internet.clone();
    assert_eq!(internet(&zero), Some(address.clone()));
    assert_eq!(internet(&mate), Some(parapar::internet::address(&zero.engine.settings().internet_key)));

    mate.engine.update_settings(&Settings { internet: false, ..mate.engine.settings() });
    eventually("off", || mate.engine.snapshot().internet == InternetStatus::Off);
    zero.engine.visit(address);
    std::thread::sleep(Duration::from_secs(26));
    let is_unreachable = |reason: &str| reason.contains("cannot be found on the internet");
    assert!(matches!(zero.engine.snapshot().dialog, Dialog::Failed { reason, .. } if is_unreachable(&reason)));
}
