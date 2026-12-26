//! A computer that is controlled by the host.
use crate::geometry::{Screen, Side};
use crate::net::{self, Handshake, Outbox, Receiver};
use crate::platform::{ClipboardWatcher, Platform};
use crate::protocol::{self, clipboard_messages, Button, ClipAssembler, Key, Message};
use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const RETRY_DELAY: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(250);

pub struct Peer {
    pub name: String,
    pub key: [u8; 32],
    pub side: Side,
    pub port: u16,
    pub host_address: Option<String>,
    pub sync_clipboard: bool,
    pub platform: Arc<dyn Platform>,
}

impl Peer {
    /// Connects and reconnects until the process ends.
    pub fn run(&self) -> ! {
        let mut last_error = String::new();
        loop {
            if let Err(error) = self.attempt() {
                // Do not repeat the same line every two seconds.
                let text = format!("{error:#}");
                if text != last_error {
                    println!("Not connected: {text}. Retrying...");
                    last_error = text;
                }
            }
            std::thread::sleep(RETRY_DELAY);
        }
    }

    fn attempt(&self) -> Result<()> {
        let mut result = Ok(());
        for address in self.candidates()? {
            result = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
                .with_context(|| format!("cannot reach {address}"))
                .and_then(|stream| self.connection(stream));
        }
        result
    }

    fn candidates(&self) -> Result<Vec<SocketAddr>> {
        match &self.host_address {
            Some(host) => Ok((host.as_str(), self.port)
                .to_socket_addrs()
                .with_context(|| format!("invalid host address {host}"))?
                .collect()),
            None => net::discover(self.port),
        }
    }

    /// Runs one connection until it breaks.
    pub fn connection(&self, stream: TcpStream) -> Result<()> {
        let (mut receiver, outbox) = net::secure(stream, &self.key, Handshake::Initiator)
            .context("handshake failed, check the pairing code")?;
        let screen = self.platform.screen();
        outbox.send(Message::Hello {
            version: protocol::VERSION,
            name: self.name.clone(),
            side: self.side,
            screen: screen.clone(),
        });

        let clipboard = self.sync_clipboard.then(|| ClipboardWatcher::new(&*self.platform));
        let running = AtomicBool::new(true);
        let mut held = Held::new(&*self.platform);
        let result = std::thread::scope(|scope| {
            scope.spawn(|| self.watch(screen, clipboard.as_ref(), &outbox, &running));
            let result = self.receive(&mut receiver, &outbox, clipboard.as_ref(), &mut held);
            running.store(false, Ordering::SeqCst);
            result
        });
        held.release_all();
        outbox.close();
        result
    }

    fn watch(&self, mut screen: Screen, clipboard: Option<&ClipboardWatcher>, outbox: &Outbox, running: &AtomicBool) {
        while running.load(Ordering::SeqCst) {
            if let Some(text) = clipboard.and_then(|c| c.poll(&*self.platform)) {
                outbox.send_clipboard(clipboard_messages(&text));
            }
            let current = self.platform.screen();
            if current != screen && current.is_valid() {
                outbox.send(Message::ScreenChanged(current.clone()));
                screen = current;
            }
            std::thread::sleep(POLL);
        }
    }

    fn receive(
        &self,
        receiver: &mut Receiver,
        outbox: &Outbox,
        clipboard: Option<&ClipboardWatcher>,
        held: &mut Held,
    ) -> Result<()> {
        let mut clip = ClipAssembler::default();
        loop {
            match receiver.receive()? {
                Message::Welcome { version, name } => {
                    if version != protocol::VERSION {
                        bail!("the host runs an incompatible version of Parapar");
                    }
                    println!("Connected to {name}");
                }
                Message::Move(point) => self.platform.move_to(point),
                Message::Button { button, down } => held.button(button, down),
                Message::Wheel { dx, dy } => self.platform.wheel(dx, dy),
                Message::Key { key, down } => held.key(key, down),
                Message::Leave => held.release_all(),
                Message::Ping(sent) => outbox.send(Message::Pong(sent)),
                Message::Clip { first, last, data } => {
                    if let (Some(text), Some(clipboard)) = (clip.push(first, last, &data)?, clipboard) {
                        clipboard.apply(&*self.platform, text);
                    }
                }
                other => bail!("unexpected message {other:?}"),
            }
        }
    }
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
