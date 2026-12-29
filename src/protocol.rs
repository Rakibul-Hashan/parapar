//! Messages exchanged after the encrypted handshake.
use crate::geometry::{Point, Screen};
use crate::layout::{Layout, NodeId};
use crate::platform::Blocked;
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};

/// Bump on any change to the types below: postcard is not self-describing.
pub const VERSION: u16 = 2;
/// The same for the messages of screen connections.
pub const SCREEN_VERSION: u16 = 1;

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

/// Buttons at the edge of an Android screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhoneButton {
    Back,
    Home,
    Recents,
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

    // Added in 0.4.0. These only travel on connections of their own, which
    // older versions refuse, so `VERSION` did not have to change.
    /// First message of a screen connection: the sender wants to use the
    /// other computer as a monitor.
    ScreenStart { version: u16, id: NodeId },
    ScreenAccept,
    ScreenRefuse(String),
    /// A picture of this size follows, starting from black.
    ScreenSize { width: u32, height: u32 },
    /// Updates are larger than one message; the last part ends one.
    ScreenPart { data: Vec<u8>, last: bool },
    /// The update with this number is on the screen.
    ScreenShown(u64),
    /// Top left corner of the pointer's picture, or None while it is elsewhere.
    ScreenPointer(Option<Point>),
    /// `data` is a `PointerShape`, compressed.
    ScreenPointerShape { width: u16, height: u16, data: Vec<u8> },

    // Added in 0.5.0, for the Android app. A phone always opens the connection.
    // Pictures use the messages above, in either direction.
    /// First message: the phone sends its screen and wants to be controlled.
    PhoneShows { version: u16, id: NodeId, name: String },
    /// First message: the phone wants to see and control this computer.
    PhoneControls { version: u16, id: NodeId, name: String },
    /// Text as it was typed, whatever keyboard it came from.
    Text(String),
    PhoneButton(PhoneButton),

    // Added in 0.7.0.
    /// First message: this computer may ask the phone to show its screen, on
    /// this port. Zero takes that back. Nothing follows but the answer.
    PhoneWaits { version: u16, id: NodeId, name: String, port: u16 },

    // Added in 0.7.0. Like the others, on connections of their own.
    /// Seeing and controlling the computer of a teammate. The pictures and the
    /// input use the messages above.
    Remote(RemoteMessage),

    /// A `Pong` from a computer that is being controlled but ignores the input.
    /// It travels as a `Pong` with one more byte, which older versions skip.
    #[serde(skip)]
    PongBlocked(u64, Blocked),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteMessage {
    /// Proves from now on who the other computer is.
    Key([u8; 32]),
    /// The person there agreed. `control` is false if they only show it.
    Accept { control: bool, monitors: u8 },
    /// Show this monitor from now on.
    Monitor(u8),
    /// Where the sender can be reached from other networks.
    Internet(String),
    /// Text for the clipboard; long text takes several messages.
    Clip { text: String, last: bool },
}

/// The picture of the pointer, as rows of blue, green, red, opacity. Colours
/// are already multiplied by the opacity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PointerShape {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
}

impl PointerShape {
    /// Pointers can be enlarged in the system settings, but not beyond this.
    pub const MAX_SIDE: u16 = 256;

    fn size(width: u16, height: u16) -> Option<usize> {
        let is_valid = width <= Self::MAX_SIDE && height <= Self::MAX_SIDE;
        is_valid.then(|| usize::from(width) * usize::from(height) * 4)
    }

    /// None if the pointer is too large to be sent.
    pub fn to_message(&self) -> Option<Message> {
        let (width, height) = (self.width, self.height);
        if Self::size(width, height) != Some(self.pixels.len()) {
            return None;
        }
        let data = lz4_flex::block::compress(&self.pixels);
        (data.len() <= 60_000).then_some(Message::ScreenPointerShape { width, height, data })
    }

    pub fn from_message(width: u16, height: u16, data: &[u8]) -> anyhow::Result<Self> {
        let size = Self::size(width, height).context("invalid pointer")?;
        let pixels = lz4_flex::block::decompress(data, size)?;
        ensure!(pixels.len() == size, "invalid pointer");
        Ok(Self { width, height, pixels })
    }
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        if let Message::PongBlocked(sent, blocked) = self {
            let mut bytes = Message::Pong(*sent).encode();
            bytes.push(match blocked {
                Blocked::ByProgram => 1,
                Blocked::ByWindows => 2,
            });
            return bytes;
        }
        postcard::to_stdvec(self).expect("messages always serialise")
    }
    pub fn decode(bytes: &[u8]) -> anyhow::Result<Self> {
        Ok(match postcard::take_from_bytes(bytes)? {
            (Message::Pong(sent), [1]) => Message::PongBlocked(sent, Blocked::ByProgram),
            (Message::Pong(sent), [2]) => Message::PongBlocked(sent, Blocked::ByWindows),
            (message, _) => message,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_versions_take_a_blocked_pong_for_a_normal_one() {
        for blocked in [Blocked::ByProgram, Blocked::ByWindows] {
            let message = Message::PongBlocked(300, blocked);
            let bytes = message.encode();
            assert_eq!(Message::decode(&bytes).unwrap(), message);
            // This is all that versions up to 0.9.1 do.
            assert_eq!(postcard::from_bytes::<Message>(&bytes).unwrap(), Message::Pong(300));
        }
        assert_eq!(Message::decode(&Message::Pong(300).encode()).unwrap(), Message::Pong(300));
    }
}
