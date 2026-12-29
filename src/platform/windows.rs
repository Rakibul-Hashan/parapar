//! Windows input capture, injection and clipboard.
use super::{
    Blocked, Capture, ExtraMonitors, InputEvent, Notice, Platform, PointerCommand, Projection, RemoteEvent, RemoteView,
    Viewer, WindowEvent,
};
use crate::clipboard::{Content, Format};
use crate::geometry::{Point, Rect, Screen};
use crate::protocol::{Button, Key, Message};
use crate::scan::DeviceKind;
use crate::stage::Stage;
use anyhow::{bail, ensure, Context, Result};
use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::Networking::WinSock::*;
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY,
};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod capture;
pub mod http;
pub mod install;
pub mod monitor;
mod notice;
mod phone;
mod remote;
mod viewer;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const DROPEFFECT_COPY: u32 = 1;
/// Wakes the hook thread so that it runs queued pointer commands.
const WM_POINTER_COMMAND: u32 = WM_APP + 1;
/// Side of the invisible window that hides the parked pointer.
const COVER_SIZE: i32 = 64;
/// Opacity, out of 255, of the same window when it darkens the screens.
const DIM_ALPHA: u8 = 150;

type Handler = Box<dyn Fn(InputEvent) -> bool + Send + Sync>;

// Hook callbacks carry no user data, so what they need has to be global.
static HANDLER: OnceLock<Handler> = OnceLock::new();
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// Where another computer has put the pointer, to see whether it got there.
static TARGET: Mutex<Option<Point>> = Mutex::new(None);
static COMMANDS: Mutex<VecDeque<PointerCommand>> = Mutex::new(VecDeque::new());

pub struct WindowsPlatform;

impl WindowsPlatform {
    /// Create this before any window.
    pub fn new() -> Self {
        // Without this, coordinates are scaled on high-DPI monitors.
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self
    }

    /// Installs the input hooks and runs their message loop on this thread.
    pub fn capture(&self, handler: Handler) -> Result<()> {
        if HANDLER.set(handler).is_err() {
            bail!("input capture is already running");
        }
        unsafe {
            // Windows holds the pointer back until the hook has answered.
            prioritise_thread();
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
            let module = GetModuleHandleW(null());
            let cover = create_cover(module)?;
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0);
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0);
            if mouse.is_null() || keyboard.is_null() {
                bail!("cannot install input hooks: {}", std::io::Error::last_os_error());
            }
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if message.hwnd.is_null() && message.message == WM_POINTER_COMMAND {
                    self.run_pointer_commands(cover);
                } else {
                    DispatchMessageW(&message);
                }
            }
            UnhookWindowsHookEx(mouse);
            UnhookWindowsHookEx(keyboard);
        }
        Ok(())
    }

    fn run_pointer_commands(&self, cover: HWND) {
        loop {
            // Take the lock per command: SetCursorPos can re-enter our hook.
            let Some(command) = COMMANDS.lock().unwrap().pop_front() else { return };
            unsafe {
                match command {
                    PointerCommand::Park { dim } => {
                        let screen = self.screen_or_default();
                        // The centre leaves room to measure movement in every direction.
                        let center = screen.monitors[0].center();
                        let half = COVER_SIZE / 2;
                        let area = if dim {
                            screen.bounds()
                        } else {
                            Rect {
                                left: center.x - half,
                                top: center.y - half,
                                right: center.x + half,
                                bottom: center.y + half,
                            }
                        };
                        // Fully transparent windows are skipped by hit testing, so use alpha 1.
                        SetLayeredWindowAttributes(cover, 0, if dim { DIM_ALPHA } else { 1 }, LWA_ALPHA);
                        SetWindowPos(
                            cover,
                            HWND_TOPMOST,
                            area.left,
                            area.top,
                            area.width(),
                            area.height(),
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        SetCursorPos(center.x, center.y);
                    }
                    PointerCommand::Unpark(point) => {
                        ShowWindow(cover, SW_HIDE);
                        SetCursorPos(point.x, point.y);
                    }
                }
            }
        }
    }
}

impl Default for WindowsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

/// A window without a pointer, placed over the parked one to hide it.
unsafe fn create_cover(module: HINSTANCE) -> Result<HWND> {
    let class = wide("ParaparCover");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(cover_proc),
        hInstance: module,
        hbrBackground: GetStockObject(BLACK_BRUSH),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&definition);
    let window = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        class.as_ptr(),
        class.as_ptr(),
        WS_POPUP,
        0,
        0,
        COVER_SIZE,
        COVER_SIZE,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if window.is_null() {
        bail!("cannot create a window: {}", std::io::Error::last_os_error());
    }
    Ok(window)
}

unsafe extern "system" fn cover_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_SETCURSOR {
        SetCursor(null_mut());
        return 1;
    }
    DefWindowProcW(window, message, w, l)
}

fn dispatch(event: InputEvent) -> bool {
    HANDLER.get().is_some_and(|handler| handler(event))
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(l as *const MSLLHOOKSTRUCT);
        let high_word = (info.mouseData >> 16) as i16;
        let extra_button = || if high_word == XBUTTON1 as i16 { Button::X1 } else { Button::X2 };
        // Injected events come from programs, including our own SetCursorPos.
        let event = if info.flags & LLMHF_INJECTED != 0 {
            None
        } else {
            match w as u32 {
                WM_MOUSEMOVE => {
                    let mut current = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut current);
                    Some(InputEvent::Move {
                        current: Point { x: current.x, y: current.y },
                        to: Point { x: info.pt.x, y: info.pt.y },
                    })
                }
                WM_LBUTTONDOWN => Some(InputEvent::Button { button: Button::Left, down: true }),
                WM_LBUTTONUP => Some(InputEvent::Button { button: Button::Left, down: false }),
                WM_RBUTTONDOWN => Some(InputEvent::Button { button: Button::Right, down: true }),
                WM_RBUTTONUP => Some(InputEvent::Button { button: Button::Right, down: false }),
                WM_MBUTTONDOWN => Some(InputEvent::Button { button: Button::Middle, down: true }),
                WM_MBUTTONUP => Some(InputEvent::Button { button: Button::Middle, down: false }),
                WM_XBUTTONDOWN => Some(InputEvent::Button { button: extra_button(), down: true }),
                WM_XBUTTONUP => Some(InputEvent::Button { button: extra_button(), down: false }),
                WM_MOUSEWHEEL => Some(InputEvent::Wheel { dx: 0, dy: high_word }),
                WM_MOUSEHWHEEL => Some(InputEvent::Wheel { dx: high_word, dy: 0 }),
                _ => None,
            }
        };
        if event.is_some_and(dispatch) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

unsafe extern "system" fn keyboard_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(l as *const KBDLLHOOKSTRUCT);
        if info.flags & LLKHF_INJECTED == 0 {
            let key = Key {
                scan: info.scanCode as u16,
                extended: info.flags & LLKHF_EXTENDED != 0,
                vk: info.vkCode as u16,
            };
            if dispatch(InputEvent::Key { key, down: info.flags & LLKHF_UP == 0 }) {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

impl Platform for WindowsPlatform {
    /// Without the additional monitors in use: other computers stand in
    /// their place.
    fn screen(&self) -> Option<Screen> {
        let monitors = monitors().into_iter().filter(|(_, name)| !monitor::is_in_use(name)).map(|(area, _)| area);
        let monitors: Vec<Rect> = monitors.collect();
        (!monitors.is_empty()).then_some(Screen { monitors })
    }

    fn is_full_screen_app_active(&self) -> bool {
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() {
                return false;
            }
            // The desktop itself also covers the whole screen.
            let mut class = [0u16; 32];
            let length = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
            let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "#32769") {
                return false;
            }
            let mut area: RECT = std::mem::zeroed();
            GetWindowRect(window, &mut area);
            let area = from_rect(&area);
            // Maximised windows with a title bar leave the caption style on.
            let has_caption = GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
            !has_caption
                && self.screen().is_some_and(|screen| {
                    screen.monitors.iter().any(|m| {
                        area.left <= m.left
                            && area.top <= m.top
                            && area.right >= m.right
                            && area.bottom >= m.bottom
                    })
                })
        }
    }

    fn pointer(&self, command: PointerCommand) {
        COMMANDS.lock().unwrap().push_back(command);
        unsafe { PostThreadMessageW(HOOK_THREAD.load(Ordering::SeqCst), WM_POINTER_COMMAND, 0, 0) };
    }

    fn move_to(&self, point: Point) {
        // Positions are relative to all monitors together. This runs for every
        // movement, so it does not ask for each monitor.
        let metric = |index| unsafe { GetSystemMetrics(index) };
        let (left, top) = (metric(SM_XVIRTUALSCREEN), metric(SM_YVIRTUALSCREEN));
        let (right, bottom) = (left + metric(SM_CXVIRTUALSCREEN), top + metric(SM_CYVIRTUALSCREEN));
        let bounds = Rect { left, top, right, bottom };
        if !bounds.is_valid() {
            return;
        }
        let point = bounds.clamp(point);
        *TARGET.lock().unwrap() = Some(point);
        let (dx, dy) = bounds.normalise(point);
        send_mouse(dx, dy, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK);
    }

    /// `SendInput` does not tell that Windows has blocked it.
    fn blocked(&self) -> Option<Blocked> {
        if is_secure_desktop_shown() {
            return Some(Blocked::ByWindows);
        }
        let target = (*TARGET.lock().unwrap())?;
        let mut current = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut current) };
        // Rounding moves it by a pixel at most.
        let has_arrived = (current.x - target.x).abs() <= 2 && (current.y - target.y).abs() <= 2;
        (!has_arrived && is_foreground_privileged()).then_some(Blocked::ByProgram)
    }

    fn button(&self, button: Button, down: bool) {
        let (press, release, data) = match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
            Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
            Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
            Button::X1 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, i32::from(XBUTTON1)),
            Button::X2 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, i32::from(XBUTTON2)),
        };
        send_mouse(0, 0, data, if down { press } else { release });
    }

    fn wheel(&self, dx: i16, dy: i16) {
        if dy != 0 {
            send_mouse(0, 0, i32::from(dy), MOUSEEVENTF_WHEEL);
        }
        if dx != 0 {
            send_mouse(0, 0, i32::from(dx), MOUSEEVENTF_HWHEEL);
        }
    }

    fn key(&self, key: Key, down: bool) {
        // Phantom Ctrl of AltGr: this computer's own layout adds it if needed.
        if key.scan > 0xFF {
            return;
        }
        // Pause shares its scan code with Num Lock.
        let by_vk = key.scan == 0 || key.vk == VK_PAUSE;
        let mut flags = if by_vk { 0 } else { KEYEVENTF_SCANCODE };
        if key.extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        send(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    // Windows ignores this for scan codes, but Wine needs it.
                    wVk: key.vk,
                    wScan: key.scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }

    fn text(&self, text: &str) {
        for character in text.chars() {
            if character == '\n' {
                let enter = Key { scan: 0x1C, extended: false, vk: VK_RETURN };
                self.key(enter, true);
                self.key(enter, false);
                continue;
            }
            // Characters beyond the first 65536 take two events.
            for &unit in character.encode_utf16(&mut [0; 2]).iter() {
                send_unit(unit, 0);
                send_unit(unit, KEYEVENTF_KEYUP);
            }
        }
    }

    fn clipboard_version(&self) -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn read_clipboard(&self) -> Option<Content> {
        let _clipboard = OpenedClipboard::open()?;
        unsafe {
            if clipboard_is_private() {
                return None;
            }
            let files = read_files(GetClipboardData(CF_HDROP));
            if !files.is_empty() {
                return Some(Content::Files(files));
            }
            let mut formats = Vec::new();
            for format in [Format::Text, Format::Html, Format::RichText] {
                if let Some(data) = read_memory(GetClipboardData(format_id(format))) {
                    formats.push((format, data));
                }
            }
            // Office offers copied text as a picture too; that is not worth sending.
            if !formats.iter().any(|(format, _)| *format == Format::Text) {
                if let Some(data) = read_memory(GetClipboardData(CF_DIB)) {
                    formats.push((Format::Image, data));
                }
            }
            (!formats.is_empty()).then_some(Content::Formats(formats))
        }
    }

    fn write_clipboard(&self, content: &Content) {
        let Some(_clipboard) = OpenedClipboard::open() else { return };
        unsafe {
            EmptyClipboard();
            match content {
                Content::Formats(formats) => {
                    for (format, data) in formats {
                        write_memory(format_id(*format), data);
                    }
                }
                Content::Files(files) => {
                    write_memory(CF_HDROP, &drop_list(files));
                    let effect = RegisterClipboardFormatW(wide("Preferred DropEffect").as_ptr());
                    write_memory(effect, &DROPEFFECT_COPY.to_le_bytes());
                }
            }
        }
    }

    fn device_kind(&self) -> DeviceKind {
        let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
        if role == PlatformRoleMobile || role == PlatformRoleSlate {
            DeviceKind::WindowsLaptop
        } else {
            DeviceKind::WindowsPc
        }
    }

    fn neighbours(&self) -> Vec<Ipv4Addr> {
        let mut table = null_mut();
        if unsafe { GetIpNetTable2(AF_INET, &mut table) } != NO_ERROR {
            return Vec::new();
        }
        let rows = unsafe { std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) };
        let neighbours = rows
            .iter()
            .filter(|row| {
                let hardware = &row.PhysicalAddress[..6];
                // Group addresses have the lowest bit of the first byte set.
                let is_device = row.PhysicalAddressLength == 6 && hardware != [0; 6] && hardware[0] & 1 == 0;
                is_device && row.State != NlnsUnreachable && row.State != NlnsIncomplete
            })
            .map(|row| Ipv4Addr::from(unsafe { row.Address.Ipv4.sin_addr.S_un.S_addr }.to_ne_bytes()))
            .collect();
        unsafe { FreeMibTable(table.cast()) };
        neighbours
    }

    fn extra_monitors(&self) -> ExtraMonitors {
        monitor::status()
    }

    fn open_capture(&self, projection: Projection, size: (u32, u32), position: Point) -> Result<Box<dyn Capture>> {
        let (name, extra) = match projection {
            Projection::Extend => {
                let extra = monitor::ExtraMonitor::connect(size, position)?;
                (extra.name.clone(), Some(extra))
            }
            Projection::Duplicate => (monitor::main_monitor().context("there is no main monitor")?, None),
        };
        Ok(Box::new(capture::ScreenCapture::new(name, extra)?))
    }

    fn open_phone_window(
        &self,
        stage: Arc<Mutex<Stage>>,
        title: &str,
        events: Box<dyn Fn(WindowEvent) + Send>,
    ) -> Result<Box<dyn Viewer>> {
        Ok(Box::new(phone::PhoneWindow::open(stage, title, events)?))
    }

    fn open_viewer(&self, stage: Arc<Mutex<Stage>>, closed: Box<dyn Fn() + Send>) -> Result<Box<dyn Viewer>> {
        Ok(Box::new(viewer::ScreenViewer::open(stage, closed)?))
    }

    fn gateway(&self) -> Option<Ipv4Addr> {
        let mut route: MIB_IPFORWARDROW = unsafe { std::mem::zeroed() };
        // Looking up the route to a public address sends nothing.
        let target = u32::from_ne_bytes([8, 8, 8, 8]);
        let result = unsafe { GetBestRoute(target, 0, &mut route) };
        let gateway = Ipv4Addr::from(route.dwForwardNextHop.to_ne_bytes());
        (result == NO_ERROR && !gateway.is_unspecified()).then_some(gateway)
    }

    fn open_monitor(&self, number: usize) -> Result<(Box<dyn Capture>, Point)> {
        // In the order of `screen`.
        let mut monitors = monitors().into_iter().filter(|(_, name)| !monitor::is_in_use(name));
        let (area, name) = monitors.nth(number).context("there is no such monitor")?;
        Ok((Box::new(capture::ScreenCapture::new(name, None)?), Point { x: area.left, y: area.top }))
    }

    fn open_remote_window(
        &self,
        stage: Arc<Mutex<Stage>>,
        view: RemoteView,
        events: Box<dyn Fn(RemoteEvent) + Send>,
    ) -> Result<Box<dyn Viewer>> {
        Ok(Box::new(remote::RemoteWindow::open(stage, view, events)?))
    }

    fn open_notice(&self, text: &str, button: &str, stop: Box<dyn Fn() + Send>) -> Result<Box<dyn Notice>> {
        Ok(Box::new(notice::Sign::open(text, button, stop)?))
    }
}

impl WindowsPlatform {
    fn screen_or_default(&self) -> Screen {
        self.screen().unwrap_or_else(|| Screen {
            monitors: vec![Rect { left: 0, top: 0, right: 1920, bottom: 1080 }],
        })
    }
}

/// Area and device name of each monitor, the primary one first.
fn monitors() -> Vec<(Rect, String)> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, area: *mut RECT, data: LPARAM) -> BOOL {
        let monitors = &mut *(data as *mut Vec<(Rect, String)>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast());
        monitors.push((from_rect(&*area), from_wide(&info.szDevice)));
        1
    }
    let mut monitors: Vec<(Rect, String)> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut monitors as *mut _ as LPARAM) };
    // The primary monitor always contains the origin.
    monitors.sort_by_key(|(m, _)| (!m.contains(Point { x: 0, y: 0 }), m.left, m.top));
    monitors
}

fn from_rect(r: &RECT) -> Rect {
    Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn format_id(format: Format) -> u32 {
    let registered = |name: &str| unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
    match format {
        Format::Text => CF_UNICODETEXT,
        Format::Image => CF_DIB,
        Format::Html => registered("HTML Format"),
        Format::RichText => registered("Rich Text Format"),
    }
}

unsafe fn read_memory(handle: HANDLE) -> Option<Vec<u8>> {
    if handle.is_null() {
        return None;
    }
    let data = GlobalLock(handle) as *const u8;
    if data.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(data, GlobalSize(handle)).to_vec();
    GlobalUnlock(handle);
    (!bytes.is_empty()).then_some(bytes)
}

unsafe fn write_memory(format: u32, bytes: &[u8]) {
    // Text must end with a zero, which the sender may have left out.
    let is_binary = matches!(format, CF_DIB | CF_HDROP);
    let missing_end = if is_binary || bytes.ends_with(&[0, 0]) { 0 } else { 2 };
    let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len() + missing_end);
    let data = GlobalLock(handle) as *mut u8;
    if data.is_null() {
        return;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
    GlobalUnlock(handle);
    // On success the clipboard owns the memory.
    if SetClipboardData(format, handle).is_null() {
        GlobalFree(handle);
    }
}

unsafe fn read_files(handle: HANDLE) -> Vec<PathBuf> {
    if handle.is_null() {
        return Vec::new();
    }
    let count = DragQueryFileW(handle, u32::MAX, null_mut(), 0);
    (0..count)
        .map(|i| {
            let length = DragQueryFileW(handle, i, null_mut(), 0) as usize;
            let mut buffer = vec![0u16; length + 1];
            DragQueryFileW(handle, i, buffer.as_mut_ptr(), buffer.len() as u32);
            std::ffi::OsString::from_wide(&buffer[..length]).into()
        })
        .collect()
}

/// A DROPFILES header followed by the paths, each ending in a zero, and one more zero.
fn drop_list(files: &[PathBuf]) -> Vec<u8> {
    const HEADER: u32 = 20;
    let mut bytes = Vec::new();
    for field in [HEADER, 0, 0, 0, 1] {
        bytes.extend(field.to_le_bytes());
    }
    for file in files {
        bytes.extend(file.as_os_str().encode_wide().chain(Some(0)).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    bytes
}

fn send_mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
    send(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    });
}

pub fn prioritise_thread() {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

fn send(input: INPUT) {
    // Fails only when Windows blocks it, for example in front of an elevated window.
    unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
}

/// Whether Windows shows a question for administrator rights or the lock
/// screen, which no normal program can reach.
fn is_secure_desktop_shown() -> bool {
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if !desktop.is_null() {
            CloseDesktop(desktop);
            return false;
        }
        let is_denied = GetLastError() == ERROR_ACCESS_DENIED;
        // Movement ends a screen saver, so that must still get through.
        let mut has_saver: BOOL = 0;
        SystemParametersInfoW(SPI_GETSCREENSAVERRUNNING, 0, (&mut has_saver as *mut BOOL).cast(), 0);
        is_denied && has_saver == 0
    }
}

/// Whether the program in front has more rights than this one. Windows then
/// ignores all input that this one sends.
fn is_foreground_privileged() -> bool {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut id);
        if id == 0 {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let theirs = integrity(process);
        CloseHandle(process);
        match (theirs, integrity(GetCurrentProcess())) {
            (Ok(theirs), Ok(own)) => theirs > own,
            // The rights of a more powerful program cannot always be read.
            (Err(error), Ok(_)) => error == ERROR_ACCESS_DENIED,
            _ => false,
        }
    }
}

/// The integrity level of a process, or the error code of Windows.
unsafe fn integrity(process: HANDLE) -> Result<u32, u32> {
    let mut token = null_mut();
    if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
        return Err(GetLastError());
    }
    // The label, followed by the identifier it points to. Aligned for both.
    let mut buffer = [0u64; 16];
    let (size, mut length) = (std::mem::size_of_val(&buffer) as u32, 0);
    let is_read = GetTokenInformation(token, TokenIntegrityLevel, buffer.as_mut_ptr().cast(), size, &mut length) != 0;
    let error = GetLastError();
    CloseHandle(token);
    if !is_read {
        return Err(error);
    }
    let identifier = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
    let last = u32::from(*GetSidSubAuthorityCount(identifier)).saturating_sub(1);
    Ok(*GetSidSubAuthority(identifier, last))
}

fn send_unit(unit: u16, flags: u32) {
    let ki = KEYBDINPUT { wVk: 0, wScan: unit, dwFlags: KEYEVENTF_UNICODE | flags, time: 0, dwExtraInfo: 0 };
    send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
}

/// Password managers mark secrets with these formats; never share those.
unsafe fn clipboard_is_private() -> bool {
    let format = |name: &str| RegisterClipboardFormatW(wide(name).as_ptr());
    if IsClipboardFormatAvailable(format("ExcludeClipboardContentFromMonitorProcessing")) != 0 {
        return true;
    }
    ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"].into_iter().any(|name| {
        let handle = GetClipboardData(format(name));
        if handle.is_null() || GlobalSize(handle) < 4 {
            return false;
        }
        let data = GlobalLock(handle) as *const u32;
        let denied = !data.is_null() && data.read_unaligned() == 0;
        GlobalUnlock(handle);
        denied
    })
}

struct OpenedClipboard;

impl OpenedClipboard {
    /// Another program may hold the clipboard for a moment, so retry briefly.
    fn open() -> Option<Self> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Self);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Text up to the first zero.
fn from_wide(text: &[u16]) -> String {
    let length = text.iter().position(|&unit| unit == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..length])
}

// ----- Application services -----

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_NAME: &str = "Parapar";

pub fn starts_with_windows() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(APP_NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == ERROR_SUCCESS
    }
}

/// With the program that Windows starts, or without any.
pub fn set_starts_with_windows(program: Option<&Path>) -> Result<()> {
    let (key, name) = (wide(RUN_KEY), wide(APP_NAME));
    let status = unsafe {
        if let Some(program) = program {
            let command = wide(&format!("\"{}\" --hidden", program.display()));
            let size = (command.len() * 2) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), size)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        }
    };
    ensure!(status == ERROR_SUCCESS, "Windows refused the change (error {status})");
    Ok(())
}

pub fn is_elevated() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Starts a second copy that replaces this one. Fails if the user declines
/// the administrator prompt.
pub fn start_replacement(as_administrator: bool, arguments: &str) -> Result<()> {
    start_program(&std::env::current_exe()?, as_administrator, arguments)
}

/// Starts this or another copy, which waits until the running one has ended.
pub fn start_program(program: &Path, as_administrator: bool, arguments: &str) -> Result<()> {
    let verb = wide(if as_administrator { "runas" } else { "open" });
    let program = wide(&program.display().to_string());
    let arguments = wide(&format!("--replace {arguments}"));
    let result = unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), program.as_ptr(), arguments.as_ptr(), null(), SW_SHOWNORMAL)
    };
    ensure!(result as isize > 32, "the new copy did not start");
    Ok(())
}

/// How long nobody has used the mouse or keyboard of this computer.
pub fn unused_for() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if GetLastInputInfo(&mut last) == 0 {
            return Duration::ZERO;
        }
        // Both count milliseconds and start again at zero after 49 days.
        Duration::from_millis(GetTickCount().wrapping_sub(last.dwTime).into())
    }
}

pub fn open_display_settings() -> Result<()> {
    open_page("ms-settings:display")
}

/// Opens a page of the settings, or a web page in the browser.
pub fn open_page(address: &str) -> Result<()> {
    let (verb, page) = (wide("open"), wide(address));
    let result = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), page.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    ensure!(result as isize > 32, "{address} did not open");
    Ok(())
}

/// Ends the copies of Parapar that this user runs, whatever folder they are in.
/// Fails if one runs as administrator and this one does not.
fn end_other_copies() -> Result<()> {
    unsafe {
        let me = GetCurrentProcessId();
        let session = |process| {
            let mut session = 0;
            (ProcessIdToSessionId(process, &mut session) != 0).then_some(session)
        };
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(list != INVALID_HANDLE_VALUE, "Windows does not tell which programs run");
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut found = Vec::new();
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more {
            let end = entry.szExeFile.iter().position(|&unit| unit == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            let process = entry.th32ProcessID;
            if name.eq_ignore_ascii_case("parapar.exe") && process != me && session(process) == session(me) {
                found.push(process);
            }
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
        for process in found {
            let handle = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, process);
            ensure!(!handle.is_null(), "Parapar is open as administrator");
            let has_ended = TerminateProcess(handle, 0) != 0 && WaitForSingleObject(handle, 5000) == WAIT_OBJECT_0;
            CloseHandle(handle);
            ensure!(has_ended, "Parapar does not close");
        }
    }
    Ok(())
}

/// Makes sure only one copy runs per user session.
pub struct SingleInstance {
    show_request: HANDLE,
}

// SAFETY: event handles may be used from any thread.
unsafe impl Send for SingleInstance {}

impl SingleInstance {
    /// None if another copy is running; that copy is asked to show its window.
    /// With `wait`, gives the other copy time to exit first.
    pub fn acquire(wait: bool) -> Option<Self> {
        let event_name = wide("Local\\Parapar.Show");
        for attempt in 0.. {
            unsafe {
                let event = CreateEventW(null(), 0, 0, event_name.as_ptr());
                if GetLastError() != ERROR_ALREADY_EXISTS {
                    return Some(Self { show_request: event });
                }
                if !wait || attempt >= 50 {
                    SetEvent(event);
                    CloseHandle(event);
                    return None;
                }
                CloseHandle(event);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }

    /// Blocks until another copy was started.
    pub fn wait_for_show_request(&self) {
        unsafe { WaitForSingleObject(self.show_request, INFINITE) };
    }
}

/// A window that may be shown or hidden from any thread.
#[derive(Clone, Copy)]
pub struct MainWindow(pub isize);

impl MainWindow {
    pub fn show(self) {
        let window = self.0 as HWND;
        self.set_cloaked(false);
        unsafe {
            ShowWindowAsync(window, if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(window);
        }
    }

    pub fn hide(self) {
        unsafe { ShowWindowAsync(self.0 as HWND, SW_HIDE) };
    }

    /// False while it is hidden or minimised.
    pub fn is_shown(self) -> bool {
        let window = self.0 as HWND;
        unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 }
    }

    /// A cloaked window counts as visible but is not drawn on the screen.
    pub fn set_cloaked(self, cloaked: bool) {
        let value = BOOL::from(cloaked);
        let size = std::mem::size_of::<BOOL>() as u32;
        unsafe {
            DwmSetWindowAttribute(self.0 as HWND, DWMWA_CLOAK as u32, &value as *const _ as *const _, size);
        }
    }
}

/// Asks a question that is answered with yes or no.
fn ask(text: &str) -> bool {
    unsafe {
        MessageBoxW(null_mut(), wide(text).as_ptr(), wide(APP_NAME).as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES
    }
}

pub fn show_error(text: &str) {
    unsafe {
        MessageBoxW(null_mut(), wide(text).as_ptr(), wide(APP_NAME).as_ptr(), MB_OK | MB_ICONERROR);
    }
}
