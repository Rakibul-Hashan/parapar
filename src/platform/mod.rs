//! What the core needs from an operating system.
use crate::clipboard::Content;
use crate::geometry::{Point, Rect, Screen};
use crate::protocol::{Button, Key, Message, PointerShape};
use crate::scan::DeviceKind;
use crate::stage::Stage;
use anyhow::Result;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

/// What another computer shows when it is used as a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    /// An additional monitor for this computer.
    Extend,
    /// The same picture as this computer's main monitor.
    Duplicate,
}

/// Whether this computer can have additional monitors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraMonitors {
    /// The driver has to be installed first.
    NotInstalled,
    /// This many can be in use at the same time.
    Available(usize),
    /// There is no driver for this kind of computer.
    Unsupported,
}

/// The picture of one monitor. An additional monitor disappears on drop.
pub trait Capture {
    fn size(&self) -> (u32, u32);

    /// Waits up to `wait` for a change. Returns true if `image` was updated;
    /// it is resized to fit `size`, which may have changed as well.
    fn next(&mut self, wait: Duration, image: &mut Vec<u8>) -> Result<bool>;

    /// Where to draw the pointer: the top left corner of its shape.
    /// None if it is on another monitor, hidden, or part of the image.
    fn pointer(&mut self) -> Option<Point>;

    /// The shape of the pointer, if it changed since the last call.
    fn pointer_shape(&mut self) -> Option<PointerShape>;
}

/// What happens in the window that shows a phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowEvent {
    Closed,
    /// Input for the phone, in the pixels of its picture.
    Input(Message),
}

/// What happens in the window that shows the computer of a teammate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteEvent {
    Closed,
    /// Whether the keyboard belongs to the window.
    Focus(bool),
    Key { key: Key, down: bool },
    /// Pointer input or text, in the pixels of the picture.
    Input(Message),
    /// The user wants to see this monitor.
    Monitor(u8),
}

/// Why Windows does not let other computers control this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// The program in front has more rights than Parapar.
    ByProgram,
    /// A question for administrator rights, or the lock screen.
    ByWindows,
}

/// What the window for a teammate's computer needs to know.
#[derive(Debug, Clone)]
pub struct RemoteView {
    pub title: String,
    /// False if input is not allowed.
    pub control: bool,
    pub monitors: u8,
}

/// A sign on the screen while someone else sees it. It disappears on drop.
pub trait Notice {}

/// A window with a picture. It closes on drop.
pub trait Viewer {
    /// Draws these parts of the picture again, or all of it if empty.
    fn refresh(&self, areas: &[Rect]);
}

/// Lets the current thread go before others, so that the pointer stays smooth
/// while programs, this one included, keep the processor busy. Only for threads
/// that mostly wait.
pub fn prioritise_thread() {
    #[cfg(windows)]
    windows::prioritise_thread();
}

pub trait Platform: Send + Sync {
    /// None while displays are switched off or being changed.
    fn screen(&self) -> Option<Screen>;
    fn is_full_screen_app_active(&self) -> bool;

    /// Called from inside input hooks and while locks are held, so it must
    /// only queue the command, and must keep commands in order.
    fn pointer(&self, command: PointerCommand);

    fn move_to(&self, point: Point);
    /// Whether the system ignores the input that is sent to it at the moment.
    fn blocked(&self) -> Option<Blocked>;
    fn button(&self, button: Button, down: bool);
    fn wheel(&self, dx: i16, dy: i16);
    fn key(&self, key: Key, down: bool);
    /// Types text that may not be on the keyboard of this computer.
    fn text(&self, text: &str);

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

    fn extra_monitors(&self) -> ExtraMonitors;
    /// Starts to capture. An additional monitor gets a size close to `size`
    /// and is put at `position` next to the existing ones.
    fn open_capture(&self, projection: Projection, size: (u32, u32), position: Point) -> Result<Box<dyn Capture>>;
    /// Opens a normal window for the screen of a phone.
    fn open_phone_window(
        &self,
        stage: Arc<Mutex<Stage>>,
        title: &str,
        events: Box<dyn Fn(WindowEvent) + Send>,
    ) -> Result<Box<dyn Viewer>>;
    /// Covers the main monitor. `closed` is called if the user closes it.
    fn open_viewer(&self, stage: Arc<Mutex<Stage>>, closed: Box<dyn Fn() + Send>) -> Result<Box<dyn Viewer>>;

    /// Captures one of the monitors in `screen`, and tells where it begins.
    fn open_monitor(&self, number: usize) -> Result<(Box<dyn Capture>, Point)>;
    /// Opens a normal window for the computer of a teammate.
    fn open_remote_window(
        &self,
        stage: Arc<Mutex<Stage>>,
        view: RemoteView,
        events: Box<dyn Fn(RemoteEvent) + Send>,
    ) -> Result<Box<dyn Viewer>>;
    /// Shows `text` above all windows, with a button that calls `stop`.
    fn open_notice(&self, text: &str, button: &str, stop: Box<dyn Fn() + Send>) -> Result<Box<dyn Notice>>;
}
