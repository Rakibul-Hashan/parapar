//! Asks a phone to open its usual connection, so that nobody has to pick it up.
//!
//! The phone sends random bytes, and this computer proves with them that it
//! knows the group key. The phone proves the same in its answer. Nothing else
//! travels here: the picture and the input use the encrypted connection that
//! the phone opens afterwards.
use crate::layout::NodeId;
use crate::net::{self, read_frame, write_frame};
use crate::settings::{random, GroupKey};
use anyhow::{bail, ensure, Context, Result};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// A phone that sleeps can need a few seconds to notice a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(8);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(3);
const SEARCHERS: usize = 64;
/// Larger networks would take too long to search.
const MAX_ADDRESSES: usize = 1024;
const MAX_NAME: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Opening,
    /// Another phone has this address now.
    OtherPhone,
    /// It is in use already.
    Busy,
}

/// What a computer says about itself.
pub struct Caller<'a> {
    pub key: &'a GroupKey,
    pub name: &'a str,
    /// Where the phone shall connect to.
    pub port: u16,
}

/// Asks the phone `id` at an address.
pub fn knock(address: SocketAddr, id: NodeId, caller: &Caller) -> Result<Answer> {
    knock_within(address, id, caller, CONNECT_TIMEOUT)
}

fn knock_within(address: SocketAddr, id: NodeId, caller: &Caller, wait: Duration) -> Result<Answer> {
    let mut stream = TcpStream::connect_timeout(&address, wait).context("the phone does not answer")?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(ANSWER_TIMEOUT))?;
    stream.set_write_timeout(Some(ANSWER_TIMEOUT))?;
    let challenge = read_frame(&mut stream)?;
    ensure!(challenge.len() == 32, "unexpected answer");

    let own: [u8; 32] = random();
    let mut body = own.to_vec();
    body.extend(id.to_le_bytes());
    body.extend(caller.port.to_le_bytes());
    let mut end = caller.name.len().min(MAX_NAME);
    while !caller.name.is_char_boundary(end) {
        end -= 1;
    }
    body.extend(&caller.name.as_bytes()[..end]);
    let mut request = prove(caller.key, "parapar knock", &challenge, &body).finalize().into_bytes().to_vec();
    request.extend(&body);
    write_frame(&mut stream, &request)?;

    let answer = read_frame(&mut stream)?;
    let (status, proof) = answer.split_at_checked(1).context("unexpected answer")?;
    prove(caller.key, "parapar knock answer", &own, status)
        .verify_slice(proof)
        .ok()
        .context("the phone has a different key")?;
    match status[0] {
        0 => Ok(Answer::Opening),
        1 => Ok(Answer::OtherPhone),
        2 => Ok(Answer::Busy),
        _ => bail!("the phone has a newer version of Parapar"),
    }
}

fn prove(key: &GroupKey, purpose: &str, random: &[u8], content: &[u8]) -> Hmac<Sha256> {
    let mac = Hmac::<Sha256>::new_from_slice(&key.0).expect("every length is allowed");
    mac.chain_update(purpose).chain_update(random).chain_update(content)
}

/// Asks at every address of the local networks, for a phone that got another one.
pub fn search(port: u16, id: NodeId, caller: &Caller) -> Option<(IpAddr, Answer)> {
    let addresses = local_addresses();
    let next = AtomicUsize::new(0);
    let found = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..SEARCHERS.min(addresses.len()) {
            scope.spawn(|| {
                while let Some(&address) = addresses.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if found.lock().unwrap().is_some() {
                        break;
                    }
                    let target = SocketAddr::from((address, port));
                    if let Ok(answer @ (Answer::Opening | Answer::Busy)) =
                        knock_within(target, id, caller, SEARCH_TIMEOUT)
                    {
                        *found.lock().unwrap() = Some((IpAddr::V4(address), answer));
                    }
                }
            });
        }
    });
    found.into_inner().unwrap()
}

fn local_addresses() -> Vec<Ipv4Addr> {
    let own = net::local_addresses();
    let mut addresses = Vec::new();
    for network in net::local_networks() {
        let mask = u32::from(network.mask);
        let count = !mask as usize;
        if count > MAX_ADDRESSES {
            continue;
        }
        let first = u32::from(network.address) & mask;
        addresses.extend((1..count as u32).map(|number| Ipv4Addr::from(first + number)));
    }
    addresses.sort_unstable();
    addresses.dedup();
    addresses.retain(|address| !own.contains(address));
    addresses
}
