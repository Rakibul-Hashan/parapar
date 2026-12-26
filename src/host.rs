//! The computer with the physical mouse and keyboard.
use crate::net::{self, Handshake, Outbox, Receiver};
use crate::platform::{ClipboardWatcher, InputEvent, Platform, PointerCommand};
use crate::protocol::{self, clipboard_messages, ClipAssembler, Message};
use crate::router::{Action, Outcome, PeerId, Router};
use anyhow::{bail, Result};
use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_CONNECTIONS: usize = 16;
const PING_INTERVAL: Duration = Duration::from_secs(1);
const CLIPBOARD_POLL: Duration = Duration::from_millis(250);

pub struct Host {
    name: String,
    key: [u8; 32],
    platform: Arc<dyn Platform>,
    state: Mutex<State>,
    clipboard: Option<ClipboardWatcher>,
    next_id: AtomicU64,
    connections: AtomicUsize,
    started: Instant,
}

struct State {
    router: Router,
    outboxes: HashMap<PeerId, Outbox>,
}

impl Host {
    pub fn new(name: String, key: [u8; 32], sync_clipboard: bool, platform: Arc<dyn Platform>) -> Arc<Self> {
        Arc::new(Self {
            name,
            key,
            state: Mutex::new(State {
                router: Router::new(platform.screen()),
                outboxes: HashMap::new(),
            }),
            clipboard: sync_clipboard.then(|| ClipboardWatcher::new(&*platform)),
            platform,
            next_id: AtomicU64::new(1),
            connections: AtomicUsize::new(0),
            started: Instant::now(),
        })
    }

    /// Called for every local input event. Returns true if the event was sent
    /// to a peer and must not reach local programs. Never blocks on I/O.
    pub fn handle(&self, event: InputEvent) -> bool {
        let mut state = self.state.lock().unwrap();
        let router = &mut state.router;
        let Outcome { swallow, actions } = match event {
            InputEvent::Move { current, to } if router.is_remote() => {
                router.remote_move(to.x - current.x, to.y - current.y)
            }
            InputEvent::Move { to, .. } => router.local_move(to),
            InputEvent::Button { button, down } => router.button(button, down),
            InputEvent::Wheel { dx, dy } => router.wheel(dx, dy),
            InputEvent::Key { key, down } => router.key(key, down),
        };
        self.perform(&state, actions);
        swallow
    }

    /// Runs with the state locked, so that actions keep the order in which the
    /// router decided them. Everything here only queues work.
    fn perform(&self, state: &State, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Send(id, message) => {
                    if let Some(outbox) = state.outboxes.get(&id) {
                        outbox.send(message);
                    }
                }
                Action::Park => self.platform.pointer(PointerCommand::Park),
                Action::Unpark(point) => self.platform.pointer(PointerCommand::Unpark(point)),
                Action::Notice(text) => {
                    // Console output can block, for example while text is selected in it.
                    std::thread::spawn(move || println!("{text}"));
                }
            }
        }
    }

    /// Accepts peers until the process ends.
    pub fn serve(self: &Arc<Self>, listener: TcpListener) {
        let host = self.clone();
        std::thread::spawn(move || host.background_loop());
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            if self.connections.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                self.connections.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let host = self.clone();
            std::thread::spawn(move || {
                let from = stream.peer_addr().map_or_else(|_| "unknown".into(), |a| a.ip().to_string());
                if let Err(error) = host.connection(stream) {
                    println!("Connection from {from} ended: {error}");
                }
                host.connections.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }

    fn background_loop(&self) {
        let mut last_ping = Instant::now();
        loop {
            std::thread::sleep(CLIPBOARD_POLL);
            if let Some(text) = self.clipboard.as_ref().and_then(|c| c.poll(&*self.platform)) {
                self.share_clipboard(&text, None);
            }
            if last_ping.elapsed() >= PING_INTERVAL {
                last_ping = Instant::now();
                let screen = self.platform.screen();
                let mut state = self.state.lock().unwrap();
                if screen.is_valid() {
                    state.router.set_local_screen(screen);
                }
                for outbox in state.outboxes.values() {
                    outbox.send(Message::Ping(self.clock()));
                }
            }
        }
    }

    fn clock(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    fn share_clipboard(&self, text: &str, except: Option<PeerId>) {
        let state = self.state.lock().unwrap();
        for (_, outbox) in state.outboxes.iter().filter(|(id, _)| Some(**id) != except) {
            outbox.send_clipboard(clipboard_messages(text));
        }
    }

    fn connection(&self, stream: TcpStream) -> Result<()> {
        let (mut receiver, outbox) = net::secure(stream, &self.key, Handshake::Responder)?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let result = self.session(id, &mut receiver, &outbox);
        outbox.close();
        let mut state = self.state.lock().unwrap();
        let actions = state.router.remove_peer(id);
        self.perform(&state, actions);
        state.outboxes.remove(&id);
        result
    }

    fn session(&self, id: PeerId, receiver: &mut Receiver, outbox: &Outbox) -> Result<()> {
        let Message::Hello { version, name, side, screen } = receiver.receive()? else {
            bail!("unexpected first message");
        };
        // Answer first: the peer needs our version to explain a mismatch.
        outbox.send(Message::Welcome { version: protocol::VERSION, name: self.name.clone() });
        if version != protocol::VERSION {
            bail!("the peer runs an incompatible version of Parapar");
        }
        if !screen.is_valid() {
            bail!("the peer reported an invalid screen");
        }
        let name = printable(&name);
        {
            let mut state = self.state.lock().unwrap();
            let actions = state.router.add_peer(id, &name, side, screen).map_err(anyhow::Error::msg)?;
            self.perform(&state, actions);
            state.outboxes.insert(id, outbox.clone());
        }
        println!("Connected: {name} ({side:?})");

        let mut clip = ClipAssembler::default();
        let mut reported_latency = false;
        loop {
            match receiver.receive()? {
                Message::ScreenChanged(screen) if screen.is_valid() => {
                    self.state.lock().unwrap().router.update_peer_screen(id, screen);
                }
                Message::Pong(sent) => {
                    if !reported_latency {
                        reported_latency = true;
                        let millis = self.clock().saturating_sub(sent) as f64 / 1000.0;
                        println!("Round trip to {name}: {millis:.1} ms");
                    }
                }
                Message::Clip { first, last, data } => {
                    if let (Some(text), Some(clipboard)) = (clip.push(first, last, &data)?, &self.clipboard) {
                        self.share_clipboard(&text, Some(id));
                        clipboard.apply(&*self.platform, text);
                    }
                }
                // Peers may never send input to the host.
                other => bail!("unexpected message {other:?}"),
            }
        }
    }
}

/// Peer names are shown in the console; keep control sequences out of it.
fn printable(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(40).collect()
}
