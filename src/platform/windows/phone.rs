//! The window that shows a phone and controls it.
use super::viewer::{parts_to_paint, to_rect, Buffer};
use super::*;
use crate::protocol::PhoneButton;
use std::cell::{Cell, RefCell};
use std::sync::mpsc;

const WM_CLOSE_PHONE: u32 = WM_APP + 1;
/// The picture has another size, for example because the phone was turned.
const WM_FIT: u32 = WM_APP + 2;
/// Height of the bar with the buttons, at 96 DPI.
const BAR: i32 = 44;
const BUTTONS: [PhoneButton; 3] = [PhoneButton::Back, PhoneButton::Home, PhoneButton::Recents];
const BAR_COLOR: u32 = 0x001E_1B1B;
const LINE_COLOR: u32 = 0x00D8_D2D2;
/// Text from the clipboard is sent in pieces that fit in a message.
const MAX_TEXT: usize = 8000;
const CTRL_V: u16 = 0x16;

pub struct PhoneWindow {
    window: isize,
    stage: Arc<Mutex<Stage>>,
}

struct View {
    stage: Arc<Mutex<Stage>>,
    events: Box<dyn Fn(WindowEvent) + Send>,
    buffer: RefCell<Option<Buffer>>,
    is_shown: Cell<bool>,
    is_touching: Cell<bool>,
    /// First half of a character that takes two messages.
    half: Cell<Option<u16>>,
}

impl PhoneWindow {
    pub fn open(stage: Arc<Mutex<Stage>>, title: &str, events: Box<dyn Fn(WindowEvent) + Send>) -> Result<Self> {
        let (sender, opened) = mpsc::channel();
        let view_stage = stage.clone();
        let title = wide(title);
        std::thread::spawn(move || {
            let view = View {
                stage: view_stage,
                events,
                buffer: RefCell::new(None),
                is_shown: Cell::new(false),
                is_touching: Cell::new(false),
                half: Cell::new(None),
            };
            unsafe { run(&view, &title, sender) };
        });
        Ok(Self { window: opened.recv()??, stage })
    }
}

impl Viewer for PhoneWindow {
    fn refresh(&self, areas: &[Rect]) {
        let window = self.window as HWND;
        if areas.is_empty() {
            unsafe { PostMessageW(window, WM_FIT, 0, 0) };
            return;
        }
        let area = unsafe { picture_area(window) };
        let Some(placement) = self.stage.lock().unwrap().placement(area.right, area.bottom) else { return };
        for part in areas {
            unsafe { InvalidateRect(window, &to_rect(placement.in_window(*part)), 0) };
        }
    }
}

impl Drop for PhoneWindow {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE_PHONE, 0, 0) };
    }
}

/// Opens the window and runs it until it is closed. `view` outlives it.
unsafe fn run(view: &View, title: &[u16], opened: mpsc::Sender<Result<isize>>) {
    let module = GetModuleHandleW(null());
    let class = wide("ParaparPhone");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module,
        hIcon: LoadIconW(module, std::ptr::without_provenance(1)),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    // Fails harmlessly if it is registered already.
    RegisterClassW(&definition);
    // It appears with the first picture, whose size it needs.
    let window = CreateWindowExW(
        0,
        class.as_ptr(),
        title.as_ptr(),
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        400,
        800,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if window.is_null() {
        let _ = opened.send(Err(std::io::Error::last_os_error().into()));
        return;
    }
    SetWindowLongPtrW(window, GWLP_USERDATA, view as *const View as isize);
    let dark: BOOL = 1;
    DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
    let _ = opened.send(Ok(window as isize));

    let mut message: MSG = std::mem::zeroed();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

unsafe fn scale(window: HWND, value: i32) -> i32 {
    value * GetDpiForWindow(window).max(96) as i32 / 96
}

/// The part of the window above the bar.
unsafe fn picture_area(window: HWND) -> Rect {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    Rect { left: 0, top: 0, right: client.right, bottom: (client.bottom - scale(window, BAR)).max(0) }
}

unsafe fn button_areas(window: HWND) -> [RECT; 3] {
    let picture = picture_area(window);
    let width = picture.right / 3;
    [0, 1, 2].map(|number| RECT {
        left: number * width,
        top: picture.bottom,
        right: (number + 1) * width,
        bottom: picture.bottom + scale(window, BAR),
    })
}

/// Gives the window the shape of the picture. Its size on the screen stays
/// about the same after the first time.
unsafe fn fit(window: HWND, view: &View) {
    let (width, height) = {
        let stage = view.stage.lock().unwrap();
        (f64::from(stage.picture.width), f64::from(stage.picture.height))
    };
    if width == 0.0 || height == 0.0 {
        return;
    }
    if IsZoomed(window) == 0 && IsIconic(window) == 0 {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = from_rect(&info.rcWork);
        let mut frame = RECT { left: 0, top: 0, right: 0, bottom: scale(window, BAR) };
        AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, 0, 0, GetDpiForWindow(window).max(96));
        let frame = from_rect(&frame);
        let room = (f64::from(work.width() - frame.width()), f64::from(work.height() - frame.height()));
        let area = picture_area(window);
        let longest = if view.is_shown.get() { f64::from(area.right.max(area.bottom)) } else { room.1 * 0.86 };
        let factor = (longest / width.max(height)).min(room.0 / width).min(room.1 / height);
        let size = ((width * factor) as i32 + frame.width(), (height * factor) as i32 + frame.height());
        let mut place: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut place);
        if !view.is_shown.get() {
            place.top = work.top + (work.height() - size.1) / 2;
            place.left = work.left + (work.width() - size.0) / 2;
        }
        let left = place.left.min(work.right - size.0).max(work.left);
        let top = place.top.min(work.bottom - size.1).max(work.top);
        SetWindowPos(window, null_mut(), left, top, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    if !view.is_shown.replace(true) {
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
    }
    InvalidateRect(window, null(), 0);
}

fn position(l: LPARAM) -> Point {
    Point { x: i32::from(l as i16), y: i32::from((l >> 16) as i16) }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let view = GetWindowLongPtrW(window, GWLP_USERDATA) as *const View;
    let Some(view) = view.as_ref() else { return DefWindowProcW(window, message, w, l) };
    let send = |message| (view.events)(WindowEvent::Input(message));
    match message {
        WM_PAINT => paint(window, view),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(window, null(), 0);
        }
        WM_FIT => fit(window, view),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let point = position(l);
            if picture_area(window).contains(point) {
                if let Some(point) = touched(window, view, point) {
                    SetCapture(window);
                    view.is_touching.set(true);
                    send(Message::Move(point));
                    send(Message::Button { button: Button::Left, down: true });
                }
            } else if let Some(number) = button_areas(window).iter().position(|a| from_rect(a).contains(point)) {
                send(Message::PhoneButton(BUTTONS[number]));
            }
        }
        WM_MOUSEMOVE if view.is_touching.get() => {
            if let Some(point) = touched(window, view, position(l)) {
                send(Message::Move(point));
            }
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
        }
        // Follows every release, and also comes if another window takes over.
        WM_CAPTURECHANGED => {
            if view.is_touching.replace(false) {
                send(Message::Button { button: Button::Left, down: false });
            }
        }
        WM_RBUTTONUP | WM_XBUTTONUP => send(Message::PhoneButton(PhoneButton::Back)),
        WM_MBUTTONUP => send(Message::PhoneButton(PhoneButton::Home)),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let Point { x, y } = position(l);
            let mut point = POINT { x, y };
            ScreenToClient(window, &mut point);
            if let Some(point) = touched(window, view, Point { x: point.x, y: point.y }) {
                let distance = (w >> 16) as i16;
                let is_vertical = message == WM_MOUSEWHEEL;
                send(Message::Move(point));
                send(Message::Wheel {
                    dx: if is_vertical { 0 } else { distance },
                    dy: if is_vertical { distance } else { 0 },
                });
            }
        }
        WM_KEYDOWN | WM_KEYUP => {
            let (vk, down) = (w as u16, message == WM_KEYDOWN);
            match vk {
                VK_ESCAPE if down => send(Message::PhoneButton(PhoneButton::Back)),
                VK_BACK | VK_TAB | VK_RETURN | VK_DELETE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END => {
                    let key = Key { scan: (l >> 16) as u16 & 0xFF, extended: l >> 24 & 1 != 0, vk };
                    send(Message::Key { key, down });
                }
                _ => {}
            }
        }
        WM_CHAR => typed(view, w as u16),
        // The window goes when the connection does.
        WM_CLOSE => (view.events)(WindowEvent::Closed),
        WM_CLOSE_PHONE => {
            DestroyWindow(window);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

/// The nearest point of the phone's screen.
unsafe fn touched(window: HWND, view: &View, point: Point) -> Option<Point> {
    let area = picture_area(window);
    let stage = view.stage.lock().unwrap();
    let Point { x, y } = stage.placement(area.right, area.bottom)?.in_picture(point);
    let last = (stage.picture.width as i32 - 1, stage.picture.height as i32 - 1);
    Some(Point { x: x.clamp(0, last.0), y: y.clamp(0, last.1) })
}

fn typed(view: &View, unit: u16) {
    let send = |text: String| (view.events)(WindowEvent::Input(Message::Text(text)));
    if unit == CTRL_V {
        if let Some(text) = clipboard_text() {
            let characters: Vec<char> = text.replace("\r\n", "\n").chars().collect();
            characters.chunks(MAX_TEXT).for_each(|part| send(part.iter().collect()));
        }
        return;
    }
    // Enter, Backspace and the like arrive as keys.
    if unit < 0x20 || unit == 0x7F {
        return;
    }
    let units: Vec<u16> = view.half.take().into_iter().chain([unit]).collect();
    if (0xD800..0xDC00).contains(&unit) {
        view.half.set(Some(unit));
    } else if let Ok(text) = String::from_utf16(&units) {
        send(text);
    }
}

fn clipboard_text() -> Option<String> {
    let _clipboard = OpenedClipboard::open()?;
    let data = unsafe { read_memory(GetClipboardData(CF_UNICODETEXT)) }?;
    let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}

unsafe fn paint(window: HWND, view: &View) {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let mut paint: PAINTSTRUCT = std::mem::zeroed();
    let context = BeginPaint(window, &mut paint);
    let parts = parts_to_paint(window, &paint);
    let mut buffer = view.buffer.borrow_mut();
    if buffer.as_ref().is_none_or(|b| (b.width, b.height) != (client.right, client.bottom)) {
        *buffer = Buffer::new(client.right, client.bottom).ok();
    }
    if let Some(buffer) = buffer.as_mut() {
        let part = from_rect(&paint.rcPaint);
        let picture = picture_area(window);
        let stage = view.stage.lock().unwrap();
        let pixels = buffer.pixels_mut();
        parts.iter().for_each(|part| stage.draw(pixels, picture.right, picture.bottom, *part));
        drop(stage);
        if part.bottom > picture.bottom {
            draw_bar(window, buffer.context);
        }
        let (width, height) = (part.width(), part.height());
        BitBlt(context, part.left, part.top, width, height, buffer.context, part.left, part.top, SRCCOPY);
    }
    EndPaint(window, &paint);
}

/// The usual signs of Android: a triangle, a circle and a square.
unsafe fn draw_bar(window: HWND, context: HDC) {
    let areas = button_areas(window);
    let fill = CreateSolidBrush(BAR_COLOR);
    let line = CreatePen(PS_SOLID, scale(window, 2), LINE_COLOR);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    FillRect(context, &RECT { top: areas[0].top, ..client }, fill);
    let previous = [SelectObject(context, fill), SelectObject(context, line)];
    let size = scale(window, 7);
    for (area, button) in areas.iter().zip(BUTTONS) {
        let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        match button {
            PhoneButton::Back => {
                let corners = [(-size, 0), (size * 3 / 4, -size), (size * 3 / 4, size)];
                let corners = corners.map(|(dx, dy)| POINT { x: x + dx, y: y + dy });
                Polygon(context, corners.as_ptr(), 3);
            }
            PhoneButton::Home => {
                Ellipse(context, x - size, y - size, x + size, y + size);
            }
            PhoneButton::Recents => {
                Rectangle(context, x - size, y - size, x + size, y + size);
            }
        }
    }
    for object in previous {
        SelectObject(context, object);
    }
    DeleteObject(fill);
    DeleteObject(line);
}
