//! The sign above all windows, for example while someone else sees this computer.
use super::*;
use std::cell::Cell;
use std::sync::mpsc;

const WM_CLOSE_SIGN: u32 = WM_APP + 1;
const TIMER: usize = 1;
/// At 96 DPI.
const HEIGHT: i32 = 40;
const BUTTON: i32 = 64;
const MARGIN: i32 = 6;
const FILL: u32 = 0x0024_2020;
const BUTTON_FILL: u32 = 0x00FF_FFFF;
const DOT: u32 = 0x006E_C84A;

pub struct Sign {
    window: isize,
}

struct View {
    text: Vec<u16>,
    button: Vec<u16>,
    stop: Box<dyn Fn() + Send>,
    font: HFONT,
    is_pressed: Cell<bool>,
}

impl Sign {
    pub fn open(text: &str, button: &str, stop: Box<dyn Fn() + Send>) -> Result<Self> {
        let (sender, opened) = mpsc::channel();
        let (text, button) = (wide(text), wide(button));
        std::thread::spawn(move || unsafe {
            // The screen must not switch off while someone works on it from afar.
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
            let font = create_font(GetDpiForSystem().max(96) as i32);
            let view = View { text, button, stop, font, is_pressed: Cell::new(false) };
            run(&view, sender);
            DeleteObject(font);
            SetThreadExecutionState(ES_CONTINUOUS);
        });
        Ok(Self { window: opened.recv()?? })
    }
}

impl Notice for Sign {}

impl Drop for Sign {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE_SIGN, 0, 0) };
    }
}

unsafe fn create_font(dpi: i32) -> HFONT {
    CreateFontW(
        -15 * dpi / 96,
        0,
        0,
        0,
        FW_SEMIBOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        0,
        wide("Segoe UI").as_ptr(),
    )
}

/// Opens the window and runs it until it is closed. `view` outlives it.
unsafe fn run(view: &View, opened: mpsc::Sender<Result<isize>>) {
    let module = GetModuleHandleW(null());
    let class = wide("ParaparNotice");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    // Fails harmlessly if it is registered already.
    RegisterClassW(&definition);
    let window = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class.as_ptr(),
        wide(APP_NAME).as_ptr(),
        WS_POPUP,
        0,
        0,
        10,
        10,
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
    place(window, view);
    ShowWindow(window, SW_SHOWNOACTIVATE);
    // Other windows can get above it, although it is marked to stay on top.
    SetTimer(window, TIMER, 1000, None);
    let _ = opened.send(Ok(window as isize));

    let mut message: MSG = std::mem::zeroed();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}

/// One scale for the font and the rest, whatever monitor it is moved to.
unsafe fn scale(value: i32) -> i32 {
    value * GetDpiForSystem().max(96) as i32 / 96
}

/// In the middle of the upper edge of the main monitor.
unsafe fn place(window: HWND, view: &View) {
    let context = GetDC(window);
    let previous = SelectObject(context, view.font);
    let mut text = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    DrawTextW(context, view.text.as_ptr(), -1, &mut text, DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX);
    SelectObject(context, previous);
    ReleaseDC(window, context);
    let screen = GetSystemMetrics(SM_CXSCREEN);
    let width = (text.right + scale(BUTTON + 3 * MARGIN + 44)).min(screen);
    let height = scale(HEIGHT);
    SetWindowPos(window, HWND_TOPMOST, (screen - width) / 2, scale(8), width, height, SWP_NOACTIVATE);
    // Windows owns the region from here on.
    SetWindowRgn(window, CreateRoundRectRgn(0, 0, width + 1, height + 1, height, height), 1);
}

unsafe fn button_area(window: HWND) -> RECT {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let margin = scale(MARGIN);
    let right = client.right - margin;
    RECT { left: right - scale(BUTTON), top: margin, right, bottom: client.bottom - margin }
}

fn position(l: LPARAM) -> Point {
    Point { x: i32::from(l as i16), y: i32::from((l >> 16) as i16) }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let view = GetWindowLongPtrW(window, GWLP_USERDATA) as *const View;
    let Some(view) = view.as_ref() else { return DefWindowProcW(window, message, w, l) };
    let is_on_button = |point| from_rect(&button_area(window)).contains(point);
    match message {
        WM_PAINT => paint(window, view),
        WM_ERASEBKGND => return 1,
        WM_DISPLAYCHANGE => place(window, view),
        WM_TIMER => {
            SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        // Everything but the button moves the sign out of the way.
        WM_NCHITTEST => {
            let Point { x, y } = position(l);
            let mut point = POINT { x, y };
            ScreenToClient(window, &mut point);
            let is_button = is_on_button(Point { x: point.x, y: point.y });
            return if is_button { HTCLIENT } else { HTCAPTION } as LRESULT;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => view.is_pressed.set(true),
        WM_LBUTTONUP => {
            if view.is_pressed.replace(false) && is_on_button(position(l)) {
                (view.stop)();
            }
        }
        // It stays for as long as the visit.
        WM_CLOSE => {}
        WM_CLOSE_SIGN => {
            DestroyWindow(window);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

unsafe fn paint(window: HWND, view: &View) {
    let mut paint: PAINTSTRUCT = std::mem::zeroed();
    let context = BeginPaint(window, &mut paint);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let button = button_area(window);
    let brushes = [FILL, BUTTON_FILL, DOT].map(|color| CreateSolidBrush(color));
    FillRect(context, &client, brushes[0]);
    let previous = [SelectObject(context, view.font), SelectObject(context, GetStockObject(NULL_PEN))];
    let (middle, radius) = (client.bottom / 2, scale(5));
    let left = scale(18);
    let before = SelectObject(context, brushes[2]);
    Ellipse(context, left, middle - radius, left + 2 * radius, middle + radius);
    SelectObject(context, brushes[1]);
    let round = button.bottom - button.top;
    RoundRect(context, button.left, button.top, button.right, button.bottom, round, round);
    SetBkMode(context, TRANSPARENT as i32);
    let format = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    SetTextColor(context, 0x00FF_FFFF);
    let mut area = RECT { left: scale(38), right: button.left - scale(MARGIN), ..client };
    DrawTextW(context, view.text.as_ptr(), -1, &mut area, format);
    SetTextColor(context, FILL);
    let mut area = button;
    DrawTextW(context, view.button.as_ptr(), -1, &mut area, format | DT_CENTER);
    SelectObject(context, before);
    for object in previous {
        SelectObject(context, object);
    }
    for brush in brushes {
        DeleteObject(brush);
    }
    EndPaint(window, &paint);
}
