//! Messages exchanged after the encrypted handshake.
use crate::geometry::{Point, Screen};
use crate::layout::{Layout, NodeId};
use serde::{Deserialize, Serialize};

/// Bump on any change to the types below: postcard is not self-describing.
pub const VERSION: u16 = 2;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipKind {
    /// Text, rich text, HTML and images, compressed together.
    Formats,
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    Hello { version: u16, id: NodeId, name: String, port: u16, screen: Screen, layout: Layout },
    Layout(Layout),
    Ping(u64),
    Pong(u64),

    /// The sender takes control, with the pointer at this position.
    Enter(Point),
    Move(Point),
    Button { button: Button, down: bool },
    Wheel { dx: i16, dy: i16 },
    Key { key: Key, down: bool },
    /// The sender gives up control: release anything still held.
    Leave,

    ClipStart { kind: ClipKind, total: u64 },
    /// Starts a file or folder; `ClipData` that follows belongs to it.
    ClipFile { path: String, folder: bool },
    ClipData(Vec<u8>),
    ClipEnd,

    /// Pairing only: membership in the sender's group.
    Grant { key: [u8; 32], layout: Layout },
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("messages always serialise")
    }
    pub fn decode(bytes: &[u8]) -> anyhow::Result<Self> {
        Ok(postcard::from_bytes(bytes)?)
    }
}
