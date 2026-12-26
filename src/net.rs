//! Encrypted transport and LAN discovery.
//!
//! Every connection uses the Noise protocol with a pre-shared key: a computer
//! without the pairing code cannot connect, read traffic or inject input, and
//! each session has fresh keys (forward secrecy).
use crate::protocol::Message;
use anyhow::{bail, ensure, Context, Result};
use snow::StatelessTransportState;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"parapar/1";
const MAX_FRAME: usize = 65535;
const TAG: usize = 16;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Silence longer than this means the other side is gone. Pings go out every
/// second, so a healthy link never gets close.
pub const LINK_TIMEOUT: Duration = Duration::from_secs(4);
/// Far more than a healthy link ever queues; reaching it means it has stalled.
const MAX_QUEUED: usize = 4096;

pub enum Handshake {
    Initiator,
    Responder,
}

pub struct Receiver {
    stream: TcpStream,
    noise: Arc<StatelessTransportState>,
    nonce: u64,
}

struct Sender {
    stream: TcpStream,
    noise: Arc<StatelessTransportState>,
    nonce: u64,
}

/// Authenticates the connection and starts its writer thread.
pub fn secure(mut stream: TcpStream, key: &[u8; 32], role: Handshake) -> Result<(Receiver, Outbox)> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    stream.set_write_timeout(Some(LINK_TIMEOUT))?;

    let builder = snow::Builder::new(NOISE.parse()?).psk(0, key)?.prologue(PROLOGUE)?;
    let mut buffer = vec![0u8; MAX_FRAME];
    let mut state = match role {
        Handshake::Initiator => {
            let mut state = builder.build_initiator()?;
            let n = state.write_message(&[], &mut buffer)?;
            write_frame(&mut stream, &buffer[..n])?;
            state
        }
        Handshake::Responder => builder.build_responder()?,
    };
    let frame = read_frame(&mut stream)?;
    state.read_message(&frame, &mut buffer).context("the pairing code does not match")?;
    if !state.is_handshake_finished() {
        let n = state.write_message(&[], &mut buffer)?;
        write_frame(&mut stream, &buffer[..n])?;
    }

    stream.set_read_timeout(Some(LINK_TIMEOUT))?;
    let noise = Arc::new(state.into_stateless_transport_mode()?);
    let sender = Sender { stream: stream.try_clone()?, noise: noise.clone(), nonce: 0 };
    let outbox = Outbox::start(sender);
    Ok((Receiver { stream, noise, nonce: 0 }, outbox))
}

impl Receiver {
    pub fn receive(&mut self) -> Result<Message> {
        let frame = read_frame(&mut self.stream)?;
        let mut plain = vec![0u8; frame.len()];
        let n = self.noise.read_message(self.nonce, &frame, &mut plain)?;
        self.nonce += 1;
        Message::decode(&plain[..n])
    }
}

impl Sender {
    fn send(&mut self, message: &Message) -> Result<()> {
        let plain = message.encode();
        ensure!(plain.len() + TAG <= MAX_FRAME, "message too large");
        let mut frame = vec![0u8; plain.len() + TAG];
        let n = self.noise.write_message(self.nonce, &plain, &mut frame)?;
        self.nonce += 1;
        write_frame(&mut self.stream, &frame[..n])
    }
}

/// One write per frame, so each input event leaves in a single packet.
fn write_frame(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
    let mut packet = Vec::with_capacity(data.len() + 2);
    packet.extend_from_slice(&u16::try_from(data.len())?.to_be_bytes());
    packet.extend_from_slice(data);
    Ok(stream.write_all(&packet)?)
}

fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let mut length = [0u8; 2];
    stream.read_exact(&mut length).map_err(describe_read_error)?;
    let mut data = vec![0u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut data).map_err(describe_read_error)?;
    Ok(data)
}

fn describe_read_error(error: std::io::Error) -> anyhow::Error {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => anyhow::anyhow!("no response from the other computer"),
        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => {
            anyhow::anyhow!("the other computer closed the connection")
        }
        _ => error.into(),
    }
}

/// Outgoing messages. Input always goes before clipboard data, and pointer
/// moves that have not been sent yet collapse into the newest one, so a slow
/// link never builds up lag.
#[derive(Clone)]
pub struct Outbox {
    shared: Arc<(Mutex<Queue>, Condvar)>,
}

#[derive(Default)]
struct Queue {
    input: VecDeque<Message>,
    bulk: VecDeque<Message>,
    closed: bool,
}

impl Outbox {
    fn start(mut sender: Sender) -> Self {
        let outbox = Self { shared: Arc::default() };
        let queue = outbox.clone();
        std::thread::spawn(move || {
            while let Some(message) = queue.next() {
                if sender.send(&message).is_err() {
                    break;
                }
            }
            queue.close();
            // Wakes the reader, which owns the clean-up.
            let _ = sender.stream.shutdown(std::net::Shutdown::Both);
        });
        outbox
    }

    pub fn send(&self, message: Message) {
        let (queue, ready) = &*self.shared;
        let mut queue = queue.lock().unwrap();
        queue.push(message);
        ready.notify_one();
    }

    /// Replaces any clipboard transfer that is still waiting.
    pub fn send_clipboard(&self, messages: Vec<Message>) {
        let (queue, ready) = &*self.shared;
        let mut queue = queue.lock().unwrap();
        queue.bulk = messages.into();
        ready.notify_one();
    }

    pub fn close(&self) {
        let (queue, ready) = &*self.shared;
        queue.lock().unwrap().closed = true;
        ready.notify_all();
    }

    fn next(&self) -> Option<Message> {
        let (queue, ready) = &*self.shared;
        let mut queue = queue.lock().unwrap();
        loop {
            // What is already queued still goes out after a close.
            if let Some(message) = queue.input.pop_front() {
                return Some(message);
            }
            if queue.closed {
                return None;
            }
            if let Some(message) = queue.bulk.pop_front() {
                return Some(message);
            }
            queue = ready.wait(queue).unwrap();
        }
    }
}

impl Queue {
    fn push(&mut self, message: Message) {
        if let (Message::Move(_), Some(last @ Message::Move(_))) = (&message, self.input.back_mut()) {
            *last = message;
            return;
        }
        if self.input.len() >= MAX_QUEUED {
            self.input.clear();
            self.closed = true;
            return;
        }
        self.input.push_back(message);
    }
}

const DISCOVER: &[u8] = b"PARAPAR-DISCOVER-1";
const ANNOUNCE: &[u8] = b"PARAPAR-HOST-1";

/// Answers discovery broadcasts. It reveals only that a host exists; proving
/// identity is left to the handshake.
pub fn answer_discovery(port: u16) -> Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
    let mut buffer = [0u8; 64];
    loop {
        // Windows reports errors here for earlier replies nobody received.
        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if &buffer[..n] == DISCOVER {
            let _ = socket.send_to(ANNOUNCE, from);
        }
    }
}

/// Addresses of all hosts that answer within one second.
pub fn discover(port: u16) -> Result<Vec<SocketAddr>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    socket.send_to(DISCOVER, (Ipv4Addr::BROADCAST, port))?;
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut hosts = Vec::new();
    let mut buffer = [0u8; 64];
    while Instant::now() < deadline {
        if let Ok((n, from)) = socket.recv_from(&mut buffer) {
            if &buffer[..n] == ANNOUNCE && !hosts.contains(&from) {
                hosts.push(from);
            }
        }
    }
    if hosts.is_empty() {
        bail!("no host found on this network; set `host_address` if it is on another subnet");
    }
    Ok(hosts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;
    use std::net::TcpListener;

    fn connect(client_key: [u8; 32], server_key: [u8; 32]) -> (Result<(Receiver, Outbox)>, Result<(Receiver, Outbox)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            secure(TcpStream::connect(address).unwrap(), &client_key, Handshake::Initiator)
        });
        let server = secure(listener.accept().unwrap().0, &server_key, Handshake::Responder);
        (client.join().unwrap(), server)
    }

    #[test]
    fn matching_codes_connect_and_exchange_messages() {
        let (client, server) = connect([7; 32], [7; 32]);
        client.unwrap().1.send(Message::Ping(42));
        assert_eq!(server.unwrap().0.receive().unwrap(), Message::Ping(42));
    }

    #[test]
    fn wrong_code_is_rejected() {
        let (client, server) = connect([7; 32], [8; 32]);
        assert!(client.is_err());
        assert!(server.is_err());
    }

    #[test]
    fn only_adjacent_moves_collapse() {
        let mut queue = Queue::default();
        let click = Message::Button { button: crate::protocol::Button::Left, down: true };
        let at = |x| Message::Move(Point { x, y: 0 });
        for message in [at(1), at(2), click.clone(), at(3), at(4)] {
            queue.push(message);
        }
        assert_eq!(Vec::from(queue.input), vec![at(2), click, at(4)]);
    }
}
