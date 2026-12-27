//! What the core needs from an operating system.
use crate::clipboard::Content;
use crate::geometry::{Point, Screen};
use crate::protocol::{Button, Key};
use crate::scan::DeviceKind;
use std::net::Ipv4Addr;

#[cfg(windows)]
pub mod windows;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerCommand {
    Park { dim: bool },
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
    /// None while displays are switched off or being changed.
    fn screen(&self) -> Option<Screen>;
    fn is_full_screen_app_active(&self) -> bool;

    /// Called from inside input hooks and while locks are held, so it must
    /// only queue the command, and must keep commands in order.
    fn pointer(&self, command: PointerCommand);

    fn move_to(&self, point: Point);
    fn button(&self, button: Button, down: bool);
    fn wheel(&self, dx: i16, dy: i16);
    fn key(&self, key: Key, down: bool);

    /// Changes whenever the clipboard content does.
    fn clipboard_version(&self) -> u32;
    /// None if there is nothing to share, or its owner marked it as private.
    fn read_clipboard(&self) -> Option<Content>;
    fn write_clipboard(&self, content: &Content);

    /// What kind of computer this is.
    fn device_kind(&self) -> DeviceKind;
    /// Devices on the local network that the system knows to exist.
    fn neighbours(&self) -> Vec<Ipv4Addr>;
    /// The router that leads to the internet.
    fn gateway(&self) -> Option<Ipv4Addr>;
}
