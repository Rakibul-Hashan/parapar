//! The window that shows and controls the computer of a teammate.
use super::viewer::{parts_to_paint, to_rect, Buffer};
use super::*;
use std::cell::{Cell, RefCell};
use std::sync::mpsc;

const WM_CLOSE_REMOTE: u32 = WM_APP + 1;
/// The first picture, or one of another size.
const WM_FIT: u32 = WM_APP + 2;
/// Height of the bar with the monitors, at 96 DPI.
const BAR: i32 = 44;
const TAB: i32 = 96;
const BAR_COLOR: u32 = 0x001E_1B1B;
const TAB_COLOR: u32 = 0x0040_3A3A;
const TEXT_COLOR: u32 = 0x00F0_ECEC;
const BUTTONS: [Button; 5] = [Button::Left, Button::Right, Button::Middle, Button::X1, Button::X2];

pub struct RemoteWindow {
    window: isize,
    stage: Arc<Mutex<Stage>>,
    has_bar: bool,
}

struct View {
    stage: Arc<Mutex<Stage>>,
    remote: RemoteView,
    events: Box<dyn Fn(RemoteEvent) + Send>,
    buffer: RefCell<Option<Buffer>>,
    is_shown: Cell<bool>,
    /// Which of `BUTTONS` are down, one bit each.
    pressed: Cell<u8>,
    monitor: Cell<u8>,
    /// First half of a character that takes two messages.
    half: Cell<Option<u16>>,
}

impl View {
    fn has_bar(&self) -> bool {
        self.remote.monitors > 1
    }

    fn input(&self, message: Message) {
        if self.remote.control {
            (self.events)(RemoteEvent::Input(message));
        }
    }
}

impl RemoteWindow {
    pub fn open(stage: Arc<Mutex<Stage>>, remote: RemoteView, events: Box<dyn Fn(RemoteEvent) + Send>) -> Result<Self> {
        let (sender, opened) = mpsc::channel();
        let view_stage = stage.clone();
        let has_bar = remote.monitors > 1;
        std::thread::spawn(move || {
            let view = View {
                stage: view_stage,
                remote,
                events,
                buffer: RefCell::new(None),
                is_shown: Cell::new(false),
                pressed: Cell::new(0),
                monitor: Cell::new(0),
                half: Cell::new(None),
            };
            unsafe { run(&view, sender) };
        });
        Ok(Self { window: opened.recv()??, stage, has_bar })
    }
}

impl Viewer for RemoteWindow {
    fn refresh(&self, areas: &[Rect]) {
        let window = self.window as HWND;
        if areas.is_empty() {
            unsafe { PostMessageW(window, WM_FIT, 0, 0) };
            return;
        }
        let area = unsafe { picture_area(window, self.has_bar) };
        let Some(placement) = self.stage.lock().unwrap().placement(area.right, area.bottom) else { return };
        for part in areas {
            unsafe { InvalidateRect(window, &to_rect(placement.in_window(*part)), 0) };
        }
    }
}

impl Drop for RemoteWindow {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE_REMOTE, 0, 0) };
    }
}

/// Opens the window and runs it until it is closed. `view` outlives it.
unsafe fn run(view: &View, opened: mpsc::Sender<Result<isize>>) {
    let module = GetModuleHandleW(null());
    let class = wide("ParaparRemote");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module,
        hIcon: LoadIconW(module, std::ptr::without_provenance(1)),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    // Fails harmlessly if it is registered already.
    RegisterClassW(&definition);
    // It appears with the first picture, whose size it needs.
    let window = CreateWindowExW(
        0,
        class.as_ptr(),
        wide(&view.remote.title).as_ptr(),
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        960,
        600,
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
        // Only text from programs such as Bengali keyboards needs translating;
        // other keys travel as they are.
        if message.wParam == usize::from(VK_PACKET) {
            TranslateMessage(&message);
        }
        DispatchMessageW(&message);
    }
}

unsafe fn scale(window: HWND, value: i32) -> i32 {
    value * GetDpiForWindow(window).max(96) as i32 / 96
}

/// The part of the window above the bar.
unsafe fn picture_area(window: HWND, has_bar: bool) -> Rect {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let bar = if has_bar { scale(window, BAR) } else { 0 };
    Rect { left: 0, top: 0, right: client.right, bottom: (client.bottom - bar).max(0) }
}

/// Where the button of each monitor is.
unsafe fn tabs(window: HWND, view: &View) -> Vec<Rect> {
    let picture = picture_area(window, true);
    let (width, gap) = (scale(window, TAB), scale(window, 7));
    let count = i32::from(view.remote.monitors);
    let start = (picture.right - count * (width + gap) + gap) / 2;
    (0..count)
        .map(|number| {
            let left = start + number * (width + gap);
            Rect { left, top: picture.bottom + gap, right: left + width, bottom: picture.bottom + scale(window, BAR) - gap }
        })
        .collect()
}

/// Gives the window the size of the first picture, if there is room for it.
unsafe fn fit(window: HWND, view: &View) {
    let (width, height) = {
        let stage = view.stage.lock().unwrap();
        (f64::from(stage.picture.width), f64::from(stage.picture.height))
    };
    if width == 0.0 || height == 0.0 {
        return;
    }
    if !view.is_shown.replace(true) {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = from_rect(&info.rcWork);
        let bar = if view.has_bar() { scale(window, BAR) } else { 0 };
        let mut frame = RECT { left: 0, top: 0, right: 0, bottom: bar };
        AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, 0, 0, GetDpiForWindow(window).max(96));
        let frame = from_rect(&frame);
        let room = (f64::from(work.width()) * 0.9, f64::from(work.height()) * 0.9);
        let room = (room.0 - f64::from(frame.width()), room.1 - f64::from(frame.height()));
        let factor = (room.0 / width).min(room.1 / height).min(1.0);
        let size = ((width * factor) as i32 + frame.width(), (height * factor) as i32 + frame.height());
        let left = work.left + (work.width() - size.0) / 2;
        let top = work.top + (work.height() - size.1) / 2;
        SetWindowPos(window, null_mut(), left, top, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
    }
    InvalidateRect(window, null(), 0);
}

fn position(l: LPARAM) -> Point {
    Point { x: i32::from(l as i16), y: i32::from((l >> 16) as i16) }
}

/// The number of the button in `BUTTONS`, and whether it goes down.
fn pressed_button(message: u32, w: WPARAM) -> Option<(usize, bool)> {
    let extra = if (w >> 16) as u16 == XBUTTON1 { 3 } else { 4 };
    Some(match message {
        WM_LBUTTONDOWN => (0, true),
        WM_LBUTTONUP => (0, false),
        WM_RBUTTONDOWN => (1, true),
        WM_RBUTTONUP => (1, false),
        WM_MBUTTONDOWN => (2, true),
        WM_MBUTTONUP => (2, false),
        WM_XBUTTONDOWN => (extra, true),
        WM_XBUTTONUP => (extra, false),
        _ => return None,
    })
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let view = GetWindowLongPtrW(window, GWLP_USERDATA) as *const View;
    let Some(view) = view.as_ref() else { return DefWindowProcW(window, message, w, l) };
    if let Some((number, down)) = pressed_button(message, w) {
        press(window, view, number, down, position(l));
        return 0;
    }
    match message {
        WM_PAINT => paint(window, view),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(window, null(), 0);
        }
        WM_FIT => fit(window, view),
        WM_SETFOCUS => (view.events)(RemoteEvent::Focus(true)),
        WM_KILLFOCUS => (view.events)(RemoteEvent::Focus(false)),
        WM_SETCURSOR if (l & 0xFFFF) as u32 == HTCLIENT => {
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            ScreenToClient(window, &mut point);
            // The pointer of the other computer is part of the picture.
            let is_double = view.remote.control
                && is_in_picture(window, view, Point { x: point.x, y: point.y })
                && view.stage.lock().unwrap().pointer.is_some();
            SetCursor(if is_double { null_mut() } else { LoadCursorW(null_mut(), IDC_ARROW) });
            return 1;
        }
        WM_MOUSEMOVE => {
            let point = position(l);
            if view.pressed.get() != 0 || is_in_picture(window, view, point) {
                if let Some(point) = there(window, view, point) {
                    view.input(Message::Move(point));
                }
            }
        }
        // Another window takes over while a button is down.
        WM_CAPTURECHANGED => {
            let pressed = view.pressed.replace(0);
            for (number, button) in BUTTONS.into_iter().enumerate() {
                if pressed & 1 << number != 0 {
                    view.input(Message::Button { button, down: false });
                }
            }
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let Point { x, y } = position(l);
            let mut point = POINT { x, y };
            ScreenToClient(window, &mut point);
            if is_in_picture(window, view, Point { x: point.x, y: point.y }) {
                let distance = (w >> 16) as i16;
                let (dx, dy) = if message == WM_MOUSEWHEEL { (0, distance) } else { (distance, 0) };
                view.input(Message::Wheel { dx, dy });
            }
        }
        // Keys that the input hook sees do not get here. What is left comes
        // from other programs, or from the computer that controls this one.
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
            let key = Key { scan: (l >> 16) as u16 & 0xFF, extended: l >> 24 & 1 != 0, vk: w as u16 };
            if key.vk != VK_PACKET {
                (view.events)(RemoteEvent::Key { key, down });
            }
        }
        WM_CHAR | WM_SYSCHAR => typed(view, w as u16),
        // The window goes when the connection does.
        WM_CLOSE => (view.events)(RemoteEvent::Closed),
        WM_CLOSE_REMOTE => {
            DestroyWindow(window);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

unsafe fn press(window: HWND, view: &View, number: usize, down: bool, point: Point) {
    let bit = 1 << number;
    let button = BUTTONS[number];
    if !down {
        let pressed = view.pressed.get();
        if pressed & bit != 0 {
            view.pressed.set(pressed & !bit);
            view.input(Message::Button { button, down: false });
            if view.pressed.get() == 0 {
                ReleaseCapture();
            }
        }
        return;
    }
    if is_in_picture(window, view, point) {
        let Some(point) = there(window, view, point) else { return };
        SetCapture(window);
        view.pressed.set(view.pressed.get() | bit);
        view.input(Message::Move(point));
        view.input(Message::Button { button, down: true });
    } else if view.has_bar() && button == Button::Left {
        if let Some(number) = tabs(window, view).iter().position(|tab| tab.contains(point)) {
            view.monitor.set(number as u8);
            (view.events)(RemoteEvent::Monitor(number as u8));
            InvalidateRect(window, null(), 0);
        }
    }
}

unsafe fn is_in_picture(window: HWND, view: &View, point: Point) -> bool {
    let area = picture_area(window, view.has_bar());
    let stage = view.stage.lock().unwrap();
    let Some(placement) = stage.placement(area.right, area.bottom) else { return false };
    let Point { x, y } = placement.in_picture(point);
    area.contains(point) && (0..stage.picture.width as i32).contains(&x) && (0..stage.picture.height as i32).contains(&y)
}

/// The nearest point of the other computer's screen.
unsafe fn there(window: HWND, view: &View, point: Point) -> Option<Point> {
    let area = picture_area(window, view.has_bar());
    let stage = view.stage.lock().unwrap();
    let Point { x, y } = stage.placement(area.right, area.bottom)?.in_picture(point);
    let last = (stage.picture.width as i32 - 1, stage.picture.height as i32 - 1);
    Some(Point { x: x.clamp(0, last.0), y: y.clamp(0, last.1) })
}

fn typed(view: &View, unit: u16) {
    let units: Vec<u16> = view.half.take().into_iter().chain([unit]).collect();
    if (0xD800..0xDC00).contains(&unit) {
        view.half.set(Some(unit));
    } else if let Ok(text) = String::from_utf16(&units) {
        view.input(Message::Text(text));
    }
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
        let picture = picture_area(window, view.has_bar());
        let stage = view.stage.lock().unwrap();
        let pixels = buffer.pixels_mut();
        parts.iter().for_each(|part| stage.draw(pixels, picture.right, picture.bottom, *part));
        drop(stage);
        if part.bottom > picture.bottom {
            draw_bar(window, view, buffer.context);
        }
        let (width, height) = (part.width(), part.height());
        BitBlt(context, part.left, part.top, width, height, buffer.context, part.left, part.top, SRCCOPY);
    }
    EndPaint(window, &paint);
}

unsafe fn draw_bar(window: HWND, view: &View, context: HDC) {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let (fill, chosen) = (CreateSolidBrush(BAR_COLOR), CreateSolidBrush(TAB_COLOR));
    let font = CreateFontW(
        -scale(window, 14),
        0,
        0,
        0,
        FW_NORMAL as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        0,
        wide("Segoe UI").as_ptr(),
    );
    FillRect(context, &RECT { top: picture_area(window, true).bottom, ..client }, fill);
    let previous =
        [SelectObject(context, chosen), SelectObject(context, GetStockObject(NULL_PEN)), SelectObject(context, font)];
    SetBkMode(context, TRANSPARENT as i32);
    SetTextColor(context, TEXT_COLOR);
    for (number, tab) in tabs(window, view).into_iter().enumerate() {
        if number == usize::from(view.monitor.get()) {
            RoundRect(context, tab.left, tab.top, tab.right, tab.bottom, tab.height(), tab.height());
        }
        let label = wide(&format!("Screen {}", number + 1));
        DrawTextW(context, label.as_ptr(), -1, &mut to_rect(tab), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
    for object in previous {
        SelectObject(context, object);
    }
    for object in [fill, chosen, font] {
        DeleteObject(object);
    }
}
