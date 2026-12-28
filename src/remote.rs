//! How a teammate's computer is reached: directly, without a server.
//!
//! Teammates do not share the group key. Each pair of computers has a key of
//! its own, made after someone has passed on a six-digit code. The key only
//! proves who is asking; the person at the other computer still decides.
use crate::layout::NodeId;
use crate::net::{read_frame, secure_screen, write_frame, Handshake, Outbox, Receiver};
use crate::pairing::printable;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::net::TcpStream;
use std::time::Duration;

const VERSION: u16 = 1;
/// How long someone has to ask for the code and type it.
const CODE_TIMEOUT: Duration = Duration::from_secs(180);

pub type Key = [u8; 32];

/// The first message, in the clear like everything before the key is known.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Hello {
    version: u16,
    id: NodeId,
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Reply {
    /// Tags of the keys that the computer has for whoever asks.
    Welcome { hello: Hello, tags: Vec<[u8; 8]> },
    Refused(String),
}

/// Both computers after they have introduced themselves.
pub struct Introduced {
    stream: TcpStream,
    me: NodeId,
    pub id: NodeId,
    pub name: String,
    /// Everything that was said so far. It goes into the key, so that nobody
    /// in between can change a name.
    transcript: Vec<u8>,
}

/// The computer that asks for access, before it got an answer.
pub struct Caller {
    stream: TcpStream,
    pub is_compatible: bool,
    pub id: NodeId,
    pub name: String,
    transcript: Vec<u8>,
}

fn tag(key: &Key) -> [u8; 8] {
    let hash = Sha256::new().chain_update(b"parapar teammate tag").chain_update(key).finalize();
    hash[..8].try_into().expect("a hash is longer than eight bytes")
}

/// Asks for access. `keys` returns the keys for the computer that answers. The
/// second result is the one to use; None means that a code is needed.
pub fn call(
    mut stream: TcpStream,
    me: NodeId,
    name: &str,
    keys: impl FnOnce(NodeId) -> Vec<Key>,
) -> Result<(Introduced, Option<Key>)> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let hello = postcard::to_stdvec(&Hello { version: VERSION, id: me, name: name.into() })?;
    write_frame(&mut stream, &hello)?;
    // Older versions close the connection.
    let reply = read_frame(&mut stream).context("Parapar 0.7 or newer is needed there")?;
    let (them, tags) = match postcard::from_bytes(&reply)? {
        Reply::Welcome { hello, tags } => (hello, tags),
        Reply::Refused(reason) => bail!("{}", printable(&reason)),
    };
    ensure!(them.version == VERSION, "both computers need the same version of Parapar");
    ensure!(them.id != me, "this is the same computer");
    let key = keys(them.id).into_iter().find(|key| tags.contains(&tag(key)));
    let choice = key.as_ref().map(tag).unwrap_or_default();
    write_frame(&mut stream, &choice)?;
    let transcript = [hello, reply, choice.to_vec()].concat();
    let introduced = Introduced { stream, me, id: them.id, name: printable(&them.name), transcript };
    Ok((introduced, key))
}

impl Caller {
    pub fn read(mut stream: TcpStream) -> Result<Self> {
        let hello = read_frame(&mut stream)?;
        let Hello { version, id, name } = postcard::from_bytes(&hello)?;
        Ok(Self { stream, is_compatible: version == VERSION, id, name: printable(&name), transcript: hello })
    }

    pub fn refuse(mut self, reason: &str) -> Result<()> {
        write_frame(&mut self.stream, &postcard::to_stdvec(&Reply::Refused(reason.into()))?)
    }

    /// The other half of `call`.
    pub fn welcome(mut self, me: NodeId, name: &str, keys: &[Key]) -> Result<(Introduced, Option<Key>)> {
        let hello = Hello { version: VERSION, id: me, name: name.into() };
        let reply = postcard::to_stdvec(&Reply::Welcome { hello, tags: keys.iter().map(tag).collect() })?;
        write_frame(&mut self.stream, &reply)?;
        let choice = read_frame(&mut self.stream)?;
        let key = keys.iter().find(|key| tag(key)[..] == choice[..]).copied();
        ensure!(key.is_some() || choice == [0; 8], "unknown key");
        let transcript = [self.transcript, reply, choice].concat();
        Ok((Introduced { stream: self.stream, me, id: self.id, name: self.name, transcript }, key))
    }
}

impl Introduced {
    pub fn stream(&self) -> Result<TcpStream> {
        Ok(self.stream.try_clone()?)
    }

    pub fn connect(self, key: &Key, role: Handshake) -> Result<(Receiver, Outbox)> {
        secure_screen(self.stream, key, role)
    }

    /// For the computer that shows the code.
    pub fn connect_showing(mut self, code: &str) -> Result<(Receiver, Outbox)> {
        let (state, ours) =
            Spake2::<Ed25519Group>::start_b(&Password::new(code), &identity(self.id), &identity(self.me));
        self.stream.set_read_timeout(Some(CODE_TIMEOUT))?;
        let theirs = read_frame(&mut self.stream).context("the code was not entered")?;
        write_frame(&mut self.stream, &ours)?;
        self.finish(state, &theirs, Handshake::Responder)
    }

    /// For the computer where the code was typed.
    pub fn connect_typing(mut self, code: &str) -> Result<(Receiver, Outbox)> {
        let (state, ours) =
            Spake2::<Ed25519Group>::start_a(&Password::new(code), &identity(self.me), &identity(self.id));
        write_frame(&mut self.stream, &ours).context("the code was cancelled there")?;
        let theirs = read_frame(&mut self.stream).context("the code was cancelled there")?;
        self.finish(state, &theirs, Handshake::Initiator)
    }

    fn finish(self, state: Spake2<Ed25519Group>, theirs: &[u8], role: Handshake) -> Result<(Receiver, Outbox)> {
        let shared = state.finish(theirs).map_err(|_| anyhow::anyhow!("invalid message"))?;
        let key: Key = Sha256::new()
            .chain_update(b"parapar remote code")
            .chain_update(shared)
            .chain_update(&self.transcript)
            .finalize()
            .into();
        // With different codes the keys differ and this handshake fails.
        self.connect(&key, role).context("the code is not correct")
    }
}

fn identity(id: NodeId) -> Identity {
    Identity::new(&id.to_le_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Message;
    use std::net::TcpListener;

    /// Returns whether each side got a connection, and whether a key was used.
    fn meet(caller: Vec<Key>, host: Vec<Key>, typed: &'static str) -> (bool, bool, bool) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let asking = std::thread::spawn(move || {
            let stream = TcpStream::connect(address).unwrap();
            let (introduced, key) = call(stream, 1, "asking", |id| if id == 2 { caller } else { vec![] }).unwrap();
            assert_eq!(introduced.name, "host");
            let connection = match key {
                Some(key) => introduced.connect(&key, Handshake::Initiator),
                None => introduced.connect_typing(typed),
            };
            connection.is_ok_and(|(mut receiver, _outbox)| receiver.receive().is_ok())
        });
        let caller = Caller::read(listener.accept().unwrap().0).unwrap();
        assert_eq!((caller.id, caller.name.as_str()), (1, "asking"));
        let (introduced, key) = caller.welcome(2, "host", &host).unwrap();
        let connection = match key {
            Some(key) => introduced.connect(&key, Handshake::Responder),
            None => introduced.connect_showing("123456"),
        };
        if let Ok((_, outbox)) = &connection {
            outbox.send(Message::Ping(0));
        }
        (asking.join().unwrap(), connection.is_ok(), key.is_some())
    }

    #[test]
    fn a_common_key_needs_no_code() {
        assert_eq!(meet(vec![[7; 32]], vec![[3; 32], [7; 32]], ""), (true, true, true));
    }

    #[test]
    fn without_a_common_key_only_the_right_code_connects() {
        assert_eq!(meet(vec![], vec![[3; 32]], "123456"), (true, true, false));
        assert_eq!(meet(vec![[1; 32]], vec![[3; 32]], "123456"), (true, true, false));
        assert_eq!(meet(vec![], vec![], "654321"), (false, false, false));
    }
}
