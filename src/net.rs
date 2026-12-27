//! Encrypted transport and LAN discovery.
//!
//! Every connection uses the Noise protocol with the group key as pre-shared
//! key: a computer that was never paired cannot connect, read traffic or inject
//! input, and each session has fresh keys (forward secrecy).
use crate::layout::NodeId;
use crate::platform::prioritise_thread;
use crate::protocol::Message;
use crate::scan::DeviceKind;
use crate::settings::GroupKey;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snow::StatelessTransportState;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"parapar/2";
const MAX_FRAME: usize = 65535;
const TAG: usize = 16;
/// Old phones need a few seconds for the calculations.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(12);
/// Silence longer than this means the other side is gone. Pings go out every
/// second, so a healthy link never gets close.
pub const LINK_TIMEOUT: Duration = Duration::from_secs(4);
/// Far more than a healthy link ever queues; reaching it means it has stalled.
const MAX_QUEUED: usize = 4096;
/// Clipboard chunks waiting per connection; senders block beyond this.
const MAX_BULK: usize = 4;
/// Clipboard data shares the connection with input. A small socket buffer keeps
/// it from piling up in front of the next mouse movement.
const SEND_BUFFER: usize = 64 * 1024;
/// Pictures need more to keep a fast network busy.
const SCREEN_SEND_BUFFER: usize = 512 * 1024;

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
pub fn secure(stream: TcpStream, key: &[u8; 32], role: Handshake) -> Result<(Receiver, Outbox)> {
    secure_with(stream, key, role, SEND_BUFFER, true)
}

/// The same for a connection that carries pictures.
pub fn secure_screen(stream: TcpStream, key: &[u8; 32], role: Handshake) -> Result<(Receiver, Outbox)> {
    secure_with(stream, key, role, SCREEN_SEND_BUFFER, false)
}

fn secure_with(
    mut stream: TcpStream,
    key: &[u8; 32],
    role: Handshake,
    send_buffer: usize,
    is_urgent: bool,
) -> Result<(Receiver, Outbox)> {
    stream.set_nodelay(true)?;
    socket2::SockRef::from(&stream).set_send_buffer_size(send_buffer)?;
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
    state.read_message(&frame, &mut buffer).context("the other computer has a different key")?;
    if !state.is_handshake_finished() {
        let n = state.write_message(&[], &mut buffer)?;
        write_frame(&mut stream, &buffer[..n])?;
    }

    stream.set_read_timeout(Some(LINK_TIMEOUT))?;
    let noise = Arc::new(state.into_stateless_transport_mode()?);
    let sender = Sender { stream: stream.try_clone()?, noise: noise.clone(), nonce: 0 };
    let outbox = Outbox::start(sender, is_urgent);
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
pub fn write_frame(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
    let mut packet = Vec::with_capacity(data.len() + 2);
    packet.extend_from_slice(&u16::try_from(data.len())?.to_be_bytes());
    packet.extend_from_slice(data);
    Ok(stream.write_all(&packet)?)
}

pub fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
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
    transfer: u64,
    closed: bool,
}

impl Outbox {
    fn start(mut sender: Sender, is_urgent: bool) -> Self {
        let outbox = Self { shared: Arc::default() };
        let queue = outbox.clone();
        std::thread::spawn(move || {
            if is_urgent {
                prioritise_thread();
            }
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
        ready.notify_all();
    }

    /// Starts a clipboard transfer and cancels the one in progress, if any.
    pub fn start_bulk(&self) -> u64 {
        let (queue, room) = &*self.shared;
        let mut queue = queue.lock().unwrap();
        queue.bulk.clear();
        queue.transfer += 1;
        room.notify_all();
        queue.transfer
    }

    /// Waits for room, then queues one message of a transfer. Returns false if
    /// the transfer was cancelled or the connection closed.
    pub fn send_bulk(&self, transfer: u64, message: Message) -> bool {
        let (queue, ready) = &*self.shared;
        let mut queue = queue.lock().unwrap();
        while queue.transfer == transfer && !queue.closed && queue.bulk.len() >= MAX_BULK {
            queue = ready.wait(queue).unwrap();
        }
        if queue.transfer != transfer || queue.closed {
            return false;
        }
        queue.bulk.push_back(message);
        ready.notify_all();
        true
    }

    /// Pings from now on until the connection closes, for connections on which
    /// nothing else may happen for a while.
    pub fn keep_alive(&self) {
        let outbox = self.clone();
        std::thread::spawn(move || {
            while !outbox.is_closed() {
                outbox.send(Message::Ping(0));
                std::thread::sleep(LINK_TIMEOUT / 4);
            }
        });
    }

    pub fn is_closed(&self) -> bool {
        self.shared.0.lock().unwrap().closed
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
                ready.notify_all();
                return Some(message);
            }
            queue = ready.wait(queue).unwrap();
        }
    }
}

impl Queue {
    fn push(&mut self, message: Message) {
        if let (Message::Move(_), Some(last @ Message::Move(_)))
        | (Message::ScreenPointer(_), Some(last @ Message::ScreenPointer(_))) = (&message, self.input.back_mut())
        {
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

const ANNOUNCE_PREFIX: &[u8] = b"PARAPAR2";

/// Broadcast every few seconds so computers on the same network find each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    pub id: NodeId,
    pub name: String,
    pub port: u16,
    group: [u8; 8],
    /// Follows the other fields, because 0.2 does not send it.
    #[serde(skip)]
    pub kind: DeviceKind,
}

impl Announcement {
    pub fn new(id: NodeId, name: &str, kind: DeviceKind, port: u16, key: &GroupKey) -> Self {
        Self { id, name: name.chars().take(60).collect(), port, group: group_tag(key, id), kind }
    }

    /// Only a hint for the user interface; the handshake is what proves it.
    pub fn is_in_group(&self, key: &GroupKey) -> bool {
        self.group == group_tag(key, self.id)
    }

    fn encode(&self) -> Vec<u8> {
        let mut packet = ANNOUNCE_PREFIX.to_vec();
        packet.extend(postcard::to_stdvec(&(self, self.kind)).expect("announcements always serialise"));
        packet
    }

    fn decode(packet: &[u8]) -> Option<Self> {
        let (mut announcement, rest) = postcard::take_from_bytes::<Self>(packet.strip_prefix(ANNOUNCE_PREFIX)?).ok()?;
        announcement.kind = postcard::from_bytes(rest).unwrap_or(DeviceKind::WindowsPc);
        Some(announcement)
    }
}

fn group_tag(key: &GroupKey, id: NodeId) -> [u8; 8] {
    let hash = Sha256::new()
        .chain_update(b"parapar group tag")
        .chain_update(key.0)
        .chain_update(id.to_le_bytes())
        .finalize();
    hash[..8].try_into().expect("a hash is longer than eight bytes")
}

pub struct Discovery {
    socket: UdpSocket,
    port: u16,
}

impl Discovery {
    pub fn new(port: u16) -> Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        socket.set_broadcast(true)?;
        Ok(Self { socket, port })
    }

    /// Sends to every network this computer is on. The general broadcast
    /// address alone would reach only one of them.
    pub fn announce(&self, announcement: &Announcement) {
        let packet = announcement.encode();
        let mut targets = vec![Ipv4Addr::BROADCAST];
        for interface in if_addrs::get_if_addrs().unwrap_or_default() {
            if let if_addrs::IfAddr::V4(address) = interface.addr {
                if !address.ip.is_loopback() {
                    let broadcast = u32::from(address.ip) | !u32::from(address.netmask);
                    targets.push(Ipv4Addr::from(broadcast));
                }
            }
        }
        for target in targets {
            let _ = self.socket.send_to(&packet, (target, self.port));
        }
    }

    /// Waits for the next announcement.
    pub fn receive(&self) -> (Announcement, IpAddr) {
        let mut buffer = [0u8; 512];
        loop {
            match self.socket.recv_from(&mut buffer) {
                Ok((n, from)) => {
                    if let Some(announcement) = Announcement::decode(&buffer[..n]) {
                        return (announcement, from.ip());
                    }
                }
                // Windows reports errors here for earlier packets nobody received.
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

/// A network that this computer is directly connected to.
pub struct Network {
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
}

impl Network {
    pub fn contains(&self, address: Ipv4Addr) -> bool {
        let part = |ip: Ipv4Addr| u32::from(ip) & u32::from(self.mask);
        part(address) == part(self.address)
    }
}

pub fn local_networks() -> Vec<Network> {
    let networks: Vec<Network> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(v4) if !v4.ip.is_loopback() => Some(Network { address: v4.ip, mask: v4.netmask }),
            _ => None,
        })
        .collect();
    if networks.is_empty() {
        // Nearly every home and office network has this size.
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        return outgoing_address().map(|address| Network { address, mask }).into_iter().collect();
    }
    networks
}

pub fn local_addresses() -> Vec<Ipv4Addr> {
    let mut addresses: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => Some(ip),
            _ => None,
        })
        .collect();
    if addresses.is_empty() {
        addresses.extend(outgoing_address());
    }
    addresses
}

/// The address used to reach other networks. Choosing a target for a UDP
/// socket sends nothing.
fn outgoing_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

pub fn connect(address: SocketAddr) -> Result<TcpStream> {
    TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .with_context(|| format!("cannot reach {address}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;
    use std::net::TcpListener;

    type Secured = Result<(Receiver, Outbox)>;

    fn connect(client_key: [u8; 32], server_key: [u8; 32]) -> (Secured, Secured) {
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
    fn a_new_transfer_cancels_the_old_one() {
        let (client, server) = connect([7; 32], [7; 32]);
        let (_receiver, outbox) = client.unwrap();
        let old = outbox.start_bulk();
        assert!(outbox.send_bulk(old, Message::ClipEnd));
        let new = outbox.start_bulk();
        assert!(!outbox.send_bulk(old, Message::ClipEnd));
        assert!(outbox.send_bulk(new, Message::ClipEnd));
        drop(server);
    }

    #[test]
    fn announcements_show_the_group_only_to_members() {
        let (ours, theirs) = (GroupKey([1; 32]), GroupKey([2; 32]));
        let sent = Announcement::new(5, "desk", DeviceKind::WindowsLaptop, 47810, &ours);
        let received = Announcement::decode(&sent.encode()).unwrap();
        assert_eq!(received, sent);
        assert!(received.is_in_group(&ours) && !received.is_in_group(&theirs));
        assert_eq!(Announcement::decode(b"something else"), None);
    }

    #[test]
    fn announcements_of_version_0_2_are_understood() {
        let sent = Announcement::new(5, "desk", DeviceKind::WindowsLaptop, 47810, &GroupKey([1; 32]));
        let packet = sent.encode();
        let old = Announcement::decode(&packet[..packet.len() - 1]).unwrap();
        assert_eq!((old.name.as_str(), old.kind), ("desk", DeviceKind::WindowsPc));
        // 0.2 reads only the fields it knows.
        let known: Announcement = postcard::from_bytes(&packet[ANNOUNCE_PREFIX.len()..]).unwrap();
        assert_eq!((known.id, known.port), (5, 47810));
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
