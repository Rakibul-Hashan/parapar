//! Ties everything together: connections, control, clipboard and settings.
//! The user interface only reads snapshots and calls the public methods.
use crate::clipboard::{Assembler, Content, Prepared, Progress, Watcher};
use crate::geometry::{Point, Screen};
use crate::internet::{self, Internet};
use crate::knock::{self, Answer, Caller};
use crate::layout::{Layout, NodeId, Placement};
use crate::net::{self, Announcement, Discovery, Handshake, Outbox, Receiver};
use crate::pairing::{self, printable, Introduction, Joined, Offer};
use crate::platform::{prioritise_thread, Blocked, ExtraMonitors, InputEvent, Platform, PointerCommand, Projection, WindowEvent};
use crate::projector;
use crate::protocol::{Button, Key, Message, SCREEN_VERSION, VERSION};
use crate::router::{Action, Outcome, Router};
use crate::scan::{self, DeviceKind, Found};
use crate::settings::{random, GroupKey, KnownPhone, Settings};
use crate::stage::Stage;
use anyhow::{bail, ensure, Context, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod remote;
pub use remote::{Dialog, Incoming, IncomingStage, InternetStatus, Teammate};

const MAX_CONNECTIONS: usize = 32;
/// How long a sign that needs no answer stays.
const NOTICE_TIME: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_millis(250);
const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Answer times that are kept, about a minute.
const ANSWERS: usize = 60;
const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(2);
const DIRECT_INTERVAL: Duration = Duration::from_secs(5);
/// A computer that has been silent for this long is no longer nearby.
const NEARBY_TIMEOUT: Duration = Duration::from_secs(8);
/// The computer with the lower id connects first. The other one tries as well
/// after this delay, in case a firewall blocks the first direction.
const SECOND_CHANCE: Duration = Duration::from_secs(5);
/// How often to look for other devices while someone is looking at the list.
const SCAN_INTERVAL: Duration = Duration::from_secs(30);
const WATCH_TIMEOUT: Duration = Duration::from_secs(5);
/// Phones and laptops on Wi-Fi miss a search now and then.
const DEVICE_TIMEOUT: Duration = Duration::from_secs(100);
const LINK_TAG: &[u8] = b"LINK";
const PAIR_TAG: &[u8] = b"PAIR";
const VK_ESCAPE: u16 = 0x1B;
const SCREEN_TAG: &[u8] = b"SCREEN";
const PHONE_TAG: &[u8] = b"PHONE";
const REMOTE_TAG: &[u8] = b"REMOTE";
/// Phones that can be connected at the same time.
const MAX_PHONES: usize = 4;
/// Phones that are remembered; the oldest ones make room.
const MAX_KNOWN_PHONES: usize = 16;
/// How long a phone that has agreed may take to connect.
const PHONE_ARRIVAL: Duration = Duration::from_secs(15);
/// Wrong PINs allowed before pairing requests are refused for a while.
const PAIRING_FAILURES: u32 = 3;
const PAIRING_COOLDOWN: Duration = Duration::from_secs(60);

pub struct Engine {
    platform: Arc<dyn Platform>,
    state: Mutex<State>,
    clipboard: Watcher,
    path: PathBuf,
    downloads: PathBuf,
    /// Tells the user interface to redraw.
    changed: Box<dyn Fn() + Send + Sync>,
    connections: AtomicUsize,
    internet: Mutex<remote::Reach>,
    started: Instant,
}

struct State {
    settings: Settings,
    unsaved: bool,
    router: Router,
    links: HashMap<NodeId, Link>,
    nearby: HashMap<NodeId, Nearby>,
    connecting: HashSet<SocketAddr>,
    controlled_by: Option<NodeId>,
    transfers: HashMap<(NodeId, bool), Progress>,
    pairing: Pairing,
    pairing_link: Option<TcpStream>,
    pin_sender: Option<SyncSender<String>>,
    pairing_failures: u32,
    pairing_blocked_until: Option<Instant>,
    network_error: Option<String>,
    notice: Option<(Instant, String)>,
    scan: Scan,
    /// Computers that show a picture from here.
    projections: HashMap<NodeId, Running>,
    /// The computer whose picture is shown here.
    showing: Option<Showing>,
    /// Connections from phones, by a number of their own.
    phones: HashMap<u64, Phone>,
    /// Phones that are being asked to show their screen.
    opening: HashSet<NodeId>,
    /// The sign that tells why the pointer came back.
    shows_blocked: bool,
    remote: remote::Remote,
}

struct Phone {
    id: NodeId,
    name: String,
    purpose: PhoneUse,
    outbox: Outbox,
}

/// What a phone is connected for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneUse {
    /// Its screen is in a window here.
    Shown,
    /// It shows and controls this computer.
    Controls,
}

struct Running {
    projection: Projection,
    is_shown: bool,
    stop: Arc<AtomicBool>,
}

struct Showing {
    id: NodeId,
    outbox: Outbox,
}

impl Showing {
    fn end(&self) {
        self.outbox.send(Message::ScreenRefuse("it was closed there".into()));
        self.outbox.close();
    }
}

impl Phone {
    fn end(&self) {
        self.outbox.send(Message::ScreenRefuse("The computer ended the connection.".into()));
        self.outbox.close();
    }
}

#[derive(Default)]
struct Scan {
    /// When the list was last on the screen.
    watched: Option<Instant>,
    started: Option<Instant>,
    running: bool,
    found: HashMap<Ipv4Addr, (Found, Instant)>,
}

struct Link {
    outbox: Outbox,
    initiator: NodeId,
    serial: u64,
    latency: Option<Duration>,
    /// The latest answer times, not smoothed.
    answers: VecDeque<Duration>,
    /// The address in use, and the one the other computer accepts connections
    /// on. They differ when it was the one that connected.
    remote: SocketAddr,
    listening: SocketAddr,
}

struct Nearby {
    announcement: Announcement,
    address: SocketAddr,
    first_seen: Instant,
    last_seen: Instant,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Pairing {
    #[default]
    Idle,
    /// Another computer asked to connect; its user must type this PIN.
    ShowPin { name: String, pin: String },
    Connecting,
    /// Type the PIN shown on the other computer.
    EnterPin { name: String },
    Checking,
    Failed(String),
    Done(String),
}

#[derive(Debug, Clone)]
pub struct Computer {
    pub placement: Placement,
    pub is_me: bool,
    pub kind: DeviceKind,
    pub online: bool,
    pub controlled: bool,
    pub latency: Option<Duration>,
    /// The longest answer time of the last minute.
    pub slowest: Option<Duration>,
    pub address: Option<String>,
    /// How this computer uses it as a monitor, and whether it shows yet.
    pub projection: Option<(Projection, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// None if the device does not tell its name.
    pub name: Option<String>,
    pub kind: DeviceKind,
    pub address: IpAddr,
    pub status: DeviceStatus,
}

/// In the order in which they are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeviceStatus {
    Connected,
    /// Parapar is open there.
    Ready(SocketAddr),
    NeedsParapar,
    /// A computer that there is no Parapar for yet.
    Unsupported,
    /// Not a computer, or not known to be one.
    Other,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub computers: Vec<Computer>,
    /// Everything found on the local network except this computer.
    pub devices: Vec<Device>,
    pub scanning: bool,
    pub addresses: Vec<String>,
    pub controlled_by: Option<String>,
    /// The computer that uses this one as a monitor.
    pub showing: Option<String>,
    /// Number, name and use of every connected phone.
    pub phones: Vec<(u64, String, PhoneUse)>,
    /// Phones that can be opened from here and are not in use: id, name, and
    /// whether one is being opened.
    pub known_phones: Vec<(NodeId, String, bool)>,
    pub locked: bool,
    pub transfer: Option<(bool, String, Progress)>,
    pub pairing: Pairing,
    pub network_error: Option<String>,
    pub notice: Option<String>,
    /// Computers of others on the network and those that were used before.
    pub team: Vec<Teammate>,
    /// The attempt to reach one of them.
    pub dialog: Dialog,
    /// Whoever sees this computer, or asks to.
    pub incoming: Option<Incoming>,
    pub internet: InternetStatus,
}

impl Scan {
    fn merge(&mut self, found: Vec<Found>) {
        let now = Instant::now();
        for mut device in found {
            if let Some((known, _)) = self.found.get(&device.address) {
                // A reply can get lost; keep what is known already.
                if device.name.is_none() {
                    device.name.clone_from(&known.name);
                }
                if device.kind == DeviceKind::Other {
                    device.kind = known.kind;
                }
            }
            self.found.insert(device.address, (device, now));
        }
        self.found.retain(|_, (_, seen)| seen.elapsed() < DEVICE_TIMEOUT);
    }
}

impl State {
    /// The kind of a computer that runs Parapar.
    fn kind_of(&self, id: NodeId) -> DeviceKind {
        self.nearby.get(&id).map_or(DeviceKind::WindowsPc, |n| n.announcement.kind)
    }

    /// What Parapar computers say about themselves goes before search results.
    fn devices(&self) -> Vec<Device> {
        let linked = self.links.iter().filter_map(|(id, link)| {
            let name = Some(self.router.layout.get(*id)?.name.clone());
            let address = link.remote.ip();
            Some(Device { name, kind: self.kind_of(*id), address, status: DeviceStatus::Connected })
        });
        let mut devices: Vec<Device> = linked.collect();
        for (id, nearby) in &self.nearby {
            // Members of the group connect by themselves.
            if !self.links.contains_key(id) && !nearby.announcement.is_in_group(&self.settings.group_key) {
                devices.push(Device {
                    name: Some(nearby.announcement.name.clone()),
                    kind: nearby.announcement.kind,
                    address: nearby.address.ip(),
                    status: DeviceStatus::Ready(nearby.address),
                });
            }
        }
        let known: HashSet<IpAddr> = devices
            .iter()
            .map(|device| device.address)
            .chain(self.nearby.values().map(|nearby| nearby.address.ip()))
            .collect();
        for (found, _) in self.scan.found.values() {
            let address = IpAddr::V4(found.address);
            if !known.contains(&address) {
                let status = DeviceStatus::without_parapar(found.kind);
                devices.push(Device { name: found.name.clone(), kind: found.kind, address, status });
            }
        }
        devices.sort_by(|a, b| {
            let key = |d: &Device| (d.status, d.kind == DeviceKind::Other, d.name.is_none(), d.name.clone(), d.address);
            key(a).cmp(&key(b))
        });
        devices
    }
}

impl DeviceStatus {
    fn without_parapar(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::WindowsPc | DeviceKind::WindowsLaptop => Self::NeedsParapar,
            DeviceKind::MacBook | DeviceKind::Mac | DeviceKind::Linux => Self::Unsupported,
            _ => Self::Other,
        }
    }
}

impl Engine {
    pub fn new(
        path: PathBuf,
        downloads: PathBuf,
        platform: Arc<dyn Platform>,
        changed: Box<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        let mut settings = Settings::load(&path);
        if let Some(screen) = platform.screen() {
            if settings.layout.upsert(settings.id, &settings.name, &screen) {
                settings.layout.touch(settings.id);
            }
        }
        let router = Router::new(
            settings.id,
            settings.layout.clone(),
            settings.switching.clone(),
            settings.control.clone(),
        );
        Arc::new(Self {
            clipboard: Watcher::new(&*platform),
            platform,
            state: Mutex::new(State {
                settings,
                unsaved: true,
                router,
                links: HashMap::new(),
                nearby: HashMap::new(),
                connecting: HashSet::new(),
                controlled_by: None,
                transfers: HashMap::new(),
                pairing: Pairing::Idle,
                pairing_link: None,
                pin_sender: None,
                pairing_failures: 0,
                pairing_blocked_until: None,
                network_error: None,
                notice: None,
                scan: Scan::default(),
                projections: HashMap::new(),
                showing: None,
                phones: HashMap::new(),
                opening: HashSet::new(),
                shows_blocked: false,
                remote: remote::Remote::default(),
            }),
            path,
            downloads,
            changed,
            connections: AtomicUsize::new(0),
            internet: Mutex::default(),
            started: Instant::now(),
        })
    }

    /// Starts all background work.
    pub fn start(self: &Arc<Self>) {
        // Leftovers of earlier runs; nothing can still be pasting them.
        let _ = std::fs::remove_dir_all(&self.downloads);
        let port = self.lock().settings.port;
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Ok(listener) => {
                let engine = self.clone();
                std::thread::spawn(move || engine.accept(listener));
            }
            Err(error) => self.lock().network_error = Some(format!("Port {port} is not available: {error}")),
        }
        let discovery = match Discovery::new(port) {
            Ok(discovery) => Some(Arc::new(discovery)),
            Err(error) => {
                let problem = format!("Computers nearby cannot be found, UDP port {port} is not available: {error}");
                self.lock().network_error.get_or_insert(problem);
                None
            }
        };
        if let Some(discovery) = discovery.clone() {
            let engine = self.clone();
            std::thread::spawn(move || engine.listen(&discovery));
        }
        let engine = self.clone();
        std::thread::spawn(move || engine.tick(discovery.as_deref()));
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    // ----- Input -----

    /// Called for every local input event. Returns true if the event went to
    /// another computer and must not reach local programs. Never blocks on I/O.
    pub fn handle(&self, event: InputEvent) -> bool {
        let now = Instant::now();
        let mut state = self.lock();
        // The window with the picture often does not get the keyboard.
        let is_escape = matches!(event, InputEvent::Key { key, down: true } if key.vk == VK_ESCAPE);
        if is_escape && state.router.controlling().is_none() {
            if let Some(showing) = &state.showing {
                showing.end();
                return true;
            }
        }
        if let InputEvent::Key { key, down } = event {
            if state.router.controlling().is_none() && state.remote.key(key, down) {
                return true;
            }
        }
        let before = (state.router.controlling(), state.router.locked);
        let router = &mut state.router;
        let Outcome { swallow, actions } = match event {
            InputEvent::Move { current, to } if router.controlling().is_some() => {
                router.remote_move(to.x - current.x, to.y - current.y, now)
            }
            InputEvent::Move { to, .. } => {
                let skip = router.switching.skip_fullscreen;
                router.local_move(to, now, || skip && self.platform.is_full_screen_app_active())
            }
            InputEvent::Button { button, down } => router.button(button, down),
            InputEvent::Wheel { dx, dy } => router.wheel(dx, dy),
            InputEvent::Key { key, down } => router.key(key, down),
        };
        self.perform(&state, actions);
        let after = (state.router.controlling(), state.router.locked);
        drop(state);
        if before != after {
            (self.changed)();
        }
        swallow
    }

    /// Runs with the state locked, so that actions keep the order in which the
    /// router decided them. Everything here only queues work.
    fn perform(&self, state: &State, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Send(id, message) => {
                    if let Some(link) = state.links.get(&id) {
                        link.outbox.send(message);
                    }
                }
                Action::Park => {
                    self.platform.pointer(PointerCommand::Park { dim: state.router.control.dim });
                }
                Action::Unpark(point) => self.platform.pointer(PointerCommand::Unpark(point)),
            }
        }
    }

    // ----- For the user interface -----

    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    /// Applies edited settings. The id, key, addresses and layout have their own methods.
    pub fn update_settings(&self, edited: &Settings) {
        let mut state = self.lock();
        let name = printable(edited.name.trim());
        let current = &mut state.settings;
        current.theme = edited.theme;
        current.find_devices = edited.find_devices;
        current.find_updates = edited.find_updates;
        current.accept_screens = edited.accept_screens;
        current.accept_phones = edited.accept_phones;
        current.accept_remote = edited.accept_remote;
        current.internet = edited.internet;
        current.switching = edited.switching.clone();
        current.control = edited.control.clone();
        current.exchange = edited.exchange.clone();
        current.port = edited.port;
        if !name.is_empty() {
            current.name = name;
        }
        state.unsaved = true;
        state.router.switching = edited.switching.clone();
        state.router.control = edited.control.clone();
        drop(state);
        self.refresh_own_screen();
        (self.changed)();
    }

    /// Remembers a computer that discovery cannot find.
    pub fn add_address(&self, address: String) {
        let mut state = self.lock();
        if !state.settings.addresses.contains(&address) {
            state.settings.addresses.push(address);
            state.unsaved = true;
        }
    }

    pub fn remove_address(&self, address: &str) {
        let mut state = self.lock();
        state.settings.addresses.retain(|known| known != address);
        state.unsaved = true;
    }

    pub fn save_now(&self) {
        let mut state = self.lock();
        if !state.unsaved {
            return;
        }
        let mut settings = state.settings.clone();
        settings.layout = state.router.layout.clone();
        state.unsaved = false;
        drop(state);
        if let Err(error) = settings.save(&self.path) {
            self.notify(format!("Settings could not be saved: {error}"));
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.lock();
        let me = state.settings.id;
        let active = state.router.controlling().unwrap_or(me);
        let name = |id: NodeId| {
            state.router.layout.get(id).map_or_else(|| "another computer".to_owned(), |c| c.name.clone())
        };
        let computers = state
            .router
            .layout
            .computers
            .iter()
            .map(|placement| {
                let link = state.links.get(&placement.id);
                Computer {
                    placement: placement.clone(),
                    is_me: placement.id == me,
                    kind: if placement.id == me { self.platform.device_kind() } else { state.kind_of(placement.id) },
                    online: state.router.is_online(placement.id),
                    controlled: placement.id == active,
                    latency: link.and_then(|link| link.latency),
                    slowest: link.and_then(|link| link.answers.iter().max().copied()),
                    address: link.map(|link| link.remote.ip().to_string()),
                    projection: state.projections.get(&placement.id).map(|p| (p.projection, p.is_shown)),
                }
            })
            .collect();
        let mut phones: Vec<_> = state.phones.iter().map(|(id, p)| (*id, p.name.clone(), p.purpose)).collect();
        phones.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
        let known_phones = state.settings.phones.iter()
            .filter(|known| state.phones.values().all(|phone| phone.id != known.id))
            .map(|known| (known.id, known.name.clone(), state.opening.contains(&known.id)))
            .collect();
        Snapshot {
            computers,
            phones,
            known_phones,
            devices: state.devices(),
            scanning: state.scan.running,
            addresses: state.settings.addresses.clone(),
            controlled_by: state.controlled_by.map(name),
            showing: state.showing.as_ref().map(|showing| name(showing.id)),
            locked: state.router.locked,
            transfer: state.transfers.iter().next().map(|(&(id, sending), &p)| (sending, name(id), p)),
            pairing: state.pairing.clone(),
            network_error: state.network_error.clone(),
            notice: state
                .notice
                .as_ref()
                .filter(|(at, _)| at.elapsed() < Duration::from_secs(8))
                .map(|(_, text)| text.clone()),
            team: state.team(),
            dialog: state.remote.dialog.clone(),
            incoming: state.remote.incoming(),
            internet: state.remote.internet.clone(),
        }
    }

    /// Whether a restart would interrupt somebody, here or on another device.
    pub fn is_in_use(&self) -> bool {
        let state = self.lock();
        state.router.controlling().is_some()
            || state.controlled_by.is_some()
            || state.showing.is_some()
            || state.remote.is_in_use()
            || !matches!(state.remote.dialog, Dialog::Idle | Dialog::Failed { .. })
            || !matches!(state.pairing, Pairing::Idle | Pairing::Failed(_) | Pairing::Done(_))
            || !state.projections.is_empty()
            || !state.phones.is_empty()
            || !state.opening.is_empty()
            || !state.transfers.is_empty()
    }

    /// The user interface calls this while it shows the devices. They are only
    /// searched for then, to leave the network alone the rest of the time.
    pub fn watch_devices(&self) {
        self.lock().scan.watched = Some(Instant::now());
    }

    /// Searches again without waiting for the next round.
    pub fn search_again(&self) {
        self.lock().scan.started = None;
    }

    pub fn set_locked(&self, locked: bool) {
        self.lock().router.locked = locked;
        (self.changed)();
    }

    pub fn switch_to(&self, id: NodeId) {
        let mut state = self.lock();
        let actions = state.router.switch_to(id);
        self.perform(&state, actions);
        drop(state);
        (self.changed)();
    }

    pub fn move_computer(&self, id: NodeId, wanted: Point) {
        self.edit_layout(|layout| layout.place(id, wanted));
    }

    /// Removes a computer that is offline from the layout.
    pub fn forget(&self, id: NodeId) {
        self.edit_layout(|layout| layout.remove(id));
    }

    /// Disconnects from all computers. The new key means none of them can
    /// come back without pairing again.
    pub fn leave_group(&self) {
        let mut state = self.lock();
        let me = state.settings.id;
        let own = state.router.layout.get(me).cloned();
        let mut layout = Layout::default();
        layout.computers.extend(own.map(|c| Placement { offset: Point { x: 0, y: 0 }, ..c }));
        self.change_group(&mut state, GroupKey(random()), layout);
        drop(state);
        (self.changed)();
    }

    fn edit_layout(&self, edit: impl FnOnce(&mut Layout)) {
        let mut state = self.lock();
        edit(&mut state.router.layout);
        self.publish_layout(&mut state);
        drop(state);
        (self.changed)();
    }

    fn publish_layout(&self, state: &mut State) {
        let me = state.settings.id;
        state.router.layout.touch(me);
        state.router.layout_changed();
        state.unsaved = true;
        for link in state.links.values() {
            link.outbox.send(Message::Layout(state.router.layout.clone()));
        }
    }

    fn change_group(&self, state: &mut State, key: GroupKey, layout: Layout) {
        let actions = state.router.go_home();
        self.perform(state, actions);
        for (_, link) in state.links.drain() {
            link.outbox.close();
        }
        for running in state.projections.values() {
            running.stop.store(true, Ordering::SeqCst);
        }
        if let Some(showing) = &state.showing {
            showing.outbox.close();
        }
        for phone in state.phones.values() {
            phone.outbox.close();
        }
        state.settings.group_key = key;
        // They only know the previous key.
        state.settings.phones.clear();
        state.router.layout = layout;
        state.unsaved = true;
    }

    fn notify(&self, text: String) {
        self.lock().notice = Some((Instant::now(), text));
        (self.changed)();
    }

    // ----- Background work -----

    fn clock(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    fn tick(self: &Arc<Self>, discovery: Option<&Discovery>) {
        let long_ago = Instant::now() - Duration::from_secs(60).min(self.started.elapsed());
        let (mut pinged, mut announced, mut dialled) = (long_ago, None::<Instant>, None::<Instant>);
        loop {
            std::thread::sleep(TICK);
            self.share_clipboard();
            self.save_now();
            self.follow_internet_setting();
            if pinged.elapsed() >= PING_INTERVAL {
                pinged = Instant::now();
                self.refresh_own_screen();
                for link in self.lock().links.values() {
                    link.outbox.send(Message::Ping(self.clock()));
                }
            }
            if announced.is_none_or(|at| at.elapsed() >= ANNOUNCE_INTERVAL) {
                announced = Some(Instant::now());
                let state = self.lock();
                let s = &state.settings;
                let announcement = Announcement::new(s.id, &s.name, self.platform.device_kind(), s.port, &s.group_key);
                drop(state);
                if let Some(discovery) = discovery {
                    discovery.announce(&announcement);
                }
                self.connect_to_nearby();
            }
            self.find_devices();
            if dialled.is_none_or(|at| at.elapsed() >= DIRECT_INTERVAL) {
                dialled = Some(Instant::now());
                self.connect_to_saved_addresses();
            }
        }
    }

    fn find_devices(self: &Arc<Self>) {
        let mut state = self.lock();
        let is_wanted = state.settings.find_devices;
        // The search sends hundreds of packets, which can make the pointer and
        // pictures stutter on Wi-Fi.
        let is_in_use = state.router.controlling().is_some()
            || state.controlled_by.is_some()
            || state.showing.is_some()
            || !state.projections.is_empty()
            || !state.phones.is_empty()
            || state.remote.is_in_use();
        let scan = &mut state.scan;
        if !is_wanted {
            scan.found.clear();
        }
        let is_watched = scan.watched.is_some_and(|at| at.elapsed() < WATCH_TIMEOUT);
        let is_due = scan.started.is_none_or(|at| at.elapsed() >= SCAN_INTERVAL);
        if !is_wanted || is_in_use || !is_watched || !is_due || scan.running {
            return;
        }
        scan.started = Some(Instant::now());
        scan.running = true;
        drop(state);
        (self.changed)();
        let engine = self.clone();
        std::thread::spawn(move || {
            let found = scan::scan(&*engine.platform);
            let mut state = engine.lock();
            state.scan.running = false;
            state.scan.merge(found);
            drop(state);
            (engine.changed)();
        });
    }

    fn refresh_own_screen(&self) {
        let Some(screen) = self.platform.screen().filter(Screen::is_valid) else { return };
        let mut state = self.lock();
        let (id, name) = (state.settings.id, state.settings.name.clone());
        if state.router.layout.upsert(id, &name, &screen) {
            self.publish_layout(&mut state);
            drop(state);
            (self.changed)();
        }
    }

    fn listen(self: &Arc<Self>, discovery: &Discovery) {
        loop {
            let (mut announcement, ip) = discovery.receive();
            announcement.name = printable(&announcement.name);
            let address = SocketAddr::new(ip, announcement.port);
            let now = Instant::now();
            let mut state = self.lock();
            // The cap keeps a flood of fake announcements from filling memory.
            if announcement.id == state.settings.id
                || (state.nearby.len() >= 64 && !state.nearby.contains_key(&announcement.id))
            {
                continue;
            }
            let id = announcement.id;
            let first_seen = state.nearby.get(&id).map(|n| n.first_seen);
            let nearby = Nearby { announcement, address, first_seen: first_seen.unwrap_or(now), last_seen: now };
            state.nearby.insert(id, nearby);
            drop(state);
            if first_seen.is_none() {
                self.connect_to_nearby();
                (self.changed)();
            }
        }
    }

    fn connect_to_nearby(self: &Arc<Self>) {
        let mut state = self.lock();
        let count = state.nearby.len();
        state.nearby.retain(|_, n| n.last_seen.elapsed() < NEARBY_TIMEOUT);
        let lost_some = state.nearby.len() != count;
        let me = state.settings.id;
        let targets: Vec<SocketAddr> = state
            .nearby
            .iter()
            .filter(|(id, n)| {
                n.announcement.is_in_group(&state.settings.group_key)
                    && !state.links.contains_key(id)
                    && (me < **id || n.first_seen.elapsed() > SECOND_CHANCE)
            })
            .map(|(_, n)| n.address)
            .collect();
        drop(state);
        if lost_some {
            (self.changed)();
        }
        for address in targets {
            self.connect(address);
        }
    }

    fn connect_to_saved_addresses(self: &Arc<Self>) {
        let state = self.lock();
        let port = state.settings.port;
        let addresses = state.settings.addresses.clone();
        let connected: Vec<SocketAddr> =
            state.links.values().flat_map(|link| [link.remote, link.listening]).collect();
        drop(state);
        for text in addresses {
            // Looking up a name can take seconds.
            let engine = self.clone();
            let connected = connected.clone();
            std::thread::spawn(move || {
                if let Ok(address) = resolve(&text, port) {
                    if !connected.contains(&address) {
                        engine.connect(address);
                    }
                }
            });
        }
    }

    fn connect(self: &Arc<Self>, address: SocketAddr) {
        if !self.lock().connecting.insert(address) {
            return;
        }
        let engine = self.clone();
        std::thread::spawn(move || {
            let connected = net::connect(address).and_then(|mut stream| {
                net::write_frame(&mut stream, LINK_TAG)?;
                Ok(stream)
            });
            engine.lock().connecting.remove(&address);
            // Failures are normal here: the other computer may be switched off.
            if let Ok(stream) = connected {
                let _ = engine.link(stream, Handshake::Initiator);
            }
        });
    }

    fn accept(self: &Arc<Self>, listener: TcpListener) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            let engine = self.clone();
            std::thread::spawn(move || engine.count_connection(|| engine.incoming(stream)));
        }
    }

    /// Refuses connections beyond a limit that normal use never reaches.
    fn count_connection(&self, serve: impl FnOnce() -> Result<()>) {
        if self.connections.fetch_add(1, Ordering::SeqCst) < MAX_CONNECTIONS {
            let _ = serve();
        }
        self.connections.fetch_sub(1, Ordering::SeqCst);
    }

    fn incoming(self: &Arc<Self>, mut stream: TcpStream) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        match net::read_frame(&mut stream)?.as_slice() {
            LINK_TAG => self.link(stream, Handshake::Responder),
            PAIR_TAG => self.show_pin(stream),
            SCREEN_TAG => self.show_screen(stream),
            PHONE_TAG => self.serve_phone(stream),
            REMOTE_TAG => {
                let from = stream.peer_addr()?.ip().to_string();
                self.serve_teammate(stream, from)
            }
            _ => bail!("unknown connection type"),
        }
    }

    // ----- Links -----

    fn link(self: &Arc<Self>, stream: TcpStream, role: Handshake) -> Result<()> {
        let initiated = matches!(role, Handshake::Initiator);
        let remote = stream.peer_addr()?;
        let key = self.lock().settings.group_key.clone();
        let (mut receiver, outbox) = net::secure(stream, &key.0, role)?;
        let result = self.greet(&mut receiver, &outbox, &key, initiated, remote).and_then(|(id, serial)| {
            let mut held = Held::new(&*self.platform);
            let result = self.receive(id, &mut receiver, &outbox, &mut held);
            held.release_all();
            self.unregister(id, serial);
            result
        });
        outbox.close();
        result
    }

    /// Exchanges introductions and registers the link.
    fn greet(
        &self,
        receiver: &mut Receiver,
        outbox: &Outbox,
        key: &GroupKey,
        initiated: bool,
        remote: SocketAddr,
    ) -> Result<(NodeId, u64)> {
        let state = self.lock();
        let me = state.settings.id;
        let own = state.router.layout.get(me).context("no screen is available")?;
        outbox.send(Message::Hello {
            version: VERSION,
            id: me,
            name: own.name.clone(),
            port: state.settings.port,
            screen: own.screen.clone(),
            layout: state.router.layout.clone(),
        });
        drop(state);

        let Message::Hello { version, id, name, port, screen, layout } = receiver.receive()? else {
            bail!("unexpected first message");
        };
        ensure!(version == VERSION, "different version");
        ensure!(id != me, "connected to itself");
        ensure!(screen.is_valid() && layout.is_valid(), "invalid screen");

        let mut state = self.lock();
        ensure!(state.settings.group_key == *key, "the group changed meanwhile");
        let initiator = if initiated { me } else { id };
        if let Some(existing) = state.links.get(&id) {
            // Both may have connected at once. Each side keeps the link that the
            // lower id opened. The same initiator again means it reconnected.
            ensure!(initiator <= existing.initiator, "already connected");
            existing.outbox.close();
        }
        let serial = u64::from_le_bytes(random());
        let listening = SocketAddr::new(remote.ip(), port);
        let link = Link { outbox: outbox.clone(), initiator, serial, latency: None, answers: VecDeque::new(), remote, listening };
        state.links.insert(id, link);
        state.router.set_online(id, true);
        self.adopt_layout(&mut state, layout);
        if state.router.layout.upsert(id, &printable(&name), &screen) {
            self.publish_layout(&mut state);
        }
        drop(state);
        (self.changed)();
        Ok((id, serial))
    }

    /// Takes over a newer layout, making sure this computer stays in it.
    fn adopt_layout(&self, state: &mut State, layout: Layout) {
        if !layout.is_newer_than(&state.router.layout) {
            return;
        }
        let me = state.settings.id;
        let own = state.router.layout.get(me).cloned();
        state.router.layout = layout;
        state.router.layout_changed();
        state.unsaved = true;
        if let Some(own) = own {
            if state.router.layout.upsert(me, &own.name, &own.screen) {
                self.publish_layout(state);
            }
        }
    }

    fn unregister(&self, id: NodeId, serial: u64) {
        let mut state = self.lock();
        if state.links.get(&id).is_none_or(|link| link.serial != serial) {
            return;
        }
        let actions = state.router.set_online(id, false);
        self.perform(&state, actions);
        state.links.remove(&id);
        state.transfers.retain(|(peer, _), _| *peer != id);
        if state.controlled_by == Some(id) {
            state.controlled_by = None;
        }
        drop(state);
        (self.changed)();
    }

    fn receive(
        self: &Arc<Self>,
        id: NodeId,
        receiver: &mut Receiver,
        outbox: &Outbox,
        held: &mut Held,
    ) -> Result<()> {
        // Clipboard data goes to its own thread: writing files must not delay input.
        let (clipboard, incoming) = mpsc::channel();
        let engine = self.clone();
        std::thread::spawn(move || engine.receive_clipboard(id, incoming));
        prioritise_thread();
        loop {
            match receiver.receive()? {
                Message::Enter(point) => {
                    let mut state = self.lock();
                    // Someone took over this computer while it controlled another.
                    let actions = state.router.go_home();
                    self.perform(&state, actions);
                    state.controlled_by = Some(id);
                    drop(state);
                    self.platform.move_to(point);
                    (self.changed)();
                }
                Message::Move(point) => self.platform.move_to(point),
                Message::Button { button, down } => held.button(button, down),
                Message::Wheel { dx, dy } => self.platform.wheel(dx, dy),
                Message::Key { key, down } => held.key(key, down),
                Message::Leave => {
                    held.release_all();
                    let mut state = self.lock();
                    if state.controlled_by == Some(id) {
                        state.controlled_by = None;
                    }
                    drop(state);
                    (self.changed)();
                }
                Message::Ping(sent) => {
                    let is_controlled = self.lock().controlled_by == Some(id);
                    let blocked = if is_controlled { self.platform.blocked() } else { None };
                    outbox.send(blocked.map_or(Message::Pong(sent), |blocked| Message::PongBlocked(sent, blocked)));
                }
                message @ (Message::Pong(sent) | Message::PongBlocked(sent, _)) => {
                    if let Message::PongBlocked(_, blocked) = message {
                        self.leave_blocked(id, blocked);
                    }
                    let latency = Duration::from_micros(self.clock().saturating_sub(sent));
                    if let Some(link) = self.lock().links.get_mut(&id) {
                        // Smoothed, so the number on screen does not flicker.
                        link.answers.push_back(latency);
                        if link.answers.len() > ANSWERS {
                            link.answers.pop_front();
                        }
                        link.latency = Some(link.latency.map_or(latency, |old| (old * 3 + latency) / 4));
                    }
                }
                Message::Layout(layout) => {
                    ensure!(layout.is_valid(), "invalid layout");
                    self.adopt_layout(&mut self.lock(), layout);
                    (self.changed)();
                }
                message @ (Message::ClipStart { .. }
                | Message::ClipFile { .. }
                | Message::ClipData(_)
                | Message::ClipEnd) => {
                    let _ = clipboard.send(message);
                }
                _ => bail!("unexpected message"),
            }
        }
    }

    /// Takes the pointer back from a computer that ignores it. Otherwise it
    /// would be visible on neither of the two.
    fn leave_blocked(self: &Arc<Self>, id: NodeId, blocked: Blocked) {
        let mut state = self.lock();
        if state.router.controlling() != Some(id) {
            return;
        }
        let name = state.router.layout.get(id).map_or_else(String::new, |computer| computer.name.clone());
        let actions = state.router.go_home();
        self.perform(&state, actions);
        let is_shown = std::mem::replace(&mut state.shows_blocked, true);
        drop(state);
        let text = match blocked {
            Blocked::ByProgram => format!(
                "{name} shows a program with administrator rights. Open Parapar there: General > Restart as administrator"
            ),
            Blocked::ByWindows => format!("{name} shows a question of Windows or is locked. Please answer it there"),
        };
        self.notify(text.clone());
        if is_shown {
            return;
        }
        let engine = self.clone();
        std::thread::spawn(move || {
            let (close, closed) = mpsc::channel();
            let sign = engine.platform.open_notice(&text, "OK", Box::new(move || {
                let _ = close.send(());
            }));
            let _ = closed.recv_timeout(NOTICE_TIME);
            drop(sign);
            engine.lock().shows_blocked = false;
        });
    }

    // ----- Using other computers as monitors -----

    pub fn extra_monitors(&self) -> ExtraMonitors {
        self.platform.extra_monitors()
    }

    /// Uses another computer as a monitor until `stop_projection`.
    pub fn start_projection(self: &Arc<Self>, id: NodeId, projection: Projection) {
        let mut state = self.lock();
        let Some(address) = state.links.get(&id).map(|link| link.listening) else { return };
        if state.projections.contains_key(&id) {
            return;
        }
        let used = state.projections.values().filter(|p| p.projection == Projection::Extend).count();
        let is_full = matches!(self.platform.extra_monitors(), ExtraMonitors::Available(count) if used >= count);
        if projection == Projection::Extend && is_full {
            drop(state);
            return self.notify("All additional monitors are in use.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        state.projections.insert(id, Running { projection, is_shown: false, stop: stop.clone() });
        let actions = state.router.set_monitor(id, true);
        self.perform(&state, actions);
        drop(state);
        (self.changed)();
        let engine = self.clone();
        std::thread::spawn(move || {
            let result = engine.project(id, address, projection, &stop);
            let mut state = engine.lock();
            let was_shown = state.projections.remove(&id).is_some_and(|running| running.is_shown);
            state.router.set_monitor(id, false);
            let name = state.router.layout.get(id).map_or_else(|| "The other computer".into(), |c| c.name.clone());
            drop(state);
            match result {
                Err(error) if was_shown => engine.notify(format!("{name} is no longer a monitor: {error:#}")),
                Err(error) => engine.notify(format!("{name} cannot be used as a monitor: {error:#}")),
                Ok(()) => (engine.changed)(),
            }
        });
    }

    pub fn stop_projection(&self, id: NodeId) {
        if let Some(running) = self.lock().projections.get(&id) {
            running.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Stops showing the picture of another computer here.
    pub fn stop_showing(&self) {
        if let Some(showing) = &self.lock().showing {
            showing.end();
        }
    }

    fn project(&self, id: NodeId, address: SocketAddr, projection: Projection, stop: &AtomicBool) -> Result<()> {
        let mut stream = net::connect(address)?;
        net::write_frame(&mut stream, SCREEN_TAG)?;
        let state = self.lock();
        let (me, key) = (state.settings.id, state.settings.group_key.clone());
        let layout = &state.router.layout;
        let target = layout.get(id).context("it is not known")?;
        let monitor = target.screen.monitors[0];
        let own = layout.get(me).context("no screen is available")?.offset;
        // The same place that the other computer has on the desk.
        let corner = target.offset;
        let position =
            Point { x: corner.x + monitor.left - own.x, y: corner.y + monitor.top - own.y };
        drop(state);

        let (mut receiver, outbox) = net::secure_screen(stream, &key.0, Handshake::Initiator)
            .context("Parapar 0.4 or newer is needed there")?;
        let result = (|| {
            outbox.send(Message::ScreenStart { version: SCREEN_VERSION, id: me });
            match receiver.receive()? {
                Message::ScreenAccept => {}
                Message::ScreenRefuse(reason) => bail!("{}", printable(&reason)),
                _ => bail!("unexpected answer"),
            }
            // Adding a monitor can take seconds.
            outbox.keep_alive();
            let size = (monitor.width() as u32, monitor.height() as u32);
            let mut capture = self.platform.open_capture(projection, size, position)?;
            if let Some(running) = self.lock().projections.get_mut(&id) {
                running.is_shown = true;
            }
            (self.changed)();
            projector::send(&mut *capture, receiver, &outbox, stop, |_| false)
        })();
        outbox.close();
        result
    }

    fn show_screen(self: &Arc<Self>, stream: TcpStream) -> Result<()> {
        let key = self.lock().settings.group_key.clone();
        let (mut receiver, outbox) = net::secure_screen(stream, &key.0, Handshake::Responder)?;
        let result = self.show_screen_on(&mut receiver, &outbox);
        outbox.close();
        result
    }

    fn show_screen_on(self: &Arc<Self>, receiver: &mut Receiver, outbox: &Outbox) -> Result<()> {
        let Message::ScreenStart { version, id } = receiver.receive()? else { bail!("unexpected first message") };
        let mut state = self.lock();
        let refusal = if version != SCREEN_VERSION {
            Some("both computers need the same version of Parapar")
        } else if !state.settings.accept_screens {
            Some("this is switched off in its settings")
        } else if !state.links.contains_key(&id) {
            Some("it is not connected")
        } else if state.showing.is_some() || !state.projections.is_empty() {
            Some("it is already in use for another screen")
        } else {
            None
        };
        if let Some(reason) = refusal {
            outbox.send(Message::ScreenRefuse(reason.into()));
            return Ok(());
        }
        state.showing = Some(Showing { id, outbox: outbox.clone() });
        drop(state);
        (self.changed)();

        let stage = Arc::new(Mutex::new(Stage::default()));
        let engine = self.clone();
        let closed = Box::new(move || engine.stop_showing());
        let result = self.platform.open_viewer(stage.clone(), closed).and_then(|viewer| {
            outbox.send(Message::ScreenAccept);
            projector::show(receiver, outbox, &stage, &*viewer, |_| false)
        });
        self.lock().showing = None;
        (self.changed)();
        result
    }

    // ----- Phones -----

    /// Ends the connection with a phone.
    pub fn disconnect_phone(&self, number: u64) {
        if let Some(phone) = self.lock().phones.get(&number) {
            phone.end();
        }
    }

    fn serve_phone(self: &Arc<Self>, stream: TcpStream) -> Result<()> {
        let address = stream.peer_addr()?.ip();
        let key = self.lock().settings.group_key.clone();
        let (mut receiver, outbox) = net::secure_screen(stream, &key.0, Handshake::Responder)?;
        let (version, id, name, purpose) = match receiver.receive()? {
            Message::PhoneShows { version, id, name } => (version, id, name, PhoneUse::Shown),
            Message::PhoneControls { version, id, name } => (version, id, name, PhoneUse::Controls),
            Message::PhoneWaits { id, name, port, .. } => {
                self.remember_phone(KnownPhone { id, name: printable(&name), address, port });
                outbox.send(Message::ScreenAccept);
                outbox.close();
                return Ok(());
            }
            _ => bail!("unexpected first message"),
        };
        let mut state = self.lock();
        let refusal = if version != SCREEN_VERSION {
            Some("The phone and this computer need the same version of Parapar.")
        } else if !state.settings.accept_phones {
            Some("Phones are switched off in the settings of this computer.")
        } else if state.phones.len() >= MAX_PHONES {
            Some("Too many phones are connected to this computer.")
        } else {
            None
        };
        if let Some(reason) = refusal {
            outbox.send(Message::ScreenRefuse(reason.into()));
            outbox.close();
            return Ok(());
        }
        let number = u64::from_le_bytes(random());
        let name = printable(&name);
        state.opening.remove(&id);
        state.phones.insert(number, Phone { id, name: name.clone(), purpose, outbox: outbox.clone() });
        drop(state);
        (self.changed)();
        let result = match purpose {
            PhoneUse::Shown => self.show_phone(number, &name, &mut receiver, &outbox),
            PhoneUse::Controls => self.obey_phone(receiver, &outbox),
        };
        outbox.close();
        self.lock().phones.remove(&number);
        (self.changed)();
        result
    }

    /// A port of zero means that the phone does not wait any more.
    fn remember_phone(&self, phone: KnownPhone) {
        let mut state = self.lock();
        let phones = &mut state.settings.phones;
        phones.retain(|known| known.id != phone.id);
        if phone.port != 0 {
            if phones.len() >= MAX_KNOWN_PHONES {
                phones.remove(0);
            }
            phones.push(phone);
        }
        state.unsaved = true;
        drop(state);
        (self.changed)();
    }

    /// Removes a phone from the list. It comes back when it connects to the network again.
    pub fn forget_phone(&self, id: NodeId) {
        let mut state = self.lock();
        state.settings.phones.retain(|known| known.id != id);
        state.unsaved = true;
        drop(state);
        (self.changed)();
    }

    /// Asks a phone to show its screen here. The phone then connects like
    /// always, so the picture and the input take the usual way.
    pub fn open_phone(self: &Arc<Self>, id: NodeId) {
        let mut state = self.lock();
        let Some(phone) = state.settings.phones.iter().find(|known| known.id == id).cloned() else { return };
        if !state.opening.insert(id) {
            return;
        }
        drop(state);
        (self.changed)();
        let engine = self.clone();
        std::thread::spawn(move || {
            let result = engine.ask_phone(&phone);
            engine.lock().opening.remove(&id);
            match result {
                Ok(()) => (engine.changed)(),
                Err(error) => engine.notify(format!("{} was not opened: {error}", phone.name)),
            }
        });
    }

    fn ask_phone(&self, phone: &KnownPhone) -> Result<()> {
        let settings = self.settings();
        ensure!(settings.accept_phones, "phones are switched off on this page");
        let caller = Caller { key: &settings.group_key, name: &settings.name, port: settings.port };
        let known = knock::knock(SocketAddr::new(phone.address, phone.port), phone.id, &caller);
        let answer = match known {
            Ok(answer @ (Answer::Opening | Answer::Busy)) => answer,
            // Routers give a phone another address now and then.
            _ => {
                let (address, answer) = knock::search(phone.port, phone.id, &caller)
                    .context("it does not answer. Check that it is switched on and uses the same Wi-Fi")?;
                let mut state = self.lock();
                if let Some(known) = state.settings.phones.iter_mut().find(|known| known.id == phone.id) {
                    known.address = address;
                    state.unsaved = true;
                }
                answer
            }
        };
        ensure!(answer != Answer::Busy, "it is showing its screen on a PC already");
        let deadline = Instant::now() + PHONE_ARRIVAL;
        // `serve_phone` removes it when the phone arrives.
        while self.lock().opening.contains(&phone.id) {
            ensure!(
                Instant::now() < deadline,
                "it answered, but could not connect to this PC. The Windows firewall may block Parapar"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    fn show_phone(
        self: &Arc<Self>,
        number: u64,
        name: &str,
        receiver: &mut Receiver,
        outbox: &Outbox,
    ) -> Result<()> {
        let stage = Arc::new(Mutex::new(Stage::default()));
        let engine = self.clone();
        let input = outbox.clone();
        let events = Box::new(move |event| match event {
            WindowEvent::Closed => engine.disconnect_phone(number),
            WindowEvent::Input(message) => input.send(message),
        });
        let window = self.platform.open_phone_window(stage.clone(), name, events)?;
        outbox.send(Message::ScreenAccept);
        projector::show(receiver, outbox, &stage, &*window, |_| false)
    }

    fn obey_phone(&self, receiver: Receiver, outbox: &Outbox) -> Result<()> {
        outbox.send(Message::ScreenAccept);
        outbox.keep_alive();
        let origin = Point { x: 0, y: 0 };
        let mut capture = self.platform.open_capture(Projection::Duplicate, (0, 0), origin)?;
        let mut held = Held::new(&*self.platform);
        let result = projector::send(&mut *capture, receiver, outbox, &AtomicBool::new(false), |message| {
            match message {
                // The main monitor starts at the origin, like its picture.
                Message::Move(point) => self.platform.move_to(point),
                Message::Button { button, down } => held.button(button, down),
                Message::Wheel { dx, dy } => self.platform.wheel(dx, dy),
                Message::Key { key, down } => held.key(key, down),
                Message::Text(text) => self.platform.text(&text),
                _ => return false,
            }
            true
        });
        held.release_all();
        result
    }

    // ----- Clipboard -----

    fn share_clipboard(self: &Arc<Self>) {
        let Some(content) = self.clipboard.poll(&*self.platform) else { return };
        let state = self.lock();
        let exchange = &state.settings.exchange;
        let is_file = matches!(content, Content::Files(_));
        if !exchange.clipboard || (is_file && !exchange.files) || state.links.is_empty() {
            return;
        }
        let limit = state.settings.max_bytes();
        let links: Vec<(NodeId, Outbox)> =
            state.links.iter().map(|(id, link)| (*id, link.outbox.clone())).collect();
        drop(state);
        let engine = self.clone();
        std::thread::spawn(move || {
            let prepared = match Prepared::new(&content, limit) {
                Ok(prepared) => prepared,
                Err(error) => return engine.notify(format!("The clipboard was not shared: {error}")),
            };
            std::thread::scope(|scope| {
                for (id, outbox) in &links {
                    let (engine, prepared) = (&engine, &prepared);
                    scope.spawn(move || {
                        let sent =
                            prepared.send(outbox, |progress| engine.show_transfer((*id, true), Some(progress)));
                        if let Err(error) = sent {
                            engine.notify(format!("The clipboard was not shared: {error}"));
                        }
                        engine.show_transfer((*id, true), None);
                    });
                }
            });
        });
    }

    fn receive_clipboard(&self, id: NodeId, incoming: mpsc::Receiver<Message>) {
        let limit = self.lock().settings.max_bytes();
        let mut assembler = Assembler::new(self.downloads.clone(), limit);
        for message in incoming {
            let is_start = matches!(message, Message::ClipStart { .. });
            let is_files = matches!(message, Message::ClipStart { kind: crate::protocol::ClipKind::Files, .. });
            if is_start {
                let exchange = self.lock().settings.exchange.clone();
                if !exchange.clipboard || (is_files && !exchange.files) {
                    // Without a start, the assembler ignores everything that follows.
                    assembler = Assembler::new(self.downloads.clone(), self.lock().settings.max_bytes());
                    continue;
                }
            }
            match assembler.push(message) {
                Ok(Some(content)) => self.clipboard.apply(&*self.platform, &content),
                Ok(None) => {}
                Err(error) => self.notify(format!("Clipboard not received: {error}")),
            }
            self.show_transfer((id, false), assembler.progress());
        }
        self.show_transfer((id, false), None);
    }

    fn show_transfer(&self, key: (NodeId, bool), progress: Option<Progress>) {
        // Small transfers finish before anyone could read a progress bar.
        const WORTH_SHOWING: u64 = 2 * 1024 * 1024;
        let progress = progress.filter(|p| p.total >= WORTH_SHOWING);
        let mut state = self.lock();
        let step = |p: Progress| p.done * 100 / p.total.max(1);
        let old = state.transfers.get(&key).copied();
        if old.map(step) == progress.map(step) {
            return;
        }
        match progress {
            Some(progress) => state.transfers.insert(key, progress),
            None => state.transfers.remove(&key),
        };
        drop(state);
        (self.changed)();
    }

    // ----- Pairing -----

    fn offer(&self, state: &State) -> Offer {
        let settings = &state.settings;
        let companions = state.router.layout.computers.len().saturating_sub(1);
        Offer {
            me: Introduction::new(settings.id, &settings.name, companions),
            key: settings.group_key.clone(),
            layout: state.router.layout.clone(),
        }
    }

    /// Another computer wants to connect.
    fn show_pin(self: &Arc<Self>, stream: TcpStream) -> Result<()> {
        let mut state = self.lock();
        ensure!(state.pairing_link.is_none(), "already pairing");
        ensure!(state.pairing_blocked_until.is_none_or(|until| until <= Instant::now()), "too many attempts");
        state.pairing_link = Some(stream.try_clone()?);
        let offer = self.offer(&state);
        drop(state);
        let pin = pairing::new_pin();
        let result = pairing::respond(stream, offer, &pin, |name| {
            self.lock().pairing = Pairing::ShowPin { name: name.to_owned(), pin: pin.clone() };
            (self.changed)();
        });
        let mut state = self.lock();
        if result.is_ok() {
            state.pairing_failures = 0;
        } else if matches!(state.pairing, Pairing::ShowPin { .. }) {
            state.pairing_failures += 1;
            if state.pairing_failures >= PAIRING_FAILURES {
                state.pairing_failures = 0;
                state.pairing_blocked_until = Some(Instant::now() + PAIRING_COOLDOWN);
            }
        }
        drop(state);
        self.finish_pairing(result);
        Ok(())
    }

    /// Connects to a new computer, found nearby or typed in by the user.
    pub fn pair_with(self: &Arc<Self>, target: String) {
        let mut state = self.lock();
        if state.pairing_link.is_some() || state.pairing == Pairing::Connecting {
            return;
        }
        state.pairing = Pairing::Connecting;
        let port = state.settings.port;
        let offer = self.offer(&state);
        let is_nearby = state.nearby.values().any(|n| n.address.to_string() == target);
        drop(state);
        (self.changed)();

        let engine = self.clone();
        std::thread::spawn(move || {
            let mut reached = None;
            let result = resolve(&target, port).and_then(|address| {
                let mut stream = net::connect(address)?;
                net::write_frame(&mut stream, PAIR_TAG)?;
                engine.lock().pairing_link = Some(stream.try_clone()?);
                reached = Some(address);
                pairing::request(stream, offer, |name| {
                    let (sender, receiver) = mpsc::sync_channel(1);
                    let mut state = engine.lock();
                    state.pairing = Pairing::EnterPin { name: name.to_owned() };
                    state.pin_sender = Some(sender);
                    drop(state);
                    (engine.changed)();
                    // Ends with an error when the user cancels.
                    receiver.recv().ok()
                })
            });
            if result.is_ok() && !is_nearby {
                // Discovery does not reach it, so remember where it is.
                engine.add_address(target);
            }
            let joined = result.is_ok();
            engine.finish_pairing(result);
            if let Some(address) = reached.filter(|_| joined) {
                engine.connect(address);
            }
        });
    }

    pub fn enter_pin(&self, pin: String) {
        let mut state = self.lock();
        if let Some(sender) = state.pin_sender.take() {
            state.pairing = Pairing::Checking;
            let _ = sender.send(pin);
        }
    }

    /// Cancels pairing, or closes its result.
    pub fn dismiss_pairing(&self) {
        let mut state = self.lock();
        state.pin_sender = None;
        if let Some(stream) = state.pairing_link.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        state.pairing = Pairing::Idle;
        drop(state);
        (self.changed)();
    }

    fn finish_pairing(&self, result: Result<Joined>) {
        let mut state = self.lock();
        state.pairing_link = None;
        state.pin_sender = None;
        // Idle means the user cancelled, so there is nothing to report.
        let was_cancelled = state.pairing == Pairing::Idle;
        state.pairing = match result {
            Ok(joined) => {
                if let Joined::WeJoin { key, layout } = joined {
                    let me = state.settings.id;
                    let own = state.router.layout.get(me).cloned();
                    self.change_group(&mut state, key, layout);
                    if let Some(own) = own {
                        state.router.layout.upsert(me, &own.name, &own.screen);
                        state.router.layout.touch(me);
                    }
                }
                Pairing::Done("Connected".into())
            }
            Err(_) if was_cancelled => Pairing::Idle,
            Err(error) => Pairing::Failed(error.to_string()),
        };
        drop(state);
        (self.changed)();
    }
}

/// Accepts "192.168.1.5", "desk.local" and either with ":port".
fn resolve(text: &str, default_port: u16) -> Result<SocketAddr> {
    let text = text.trim();
    let found = match text.to_socket_addrs() {
        Ok(found) => found,
        Err(_) => (text, default_port).to_socket_addrs().with_context(|| format!("cannot find {text}"))?,
    };
    let mut found = found;
    found.find(SocketAddr::is_ipv4).with_context(|| format!("cannot find {text}"))
}

/// Tracks what is pressed, so nothing stays stuck when control leaves or the
/// connection drops halfway through a key press.
struct Held<'a> {
    platform: &'a dyn Platform,
    keys: HashSet<Key>,
    buttons: HashSet<Button>,
}

impl<'a> Held<'a> {
    fn new(platform: &'a dyn Platform) -> Self {
        Self { platform, keys: HashSet::new(), buttons: HashSet::new() }
    }

    fn key(&mut self, key: Key, down: bool) {
        // A release without a press belongs to a key that is no longer held.
        if down {
            self.keys.insert(key);
        } else if !self.keys.remove(&key) {
            return;
        }
        self.platform.key(key, down);
    }

    fn button(&mut self, button: Button, down: bool) {
        if down {
            self.buttons.insert(button);
        } else if !self.buttons.remove(&button) {
            return;
        }
        self.platform.button(button, down);
    }

    fn release_all(&mut self) {
        for key in self.keys.drain() {
            self.platform.key(key, false);
        }
        for button in self.buttons.drain() {
            self.platform.button(button, false);
        }
    }
}
