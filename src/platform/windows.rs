//! Windows input capture, injection and clipboard.
use super::{InputEvent, Platform, PointerCommand};
use crate::geometry::{Point, Rect, Screen};
use crate::protocol::{Button, Key};
use anyhow::{bail, Result};
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CF_UNICODETEXT: u32 = 13;
/// Wakes the hook thread so that it runs queued pointer commands.
const WM_POINTER_COMMAND: u32 = WM_APP + 1;
/// Side of the invisible window that hides the parked pointer.
const COVER_SIZE: i32 = 64;

type Handler = Box<dyn Fn(InputEvent) -> bool + Send + Sync>;

// Hook callbacks carry no user data, so what they need has to be global.
static HANDLER: OnceLock<Handler> = OnceLock::new();
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
static COMMANDS: Mutex<VecDeque<PointerCommand>> = Mutex::new(VecDeque::new());

pub struct WindowsPlatform;

impl WindowsPlatform {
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
                    PointerCommand::Park => {
                        // The centre leaves room to measure movement in every direction.
                        let center = self.screen().monitors[0].center();
                        let half = COVER_SIZE / 2;
                        SetWindowPos(
                            cover,
                            HWND_TOPMOST,
                            center.x - half,
                            center.y - half,
                            COVER_SIZE,
                            COVER_SIZE,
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

/// A practically transparent window whose only job is to show no pointer.
unsafe fn create_cover(module: HINSTANCE) -> Result<HWND> {
    let class = wide("ParaparCover");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(cover_proc),
        hInstance: module,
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
    // Fully transparent windows are skipped by hit testing, so use alpha 1.
    SetLayeredWindowAttributes(window, 0, 1, LWA_ALPHA);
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
    fn screen(&self) -> Screen {
        unsafe extern "system" fn collect(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
            let monitors = &mut *(data as *mut Vec<Rect>);
            let r = &*rect;
            monitors.push(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom });
            1
        }
        let mut monitors: Vec<Rect> = Vec::new();
        unsafe {
            EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut monitors as *mut _ as LPARAM);
        }
        if monitors.is_empty() {
            // Happens briefly while displays are being switched or are asleep.
            monitors.push(Rect { left: 0, top: 0, right: 1920, bottom: 1080 });
        }
        // The primary monitor always contains the origin.
        monitors.sort_by_key(|m| !m.contains(Point { x: 0, y: 0 }));
        Screen { monitors }
    }

    fn pointer(&self, command: PointerCommand) {
        COMMANDS.lock().unwrap().push_back(command);
        unsafe { PostThreadMessageW(HOOK_THREAD.load(Ordering::SeqCst), WM_POINTER_COMMAND, 0, 0) };
    }

    fn move_to(&self, point: Point) {
        let bounds = self.screen().bounds();
        let (dx, dy) = bounds.normalise(bounds.clamp(point));
        send_mouse(dx, dy, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK);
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

    fn clipboard_version(&self) -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn clipboard_text(&self) -> Option<String> {
        let _clipboard = OpenedClipboard::open()?;
        unsafe {
            if clipboard_is_private() {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let data = GlobalLock(handle) as *const u16;
            if data.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(data, GlobalSize(handle) / 2);
            let length = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..length]);
            GlobalUnlock(handle);
            Some(text)
        }
    }

    fn set_clipboard_text(&self, text: &str) {
        let units = wide(text);
        let Some(_clipboard) = OpenedClipboard::open() else { return };
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
            let data = GlobalLock(handle) as *mut u16;
            if data.is_null() {
                return;
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), data, units.len());
            GlobalUnlock(handle);
            EmptyClipboard();
            // On success the clipboard owns the memory.
            if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                GlobalFree(handle);
            }
        }
    }
}

fn send_mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
    send(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    });
}

fn send(input: INPUT) {
    // Fails only when Windows blocks it, for example in front of an elevated window.
    unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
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
