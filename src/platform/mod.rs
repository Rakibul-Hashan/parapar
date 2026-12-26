//! What the core needs from an operating system.
use crate::geometry::{Point, Screen};
use crate::protocol::{Button, Key};
use std::sync::Mutex;

#[cfg(windows)]
pub mod windows;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerCommand {
    Park,
    Unpark(Point),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// The pointer wants to go to `to`; `current` is where it is now.
    Move { current: Point, to: Point },
    Button { button: Button, down: bool },
    Wheel { dx: i16, dy: i16 },
    Key { key: Key, down: bool },
}

pub trait Platform: Send + Sync {
    fn screen(&self) -> Screen;

    /// Called from inside input hooks and while locks are held, so it must
    /// only queue the command, and must keep commands in order.
    fn pointer(&self, command: PointerCommand);

    fn move_to(&self, point: Point);
    fn button(&self, button: Button, down: bool);
    fn wheel(&self, dx: i16, dy: i16);
    fn key(&self, key: Key, down: bool);

    /// Changes whenever the clipboard content does.
    fn clipboard_version(&self) -> u32;
    /// None if there is no text, or its owner marked it as private.
    fn clipboard_text(&self) -> Option<String>;
    fn set_clipboard_text(&self, text: &str);
}

/// Detects local clipboard changes, ignoring text that came from the network.
pub struct ClipboardWatcher {
    state: Mutex<WatcherState>,
}

struct WatcherState {
    version: u32,
    received: Option<String>,
}

impl ClipboardWatcher {
    /// Content already on the clipboard is not shared until it changes.
    pub fn new(platform: &dyn Platform) -> Self {
        let version = platform.clipboard_version();
        Self { state: Mutex::new(WatcherState { version, received: None }) }
    }

    pub fn poll(&self, platform: &dyn Platform) -> Option<String> {
        let mut state = self.state.lock().unwrap();
        let version = platform.clipboard_version();
        if version == state.version {
            return None;
        }
        state.version = version;
        let text = platform.clipboard_text()?;
        if state.received.as_ref() == Some(&text) {
            return None;
        }
        state.received = None;
        (!text.is_empty() && text.len() <= crate::protocol::MAX_CLIPBOARD_BYTES).then_some(text)
    }

    pub fn apply(&self, platform: &dyn Platform, text: String) {
        let mut state = self.state.lock().unwrap();
        platform.set_clipboard_text(&text);
        state.received = Some(text);
    }
}
