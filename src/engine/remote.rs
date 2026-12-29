//! Seeing and controlling the computer of a teammate, and letting them in.
//!
//! Whoever sits at a computer decides about every session, sees a sign for as
//! long as it lasts, and can end it at any time.
use super::*;
use crate::clipboard::Format;
use crate::platform::{Capture, RemoteEvent, RemoteView};
use crate::protocol::{PointerShape, RemoteMessage};
use crate::remote::{self, Caller};
use crate::settings;
use std::sync::mpsc::{RecvTimeoutError, Sender};

/// How long the person at the other computer has to answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// Nobody can ask again right after a no.
const DECLINE_COOLDOWN: Duration = Duration::from_secs(20);
/// Copying in a large program can take a moment.
const COPY_TIMEOUT: Duration = Duration::from_secs(2);
const INTERNET_RETRY: Duration = Duration::from_secs(30);
const CLIP_PART: usize = 15_000;
const MAX_CLIP: usize = 4 * 1024 * 1024;
const VK_C: u16 = 0x43;
const VK_V: u16 = 0x56;
const VK_X: u16 = 0x58;

#[derive(Default)]
pub(super) struct Remote {
    pub(super) dialog: Dialog,
    /// Counts attempts, so that a cancelled one cannot change the next.
    attempt: u64,
    link: Option<TcpStream>,
    code_sender: Option<SyncSender<String>>,
    /// Windows that show the computers of others.
    sessions: HashMap<NodeId, Session>,
    /// The one of them that gets the keyboard.
    focus: Option<NodeId>,
    visitor: Option<Visitor>,
    declined_until: Option<Instant>,
    pub(super) internet: InternetStatus,
}

/// The connection to other networks. It has a lock of its own, because
/// starting and ending it takes time.
#[derive(Default)]
pub(super) struct Reach {
    current: Option<Arc<Internet>>,
    is_changing: bool,
    /// Tries again later if it did not start.
    failed: Option<Instant>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InternetStatus {
    #[default]
    Off,
    /// Not connected to a relay server yet, or not any more.
    Connecting,
    Online,
    Failed(String),
}

struct Session {
    outbox: Outbox,
    control: bool,
    keys: Sender<(Key, bool)>,
    held: HashSet<Key>,
}

/// Someone who asks for access to this computer, or has it.
struct Visitor {
    id: NodeId,
    shown: Incoming,
    stream: Option<TcpStream>,
    outbox: Option<Outbox>,
    answer: Option<SyncSender<Option<bool>>>,
}

/// Where the attempt to reach another computer is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    Idle,
    Connecting { name: String },
    /// Type the code shown on the other computer.
    EnterCode { name: String },
    /// The person there has to allow it.
    Waiting { name: String },
    Failed { name: String, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    pub name: String,
    pub address: String,
    pub stage: IncomingStage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingStage {
    /// Nothing to decide yet.
    Connecting,
    /// They need this code, because they connect for the first time.
    ShowCode(String),
    /// Needs `answer_visitor`.
    Asking,
    Active { control: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Teammate {
    pub id: NodeId,
    pub name: String,
    pub kind: DeviceKind,
    pub address: Option<String>,
    /// Parapar is open there.
    pub is_nearby: bool,
    /// It can be reached from here over the internet.
    pub is_on_internet: bool,
    /// No code is needed.
    pub is_known: bool,
    /// None if it was never confirmed with a code, otherwise whether it gets
    /// in without a question, and whether with mouse and keyboard.
    pub always: Option<Option<bool>>,
    /// Whether its window is open, and whether that window controls it.
    pub session: Option<bool>,
}

impl Remote {
    pub(super) fn is_in_use(&self) -> bool {
        !self.sessions.is_empty() || self.visitor.is_some()
    }

    pub(super) fn incoming(&self) -> Option<Incoming> {
        self.visitor.as_ref().map(|visitor| visitor.shown.clone())
    }

    /// Sends a key to the window that has the keyboard. Returns false if this
    /// computer should handle it.
    pub(super) fn key(&mut self, key: Key, down: bool) -> bool {
        let session = self.focus.and_then(|id| self.sessions.get_mut(&id));
        let Some(session) = session.filter(|session| session.control) else { return false };
        // A key that went down before the window got the keyboard is held here
        // and has to be released here.
        let is_theirs = if down {
            session.held.insert(key);
            true
        } else {
            session.held.remove(&key)
        };
        if is_theirs {
            let _ = session.keys.send((key, down));
        }
        is_theirs
    }

    fn focus(&mut self, id: NodeId, has_focus: bool) {
        if has_focus {
            self.focus = Some(id);
            return;
        }
        if self.focus == Some(id) {
            self.focus = None;
        }
        if let Some(session) = self.sessions.get_mut(&id) {
            for key in session.held.drain() {
                let _ = session.keys.send((key, false));
            }
        }
    }
}

impl State {
    pub(super) fn team(&self) -> Vec<Teammate> {
        let session = |id| self.remote.sessions.get(&id).map(|session| session.control);
        let known = self.settings.teammates.iter().map(|mate| {
            let nearby = self.nearby.get(&mate.id);
            let internet = mate.internet.clone().filter(|_| self.settings.internet);
            Teammate {
                id: mate.id,
                name: mate.name.clone(),
                kind: self.kind_of(mate.id),
                is_on_internet: internet.is_some(),
                // The way inside the own network is the fastest.
                address: nearby.map(|n| n.address.to_string()).or(internet).or_else(|| mate.address.clone()),
                is_nearby: nearby.is_some(),
                is_known: true,
                always: Some(mate.always),
                session: session(mate.id),
            }
        });
        let others = self.nearby.iter().filter(|(id, nearby)| {
            let is_computer = !matches!(nearby.announcement.kind, DeviceKind::Phone | DeviceKind::Tablet);
            is_computer && !self.settings.teammates.iter().any(|mate| mate.id == **id)
        });
        let others = others.map(|(id, nearby)| Teammate {
            id: *id,
            name: nearby.announcement.name.clone(),
            kind: nearby.announcement.kind,
            address: Some(nearby.address.to_string()),
            is_nearby: true,
            is_on_internet: false,
            is_known: self.links.contains_key(id),
            always: None,
            session: session(*id),
        });
        let mut team: Vec<Teammate> = known.chain(others).collect();
        team.sort_by(|a, b| {
            let key = |mate: &Teammate| (!mate.is_nearby, !mate.is_on_internet, !mate.is_known, mate.name.to_lowercase(), mate.id);
            key(a).cmp(&key(b))
        });
        team
    }

    /// The keys that prove who a computer is: its own, or that of the group.
    fn keys_for(&self, id: NodeId) -> Vec<remote::Key> {
        let own = self.settings.teammates.iter().find(|mate| mate.id == id).map(|mate| mate.key.0);
        let is_member = self.router.layout.get(id).is_some();
        own.into_iter().chain(is_member.then_some(self.settings.group_key.0)).collect()
    }

    /// The name under which a computer was seen first; they could change it to
    /// that of somebody else.
    fn trusted_name(&self, id: NodeId) -> Option<String> {
        let mate = self.settings.teammates.iter().find(|mate| mate.id == id).map(|mate| mate.name.clone());
        mate.or_else(|| self.router.layout.get(id).map(|computer| computer.name.clone()))
    }

    fn remember(&mut self, id: NodeId, name: &str, key: remote::Key, address: Option<String>) {
        self.settings.teammates.retain(|mate| mate.id != id);
        let mate =
            settings::Teammate { id, name: name.into(), key: GroupKey(key), address, internet: None, always: None };
        self.settings.teammates.push(mate);
        self.unsaved = true;
    }

    /// Whether this is the key of these two computers, and not of the group.
    fn is_own_key(&self, id: NodeId, key: &remote::Key) -> bool {
        self.settings.teammates.iter().any(|mate| mate.id == id && mate.key.0 == *key)
    }

    fn change_teammate(&mut self, id: NodeId, change: impl FnOnce(&mut settings::Teammate)) {
        if let Some(mate) = self.settings.teammates.iter_mut().find(|mate| mate.id == id) {
            change(mate);
            self.unsaved = true;
        }
    }
}

// ----- The computer that asks -----

impl Engine {
    /// Asks to see and control a computer, by its address. One at a time.
    pub fn visit(self: &Arc<Self>, address: String) {
        let mut state = self.lock();
        let team = state.team();
        let mate = team.iter().find(|mate| mate.address.as_ref() == Some(&address));
        if state.remote.link.is_some()
            || matches!(state.remote.dialog, Dialog::Connecting { .. })
            || mate.is_some_and(|mate| mate.session.is_some())
        {
            return;
        }
        let name = match mate {
            Some(mate) => mate.name.clone(),
            // It would fill the dialog and tell nothing.
            None if internet::is_address(&address) => "that computer".to_owned(),
            None => address.clone(),
        };
        state.remote.attempt += 1;
        let attempt = state.remote.attempt;
        state.remote.dialog = Dialog::Connecting { name: name.clone() };
        let port = state.settings.port;
        drop(state);
        (self.changed)();
        let engine = self.clone();
        std::thread::spawn(move || {
            let result = engine.reach(&address, port).and_then(|stream| engine.ask(stream, &address, attempt));
            let mut state = engine.lock();
            if state.remote.attempt == attempt {
                state.remote.link = None;
                state.remote.code_sender = None;
                // Idle means that the user has cancelled.
                let name = match &state.remote.dialog {
                    Dialog::EnterCode { name } | Dialog::Waiting { name } => name.clone(),
                    _ => name,
                };
                state.remote.dialog = match &result {
                    Err(error) if state.remote.dialog != Dialog::Idle => {
                        Dialog::Failed { name, reason: format!("{error:#}") }
                    }
                    _ => Dialog::Idle,
                };
            }
            drop(state);
            (engine.changed)();
            if let Ok(access) = result {
                engine.see(access);
            }
        });
    }

    pub fn enter_code(&self, code: String) {
        if let Some(sender) = self.lock().remote.code_sender.take() {
            let _ = sender.send(code);
        }
    }

    /// Gives up the attempt, or closes its result.
    pub fn dismiss_visit(&self) {
        let mut state = self.lock();
        state.remote.code_sender = None;
        state.remote.dialog = Dialog::Idle;
        if let Some(stream) = state.remote.link.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        drop(state);
        (self.changed)();
    }

    /// Closes the window that shows a computer.
    pub fn end_visit(&self, id: NodeId) {
        if let Some(session) = self.lock().remote.sessions.remove(&id) {
            session.outbox.close();
        }
        (self.changed)();
    }

    /// The next connection needs a code again.
    pub fn forget_teammate(&self, id: NodeId) {
        let mut state = self.lock();
        state.settings.teammates.retain(|mate| mate.id != id);
        state.unsaved = true;
        drop(state);
        (self.changed)();
    }

    /// Fails if the attempt was cancelled meanwhile.
    fn show_dialog(&self, attempt: u64, dialog: Dialog) -> Result<()> {
        let mut state = self.lock();
        ensure!(state.remote.attempt == attempt && state.remote.dialog != Dialog::Idle, "cancelled");
        state.remote.dialog = dialog;
        drop(state);
        (self.changed)();
        Ok(())
    }

    fn reach(&self, address: &str, port: u16) -> Result<TcpStream> {
        if !internet::is_address(address) {
            return net::connect(resolve(address, port)?);
        }
        let internet = self.internet.lock().unwrap().current.clone();
        internet.context("internet access is switched off here")?.connect(address)
    }

    fn ask(&self, mut stream: TcpStream, address: &str, attempt: u64) -> Result<Access> {
        let state = self.lock();
        let (me, own_name) = (state.settings.id, state.settings.name.clone());
        drop(state);
        net::write_frame(&mut stream, REMOTE_TAG)?;
        self.lock().remote.link = Some(stream.try_clone()?);
        let (introduced, key) = remote::call(stream, me, &own_name, |id| self.lock().keys_for(id))?;
        let (id, needs_code) = (introduced.id, key.is_none());
        let is_new = key.is_none_or(|key| !self.lock().is_own_key(id, &key));
        ensure!(!self.lock().remote.sessions.contains_key(&id), "its window is open already");
        let trusted = if needs_code { None } else { self.lock().trusted_name(id) };
        let name = trusted.unwrap_or_else(|| introduced.name.clone());
        let (mut receiver, outbox) = if let Some(key) = key {
            introduced.connect(&key, Handshake::Initiator)?
        } else {
            let (sender, code) = mpsc::sync_channel(1);
            self.lock().remote.code_sender = Some(sender);
            self.show_dialog(attempt, Dialog::EnterCode { name: name.clone() })?;
            // Ends with an error when the user cancels.
            let code = code.recv().context("cancelled")?;
            introduced.connect_typing(&code)?
        };
        let answer = (|| {
            self.show_dialog(attempt, Dialog::Waiting { name: name.clone() })?;
            outbox.keep_alive();
            self.tell_internet_address(&outbox);
            loop {
                match receiver.receive()? {
                    Message::Ping(sent) => outbox.send(Message::Pong(sent)),
                    Message::Pong(_) => {}
                    Message::Remote(RemoteMessage::Key(key)) if is_new => {
                        let address = Some(address.to_owned()).filter(|address| !internet::is_address(address));
                        self.lock().remember(id, &name, key, address);
                    }
                    Message::Remote(RemoteMessage::Internet(address)) => self.keep_internet_address(id, address),
                    Message::Remote(RemoteMessage::Accept { control, monitors }) => return Ok((control, monitors)),
                    Message::ScreenRefuse(reason) => bail!("{}", printable(&reason)),
                    _ => bail!("unexpected message"),
                }
            }
        })();
        match answer {
            Ok((control, monitors)) => Ok(Access { id, name, receiver, outbox, control, monitors }),
            Err(error) => {
                outbox.close();
                Err(error)
            }
        }
    }

    /// Shows the other computer until either side ends it.
    fn see(self: &Arc<Self>, access: Access) {
        let Access { id, name, mut receiver, outbox, control, monitors } = access;
        let (keys, typed) = mpsc::channel();
        let mut state = self.lock();
        state.remote.sessions.insert(id, Session { outbox: outbox.clone(), control, keys, held: HashSet::new() });
        drop(state);
        (self.changed)();
        // Reading the clipboard can take a moment, which input hooks must not.
        let (engine, input) = (self.clone(), outbox.clone());
        std::thread::spawn(move || engine.send_keys(typed, &input));

        let stage = Arc::new(Mutex::new(Stage::default()));
        let (engine, input) = (self.clone(), outbox.clone());
        let events = Box::new(move |event| match event {
            RemoteEvent::Closed => engine.end_visit(id),
            RemoteEvent::Focus(has_focus) => engine.lock().remote.focus(id, has_focus),
            RemoteEvent::Key { key, down } => {
                engine.lock().remote.key(key, down);
            }
            RemoteEvent::Input(message) if control => input.send(message),
            RemoteEvent::Input(_) => {}
            RemoteEvent::Monitor(number) => input.send(Message::Remote(RemoteMessage::Monitor(number))),
        });
        let title = if control { format!("{name} · Parapar") } else { format!("{name} (view only) · Parapar") };
        let mut clip = Clip::default();
        let result = self.platform.open_remote_window(stage.clone(), RemoteView { title, control, monitors }, events);
        let result = result.and_then(|window| {
            projector::show(&mut receiver, &outbox, &stage, &*window, |message| {
                // Both sides have been keeping the connection alive since the question.
                matches!(message, Message::Pong(_)) || self.take_clip(&mut clip, message)
            })
        });
        outbox.close();
        let mut state = self.lock();
        if state.remote.focus == Some(id) {
            state.remote.focus = None;
        }
        // It is gone already if the user closed the window here.
        let was_open = state.remote.sessions.remove(&id).is_some();
        drop(state);
        match result {
            Err(error) if was_open => self.notify(format!("The session with {name} ended: {error:#}")),
            _ => (self.changed)(),
        }
    }

    /// Runs beside the window until its session ends.
    fn send_keys(&self, typed: mpsc::Receiver<(Key, bool)>, outbox: &Outbox) {
        let mut modifiers = HashSet::new();
        let mut sent = None;
        for (key, down) in typed {
            if is_ctrl(key) {
                if down { modifiers.insert(key) } else { modifiers.remove(&key) };
            }
            // What was copied here is there when they paste it.
            if down && key.vk == VK_V && !modifiers.is_empty() && self.lock().settings.exchange.clipboard {
                let version = self.platform.clipboard_version();
                if sent.replace(version) != Some(version) {
                    self.send_clip(outbox);
                }
            }
            outbox.send(Message::Key { key, down });
        }
    }
}

/// What the person at the other computer has agreed to.
struct Access {
    id: NodeId,
    name: String,
    receiver: Receiver,
    outbox: Outbox,
    control: bool,
    monitors: u8,
}

// ----- The computer that is asked -----

impl Engine {
    /// The decision of the person at this computer: None declines, otherwise
    /// whether the visitor may use the mouse and keyboard. With `always`, they
    /// are not asked again about this teammate.
    pub fn answer_visitor(&self, control: Option<bool>, always: bool) {
        let mut state = self.lock();
        let Some(visitor) = &mut state.remote.visitor else { return };
        let id = visitor.id;
        if let (Some(answer), Some(outbox)) = (visitor.answer.take(), &visitor.outbox) {
            let _ = answer.send(control);
            // The reply to this wakes the thread that waits for the answer.
            outbox.send(Message::Ping(0));
            if always && control.is_some() {
                state.change_teammate(id, |mate| mate.always = control);
            }
        }
    }

    /// Lets a teammate in without asking, or asks again from now on.
    pub fn set_always(&self, id: NodeId, always: Option<bool>) {
        self.lock().change_teammate(id, |mate| mate.always = always);
        (self.changed)();
    }

    /// Ends the visit, whatever stage it is in.
    pub fn end_visitor(&self) {
        let mut state = self.lock();
        let Some(visitor) = &state.remote.visitor else { return };
        // Whoever gets in without a question must not be back at once.
        let is_active = matches!(visitor.shown.stage, IncomingStage::Active { .. });
        if let Some(outbox) = &visitor.outbox {
            outbox.send(Message::ScreenRefuse("it was ended there".into()));
            outbox.close();
        } else if let Some(stream) = &visitor.stream {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        if is_active {
            state.remote.declined_until = Some(Instant::now() + DECLINE_COOLDOWN);
        }
    }

    /// `address` says where they come from.
    pub(super) fn serve_teammate(self: &Arc<Self>, stream: TcpStream, address: String) -> Result<()> {
        let caller = Caller::read(stream)?;
        let mut state = self.lock();
        let is_past = |until: Option<Instant>| until.is_none_or(|until| until <= Instant::now());
        let refusal = if !caller.is_compatible {
            Some("both computers need the same version of Parapar")
        } else if caller.id == state.settings.id {
            Some("this is the same computer")
        } else if !state.settings.accept_remote {
            Some("remote access is switched off there")
        } else if state.remote.visitor.is_some() {
            Some("someone else is connected to it or asking")
        } else if !is_past(state.remote.declined_until) || !is_past(state.pairing_blocked_until) {
            Some("it does not take requests now, try again in a minute")
        } else {
            None
        };
        if let Some(reason) = refusal {
            drop(state);
            return caller.refuse(reason);
        }
        let shown = Incoming { name: caller.name.clone(), address, stage: IncomingStage::Connecting };
        state.remote.visitor = Some(Visitor { id: caller.id, shown, stream: None, outbox: None, answer: None });
        drop(state);
        let result = self.receive_visitor(caller);
        self.lock().remote.visitor = None;
        (self.changed)();
        result
    }

    fn change_visitor(&self, change: impl FnOnce(&mut Visitor)) {
        if let Some(visitor) = &mut self.lock().remote.visitor {
            change(visitor);
        }
        (self.changed)();
    }

    fn receive_visitor(self: &Arc<Self>, caller: Caller) -> Result<()> {
        let state = self.lock();
        let (me, own_name) = (state.settings.id, state.settings.name.clone());
        let keys = state.keys_for(caller.id);
        let trusted = state.trusted_name(caller.id);
        drop(state);
        let (introduced, key) = caller.welcome(me, &own_name, &keys)?;
        let (id, stream) = (introduced.id, introduced.stream()?);
        self.change_visitor(|visitor| visitor.stream = Some(stream));
        let name = introduced.name.clone();
        let is_new = key.is_none_or(|key| !self.lock().is_own_key(id, &key));
        let (receiver, outbox) = if let Some(key) = key {
            let connection = introduced.connect(&key, Handshake::Responder)?;
            // Proved only now.
            self.change_visitor(|visitor| visitor.shown.name = trusted.unwrap_or_else(|| visitor.shown.name.clone()));
            connection
        } else {
            let code = pairing::new_pin();
            self.change_visitor(|visitor| visitor.shown.stage = IncomingStage::ShowCode(code.clone()));
            let connection = introduced.connect_showing(&code);
            self.count_failures(connection.is_ok());
            connection?
        };
        if is_new {
            let key = random();
            outbox.send(Message::Remote(RemoteMessage::Key(key)));
            self.lock().remember(id, &name, key, None);
        }
        self.tell_internet_address(&outbox);
        let result = self.host(receiver, &outbox, id);
        outbox.close();
        result
    }

    /// Guessing codes is limited together with guessing PINs.
    fn count_failures(&self, is_right: bool) {
        let mut state = self.lock();
        state.pairing_failures = if is_right { 0 } else { state.pairing_failures + 1 };
        if state.pairing_failures >= PAIRING_FAILURES {
            state.pairing_failures = 0;
            state.pairing_blocked_until = Some(Instant::now() + PAIRING_COOLDOWN);
        }
    }

    /// `id` has proved with the key of these two computers who it is.
    fn host(self: &Arc<Self>, mut receiver: Receiver, outbox: &Outbox, id: NodeId) -> Result<()> {
        let always = self.lock().settings.teammates.iter().find(|mate| mate.id == id).and_then(|mate| mate.always);
        let (sender, answer) = mpsc::sync_channel(1);
        let mut name = String::new();
        self.change_visitor(|visitor| {
            visitor.outbox = Some(outbox.clone());
            visitor.answer = Some(sender);
            if always.is_none() {
                visitor.shown.stage = IncomingStage::Asking;
            }
            name.clone_from(&visitor.shown.name);
        });
        outbox.keep_alive();
        let asked = Instant::now();
        let control = loop {
            if let Some(control) = always {
                break control;
            }
            match receiver.receive()? {
                Message::Ping(sent) => outbox.send(Message::Pong(sent)),
                Message::Pong(_) => {}
                Message::Remote(RemoteMessage::Internet(address)) => self.keep_internet_address(id, address),
                _ => bail!("unexpected message"),
            }
            match answer.try_recv() {
                Ok(Some(control)) => break control,
                Ok(None) => {
                    self.lock().remote.declined_until = Some(Instant::now() + DECLINE_COOLDOWN);
                    outbox.send(Message::ScreenRefuse("the person there declined".into()));
                    return Ok(());
                }
                Err(_) if asked.elapsed() > ANSWER_TIMEOUT => {
                    outbox.send(Message::ScreenRefuse("nobody answered there".into()));
                    return Ok(());
                }
                Err(_) => {}
            }
        };
        let text = format!("{name} {} this computer", if control { "controls" } else { "sees" });
        let engine = self.clone();
        // Without this sign nobody gets in.
        let notice = self.platform.open_notice(&text, "Stop", Box::new(move || engine.end_visitor()));
        let _notice = notice.inspect_err(|_| {
            outbox.send(Message::ScreenRefuse("it cannot show that it is in use".into()));
        })?;
        self.change_visitor(|visitor| visitor.shown.stage = IncomingStage::Active { control });
        let monitors = self.platform.screen().map_or(1, |screen| screen.monitors.len().clamp(1, 255));
        outbox.send(Message::Remote(RemoteMessage::Accept { control, monitors: monitors as u8 }));
        self.share_screen(receiver, outbox, id, control)
    }

    fn share_screen(self: &Arc<Self>, receiver: Receiver, outbox: &Outbox, id: NodeId, control: bool) -> Result<()> {
        let wanted = AtomicUsize::new(0);
        let (first, origin) = self.platform.open_monitor(0)?;
        let origin = Mutex::new(origin);
        let mut capture =
            Monitors { platform: &*self.platform, wanted: &wanted, origin: &origin, number: 0, current: first };
        let mut held = Held::new(&*self.platform);
        let mut clip = Clip::default();
        let (copied, copies) = mpsc::channel();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| self.return_copies(copies, outbox));
            // Moved in, so that the thread above ends with it.
            let copied = copied;
            projector::send(&mut capture, receiver, outbox, &AtomicBool::new(false), |message| {
                match message {
                    Message::Remote(RemoteMessage::Monitor(number)) => wanted.store(number.into(), Ordering::SeqCst),
                    Message::Remote(RemoteMessage::Internet(address)) => self.keep_internet_address(id, address),
                    _ if !control => return false,
                    Message::Move(Point { x, y }) => {
                        let origin = *origin.lock().unwrap();
                        let (x, y) = (x.saturating_add(origin.x), y.saturating_add(origin.y));
                        self.platform.move_to(Point { x, y });
                    }
                    Message::Button { button, down } => held.button(button, down),
                    Message::Wheel { dx, dy } => self.platform.wheel(dx, dy),
                    Message::Key { key, down } => {
                        let is_copy = down && matches!(key.vk, VK_C | VK_X) && held.keys.iter().any(|key| is_ctrl(*key));
                        if is_copy {
                            let _ = copied.send(self.platform.clipboard_version());
                        }
                        held.key(key, down);
                    }
                    Message::Text(text) => self.platform.text(&text),
                    message => return self.take_clip(&mut clip, message),
                }
                true
            })
        });
        held.release_all();
        result
    }

    /// Sends what the visitor copies here, and nothing else that is copied.
    fn return_copies(&self, copies: mpsc::Receiver<u32>, outbox: &Outbox) {
        while let Ok(mut before) = copies.recv() {
            let mut deadline = Instant::now() + COPY_TIMEOUT;
            while Instant::now() < deadline {
                if self.platform.clipboard_version() != before {
                    if self.lock().settings.exchange.clipboard {
                        self.send_clip(outbox);
                    }
                    break;
                }
                match copies.recv_timeout(Duration::from_millis(50)) {
                    Ok(version) => (before, deadline) = (version, Instant::now() + COPY_TIMEOUT),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }

    // ----- Other networks -----

    /// Connects to the internet or leaves it, as the settings say.
    pub(super) fn follow_internet_setting(self: &Arc<Self>) {
        let (is_wanted, key) = {
            let state = self.lock();
            (state.settings.internet, state.settings.internet_key.clone())
        };
        let mut reach = self.internet.lock().unwrap();
        let status = match &reach.current {
            Some(internet) if internet.is_online() => InternetStatus::Online,
            Some(_) => InternetStatus::Connecting,
            None => InternetStatus::Off,
        };
        let has_waited = reach.failed.is_none_or(|at| at.elapsed() > INTERNET_RETRY);
        if is_wanted == reach.current.is_some() {
            drop(reach);
            return self.show_internet(status);
        }
        if reach.is_changing || is_wanted && !has_waited {
            return;
        }
        reach.is_changing = true;
        let old = reach.current.take();
        drop(reach);
        self.show_internet(if is_wanted { InternetStatus::Connecting } else { InternetStatus::Off });
        let engine = self.clone();
        std::thread::spawn(move || {
            // Ending it takes a moment, unless a session still uses it.
            drop(old);
            let started = is_wanted.then(|| {
                let visited = Arc::downgrade(&engine);
                Internet::start(&key, move |stream| {
                    let Some(engine) = visited.upgrade() else { return };
                    engine.count_connection(|| engine.serve_from_internet(stream));
                })
            });
            let mut reach = engine.internet.lock().unwrap();
            reach.is_changing = false;
            reach.failed = None;
            match started {
                Some(Ok(internet)) => reach.current = Some(Arc::new(internet)),
                Some(Err(error)) => {
                    reach.failed = Some(Instant::now());
                    drop(reach);
                    engine.show_internet(InternetStatus::Failed(format!("{error:#}")));
                }
                None => {}
            }
        });
    }

    fn show_internet(&self, status: InternetStatus) {
        let mut state = self.lock();
        if state.remote.internet != status {
            state.remote.internet = status;
            drop(state);
            (self.changed)();
        }
    }

    /// Only requests of teammates come from other networks, nothing else.
    fn serve_from_internet(self: &Arc<Self>, mut stream: TcpStream) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        ensure!(net::read_frame(&mut stream)? == REMOTE_TAG, "unknown connection type");
        self.serve_teammate(stream, "the internet".into())
    }

    /// So that teammates who met in one network find each other from anywhere.
    fn tell_internet_address(&self, outbox: &Outbox) {
        let state = self.lock();
        if state.settings.internet {
            let address = internet::address(&state.settings.internet_key);
            outbox.send(Message::Remote(RemoteMessage::Internet(address)));
        }
    }

    fn keep_internet_address(&self, id: NodeId, address: String) {
        if internet::is_address(&address) {
            self.lock().change_teammate(id, |mate| mate.internet = Some(address));
        }
    }

    // ----- Clipboard, in both directions -----

    fn send_clip(&self, outbox: &Outbox) {
        let Some(Content::Formats(formats)) = self.platform.read_clipboard() else { return };
        let Some((_, data)) = formats.into_iter().find(|(format, _)| *format == Format::Text) else { return };
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
        let characters: Vec<char> = String::from_utf16_lossy(&units[..end]).chars().collect();
        if characters.is_empty() || characters.len() * 4 > MAX_CLIP {
            return;
        }
        let mut parts = characters.chunks(CLIP_PART).peekable();
        while let Some(part) = parts.next() {
            let (text, last) = (part.iter().collect(), parts.peek().is_none());
            outbox.send(Message::Remote(RemoteMessage::Clip { text, last }));
        }
    }

    /// Returns false for messages that do not belong here.
    fn take_clip(&self, clip: &mut Clip, message: Message) -> bool {
        let Message::Remote(RemoteMessage::Clip { text, last }) = message else { return false };
        clip.0.push_str(&text);
        if clip.0.len() > MAX_CLIP {
            return false;
        }
        if last {
            let text = std::mem::take(&mut clip.0);
            if self.lock().settings.exchange.clipboard {
                let data = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
                // Not passed on to the computers of the own group.
                self.clipboard.apply(&*self.platform, &Content::Formats(vec![(Format::Text, data)]));
            }
        }
        true
    }
}

/// Text that is still arriving.
#[derive(Default)]
struct Clip(String);

fn is_ctrl(key: Key) -> bool {
    matches!(key.vk, 0x11 | 0xA2 | 0xA3)
}

/// The monitor that the visitor wants to see.
struct Monitors<'a> {
    platform: &'a dyn Platform,
    wanted: &'a AtomicUsize,
    origin: &'a Mutex<Point>,
    number: usize,
    current: Box<dyn Capture>,
}

impl Capture for Monitors<'_> {
    fn size(&self) -> (u32, u32) {
        self.current.size()
    }

    fn next(&mut self, wait: Duration, image: &mut Vec<u8>) -> Result<bool> {
        let wanted = self.wanted.load(Ordering::SeqCst);
        if wanted != self.number {
            self.number = wanted;
            // It may have been unplugged; then the picture stays.
            if let Ok((capture, origin)) = self.platform.open_monitor(wanted) {
                self.current = capture;
                *self.origin.lock().unwrap() = origin;
                // Nothing may be sent with the new size before its picture.
                image.clear();
            }
        }
        self.current.next(wait, image)
    }

    fn pointer(&mut self) -> Option<Point> {
        self.current.pointer()
    }

    fn pointer_shape(&mut self) -> Option<PointerShape> {
        self.current.pointer_shape()
    }
}
