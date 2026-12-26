//! Messages exchanged after the encrypted handshake.
use crate::geometry::{Point, Screen, Side};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

/// Bump on any change to the types below: postcard is not self-describing.
pub const VERSION: u16 = 1;
pub const MAX_CLIPBOARD_BYTES: usize = 1024 * 1024;
/// Small enough that a mouse event never waits behind much clipboard data.
const CLIP_CHUNK_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Button {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

/// A physical key: the scan code keeps working when keyboard layouts differ.
/// `vk` is only a fallback for keys that report no scan code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Key {
    pub scan: u16,
    pub extended: bool,
    pub vk: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    // Peer to host
    Hello { version: u16, name: String, side: Side, screen: Screen },
    ScreenChanged(Screen),
    Pong(u64),
    // Host to peer
    Welcome { version: u16, name: String },
    Move(Point),
    Button { button: Button, down: bool },
    Wheel { dx: i16, dy: i16 },
    Key { key: Key, down: bool },
    /// Control returned to the host: release anything still held.
    Leave,
    Ping(u64),
    // Both ways
    Clip { first: bool, last: bool, data: Vec<u8> },
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("messages always serialise")
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Ok(postcard::from_bytes(bytes)?)
    }
}

pub fn clipboard_messages(text: &str) -> Vec<Message> {
    let count = text.len().div_ceil(CLIP_CHUNK_BYTES);
    text.as_bytes()
        .chunks(CLIP_CHUNK_BYTES)
        .enumerate()
        .map(|(i, data)| Message::Clip { first: i == 0, last: i + 1 == count, data: data.to_vec() })
        .collect()
}

/// Rebuilds clipboard text from chunks, with a hard cap on memory use.
#[derive(Default)]
pub struct ClipAssembler {
    buffer: Vec<u8>,
}

impl ClipAssembler {
    pub fn push(&mut self, first: bool, last: bool, data: &[u8]) -> Result<Option<String>> {
        if first {
            self.buffer.clear();
        }
        if self.buffer.len() + data.len() > MAX_CLIPBOARD_BYTES {
            bail!("clipboard transfer is larger than {MAX_CLIPBOARD_BYTES} bytes");
        }
        self.buffer.extend_from_slice(data);
        if !last {
            return Ok(None);
        }
        Ok(Some(String::from_utf8(std::mem::take(&mut self.buffer))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_round_trips_across_chunk_boundaries() {
        // Three-byte characters guarantee that chunks split inside a character.
        let text = "পারাপার ".repeat(5000);
        let mut assembler = ClipAssembler::default();
        let mut result = None;
        for message in clipboard_messages(&text) {
            let decoded = Message::decode(&message.encode()).unwrap();
            let Message::Clip { first, last, data } = decoded else { panic!() };
            result = assembler.push(first, last, &data).unwrap();
        }
        assert_eq!(result.as_deref(), Some(text.as_str()));
    }

    #[test]
    fn clipboard_size_is_capped() {
        let mut assembler = ClipAssembler::default();
        let half = vec![b'a'; MAX_CLIPBOARD_BYTES / 2 + 1];
        assert!(assembler.push(true, false, &half).is_ok());
        assert!(assembler.push(false, false, &half).is_err());
    }
}
