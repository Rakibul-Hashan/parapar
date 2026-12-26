//! Joins two computers with a six-digit PIN.
//!
//! SPAKE2 turns the PIN into a strong key without revealing anything that could
//! be used to guess it offline, so a listener learns nothing and an attacker
//! gets exactly one guess per PIN. That key then protects the group key.
use crate::layout::{Layout, NodeId};
use crate::net::{read_frame, secure, write_frame, Handshake};
use crate::protocol::{Message, VERSION};
use crate::settings::{random, GroupKey};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::net::TcpStream;
use std::time::Duration;

/// How long someone has to walk over and type the PIN.
const PIN_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Introduction {
    version: u16,
    pub id: NodeId,
    pub name: String,
    /// Computers already in this one's group, besides itself.
    pub companions: u16,
}

impl Introduction {
    pub fn new(id: NodeId, name: &str, companions: usize) -> Self {
        Self { version: VERSION, id, name: name.chars().take(60).collect(), companions: companions as u16 }
    }
}

/// What this computer offers: its own group.
pub struct Offer {
    pub me: Introduction,
    pub key: GroupKey,
    pub layout: Layout,
}

#[derive(Debug)]
pub enum Joined {
    /// The other computer joined our group.
    TheyJoined,
    /// We must switch to this group.
    WeJoin { key: GroupKey, layout: Layout },
}

pub fn new_pin() -> String {
    format!("{:06}", u64::from_le_bytes(random()) % 1_000_000)
}

/// Shows a PIN on this computer. `show` receives the other computer's name.
pub fn respond(mut stream: TcpStream, offer: Offer, pin: &str, show: impl FnOnce(&str)) -> Result<Joined> {
    let them = exchange_introductions(&mut stream, &offer.me)?;
    show(&them.name);
    let (state, ours) =
        Spake2::<Ed25519Group>::start_b(&Password::new(pin), &identity(them.id), &identity(offer.me.id));
    stream.set_read_timeout(Some(PIN_TIMEOUT))?;
    let theirs = read_frame(&mut stream).context("the PIN was not entered")?;
    write_frame(&mut stream, &ours)?;
    finish(stream, state, &theirs, Handshake::Responder, offer, &them, false)
}

/// Asks for the PIN shown on the other computer.
pub fn request(mut stream: TcpStream, offer: Offer, ask: impl FnOnce(&str) -> Option<String>) -> Result<Joined> {
    let them = exchange_introductions(&mut stream, &offer.me)?;
    let Some(pin) = ask(&them.name) else { bail!("cancelled") };
    let (state, ours) =
        Spake2::<Ed25519Group>::start_a(&Password::new(pin), &identity(offer.me.id), &identity(them.id));
    write_frame(&mut stream, &ours)?;
    let theirs = read_frame(&mut stream)?;
    finish(stream, state, &theirs, Handshake::Initiator, offer, &them, true)
}

fn identity(id: NodeId) -> Identity {
    Identity::new(&id.to_le_bytes())
}

fn exchange_introductions(stream: &mut TcpStream, me: &Introduction) -> Result<Introduction> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    write_frame(stream, &postcard::to_stdvec(me)?)?;
    let them: Introduction = postcard::from_bytes(&read_frame(stream)?)?;
    ensure!(them.version == VERSION, "the other computer has a different version of Parapar");
    ensure!(them.id != me.id, "this is the same computer");
    Ok(Introduction { name: printable(&them.name), ..them })
}

fn finish(
    stream: TcpStream,
    state: Spake2<Ed25519Group>,
    theirs: &[u8],
    role: Handshake,
    offer: Offer,
    them: &Introduction,
    initiator: bool,
) -> Result<Joined> {
    let shared = state.finish(theirs).map_err(|_| anyhow::anyhow!("invalid pairing message"))?;
    let key: [u8; 32] = Sha256::new().chain_update(b"parapar pin").chain_update(shared).finalize().into();
    // With different PINs the keys differ and this handshake fails.
    let (mut receiver, outbox) = secure(stream, &key, role).context("the PIN is not correct")?;

    // The larger group stays; the computer that showed the PIN wins a tie.
    let we_grant = if initiator {
        offer.me.companions > them.companions
    } else {
        offer.me.companions >= them.companions
    };
    if we_grant {
        outbox.send(Message::Grant { key: offer.key.0, layout: offer.layout });
        ensure!(receiver.receive()? == Message::Pong(0), "unexpected answer");
        outbox.close();
        return Ok(Joined::TheyJoined);
    }
    let Message::Grant { key, layout } = receiver.receive()? else { bail!("unexpected answer") };
    ensure!(layout.is_valid(), "invalid layout");
    outbox.send(Message::Pong(0));
    outbox.close();
    Ok(Joined::WeJoin { key: GroupKey(key), layout })
}

/// Names from the network appear on screen; keep control characters out.
pub fn printable(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn pair(typed: impl FnOnce(&str) -> String + Send + 'static, companions: (usize, usize)) -> (Result<Joined>, Result<Joined>) {
        let offer = |id, companions| Offer {
            me: Introduction::new(id, "pc", companions),
            key: GroupKey([id as u8; 32]),
            layout: Layout::default(),
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let pin = new_pin();
        let typed = typed(&pin);
        let asking = std::thread::spawn(move || {
            request(TcpStream::connect(address).unwrap(), offer(1, companions.0), |_| Some(typed))
        });
        let showing = respond(listener.accept().unwrap().0, offer(2, companions.1), &pin, |_| ());
        (asking.join().unwrap(), showing)
    }

    #[test]
    fn right_pin_shares_the_group() {
        let (asking, showing) = pair(|pin| pin.to_owned(), (0, 0));
        assert!(matches!(asking.unwrap(), Joined::WeJoin { key, .. } if key.0 == [2; 32]));
        assert!(matches!(showing.unwrap(), Joined::TheyJoined));
    }

    #[test]
    fn the_larger_group_is_kept() {
        let (asking, showing) = pair(|pin| pin.to_owned(), (2, 0));
        assert!(matches!(asking.unwrap(), Joined::TheyJoined));
        assert!(matches!(showing.unwrap(), Joined::WeJoin { key, .. } if key.0 == [1; 32]));
    }

    #[test]
    fn wrong_pin_reveals_nothing() {
        let wrong = |pin: &str| if pin == "000000" { "000001".into() } else { "000000".to_string() };
        let (asking, showing) = pair(wrong, (0, 0));
        assert!(asking.is_err() && showing.is_err());
    }
}
