//! The window that covers the main monitor while another computer uses it.
use super::*;
use crate::platform::Viewer;
use crate::stage::Stage;
use std::cell::{Cell, RefCell};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Instant;

const WM_CLOSE_VIEWER: u32 = WM_APP + 1;
const HINT_TIMER: usize = 1;
/// How long the hint and the pointer of this computer stay visible.
const HINT_TIME: Duration = Duration::from_secs(4);
const HINT: &str = "Another computer is using this screen.  Click here or press Esc to stop.";

/// The part of the window's state that other threads need.
pub struct ScreenViewer {
    window: isize,
    stage: Arc<Mutex<Stage>>,
}

struct View {
    stage: Arc<Mutex<Stage>>,
    closed: Box<dyn Fn() + Send>,
    buffer: RefCell<Option<Buffer>>,
    hint_until: Cell<Option<Instant>>,
    pointer: Cell<Point>,
}

/// A picture in memory that both we and Windows can draw into.
pub struct Buffer {
    pub context: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl Buffer {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        ensure!(width > 0 && height > 0, "the screen has no size");
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the first row is at the top.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let context = CreateCompatibleDC(null_mut());
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(context);
                bail!("not enough memory for the picture");
            }
            let previous = SelectObject(context, bitmap);
            Ok(Self { context, bitmap, previous, pixels: pixels.cast(), width, height })
        }
    }

    fn size(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    pub fn pixels(&self) -> &[u8] {
        // SAFETY: the bitmap has this size and lives as long as `self`.
        // GdiFlush waits until Windows has finished drawing into it.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.pixels, self.size())
        }
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `self` is borrowed exclusively.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, self.size())
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.context, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.context);
        }
    }
}

impl ScreenViewer {
    pub fn open(stage: Arc<Mutex<Stage>>, closed: Box<dyn Fn() + Send>) -> Result<Self> {
        let (sender, opened) = mpsc::channel();
        let view_stage = stage.clone();
        std::thread::spawn(move || unsafe {
            let view = View {
                stage: view_stage,
                closed,
                buffer: RefCell::new(None),
                hint_until: Cell::new(None),
                pointer: Cell::new(Point { x: 0, y: 0 }),
            };
            // Another computer's desktop has to stay visible without input here.
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
            run(&view, sender);
            SetThreadExecutionState(ES_CONTINUOUS);
        });
        let window = opened.recv()??;
        Ok(Self { window, stage })
    }
}

impl Viewer for ScreenViewer {
    fn refresh(&self, areas: &[Rect]) {
        let window = self.window as HWND;
        unsafe {
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(window, &mut client);
            let placement = self.stage.lock().unwrap().placement(client.right, client.bottom);
            let Some(placement) = placement.filter(|_| !areas.is_empty()) else {
                InvalidateRect(window, null(), 0);
                return;
            };
            for area in areas {
                InvalidateRect(window, &to_rect(placement.in_window(*area)), 0);
            }
        }
    }
}

impl Drop for ScreenViewer {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE_VIEWER, 0, 0) };
    }
}

pub fn to_rect(area: Rect) -> RECT {
    RECT { left: area.left, top: area.top, right: area.right, bottom: area.bottom }
}

/// Opens the window and runs it until it is closed. `view` outlives it.
unsafe fn run(view: &View, opened: mpsc::Sender<Result<isize>>) {
    let module = GetModuleHandleW(null());
    let class = wide("ParaparViewer");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module,
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    // Fails harmlessly if it is registered already.
    RegisterClassW(&definition);
    let window = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide(APP_NAME).as_ptr(),
        WS_POPUP,
        0,
        0,
        GetSystemMetrics(SM_CXSCREEN),
        GetSystemMetrics(SM_CYSCREEN),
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
    let mut pointer = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pointer);
    view.pointer.set(Point { x: pointer.x, y: pointer.y });
    show_hint(window, view);
    ShowWindow(window, SW_SHOW);
    SetForegroundWindow(window);
    let _ = opened.send(Ok(window as isize));

    let mut message: MSG = std::mem::zeroed();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

unsafe fn show_hint(window: HWND, view: &View) {
    let was_hidden = view.hint_until.replace(Some(Instant::now() + HINT_TIME)).is_none();
    if was_hidden {
        SetTimer(window, HINT_TIMER, 500, None);
        InvalidateRect(window, &hint_area(window), 0);
        SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
    }
}

unsafe fn hint_area(window: HWND) -> RECT {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let scale = |v: i32| v * GetDpiForWindow(window).max(96) as i32 / 96;
    let (width, top) = (scale(560).min(client.right), scale(20));
    let left = (client.right - width) / 2;
    RECT { left, top, right: left + width, bottom: top + scale(44) }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let view = GetWindowLongPtrW(window, GWLP_USERDATA) as *const View;
    let Some(view) = view.as_ref() else { return DefWindowProcW(window, message, w, l) };
    match message {
        WM_PAINT => paint(window, view),
        WM_ERASEBKGND => return 1,
        WM_DISPLAYCHANGE => {
            let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            SetWindowPos(window, HWND_TOPMOST, 0, 0, width, height, SWP_NOACTIVATE);
            InvalidateRect(window, null(), 0);
        }
        WM_SETCURSOR => {
            let is_visible = view.hint_until.get().is_some();
            SetCursor(if is_visible { LoadCursorW(null_mut(), IDC_ARROW) } else { null_mut() });
            return 1;
        }
        WM_MOUSEMOVE => {
            // Also sent when only the window below the pointer changed.
            let mut pointer = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pointer);
            let pointer = Point { x: pointer.x, y: pointer.y };
            if view.pointer.replace(pointer) != pointer {
                show_hint(window, view);
            }
        }
        WM_TIMER => {
            if view.hint_until.get().is_some_and(|until| Instant::now() >= until) {
                KillTimer(window, HINT_TIMER);
                view.hint_until.set(None);
                InvalidateRect(window, &hint_area(window), 0);
                SetCursor(null_mut());
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = (i32::from(l as i16), i32::from((l >> 16) as i16));
            if view.hint_until.get().is_some() && from_rect(&hint_area(window)).contains(Point { x, y }) {
                (view.closed)();
            }
        }
        WM_KEYDOWN if w == usize::from(VK_ESCAPE) => (view.closed)(),
        // Alt+F4 and the like. The window goes when the connection does.
        WM_CLOSE => (view.closed)(),
        WM_CLOSE_VIEWER => {
            DestroyWindow(window);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

/// The parts of the window that `BeginPaint` asks for. The area that contains
/// them all can be much larger, for example when the pointer and the text far
/// away from it change together.
///
/// Reading them before `BeginPaint` would miss what changes in between.
pub unsafe fn parts_to_paint(window: HWND, paint: &PAINTSTRUCT) -> Vec<Rect> {
    let region = CreateRectRgn(0, 0, 0, 0);
    if GetRandomRgn(paint.hdc, region, SYSRGN as i32) == 1 {
        // It is in the coordinates of the screen.
        let mut corner = POINT { x: 0, y: 0 };
        ScreenToClient(window, &mut corner);
        OffsetRgn(region, corner.x, corner.y);
    }
    let size = GetRegionData(region, 0, null_mut()) as usize;
    // Rectangles hold 32-bit numbers, so the memory has to fit those.
    let mut data = vec![0u32; size.div_ceil(4)];
    let is_read = size > 0 && GetRegionData(region, size as u32, data.as_mut_ptr().cast()) != 0;
    DeleteObject(region);
    if !is_read {
        return vec![from_rect(&paint.rcPaint)];
    }
    // SAFETY: the header is followed by this number of rectangles.
    let header = &*data.as_ptr().cast::<RGNDATAHEADER>();
    let first = data.as_ptr().cast::<u8>().add(header.dwSize as usize).cast::<RECT>();
    std::slice::from_raw_parts(first, header.nCount as usize).iter().map(from_rect).collect()
}

unsafe fn paint(window: HWND, view: &View) {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(window, &mut client);
    let mut paint: PAINTSTRUCT = std::mem::zeroed();
    let context = BeginPaint(window, &mut paint);
    let mut parts = parts_to_paint(window, &paint);
    let mut buffer = view.buffer.borrow_mut();
    if buffer.as_ref().is_none_or(|b| (b.width, b.height) != (client.right, client.bottom)) {
        *buffer = Buffer::new(client.right, client.bottom).ok();
    }
    if let Some(buffer) = buffer.as_mut() {
        let hint = view.hint_until.get().map(|_| hint_area(window));
        // Its text is smoothed into what is below, so both are drawn anew.
        parts.extend(hint.as_ref().map(from_rect));
        let (width, height) = (buffer.width, buffer.height);
        let stage = view.stage.lock().unwrap();
        let pixels = buffer.pixels_mut();
        parts.iter().for_each(|part| stage.draw(pixels, width, height, *part));
        drop(stage);
        if let Some(hint) = hint {
            draw_hint(buffer.context, hint, GetDpiForWindow(window).max(96) as i32);
        }
        let part = from_rect(&paint.rcPaint);
        BitBlt(
            context,
            part.left,
            part.top,
            part.width(),
            part.height(),
            buffer.context,
            part.left,
            part.top,
            SRCCOPY,
        );
    }
    EndPaint(window, &paint);
}

unsafe fn draw_hint(context: HDC, area: RECT, dpi: i32) {
    let fill = CreateSolidBrush(0x0024_2020);
    let line = CreatePen(PS_SOLID, 1, 0x0058_5050);
    let font = CreateFontW(
        -15 * dpi / 96,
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
    let previous = [SelectObject(context, fill), SelectObject(context, line), SelectObject(context, font)];
    let round = area.bottom - area.top;
    RoundRect(context, area.left, area.top, area.right, area.bottom, round, round);
    SetBkMode(context, TRANSPARENT as i32);
    SetTextColor(context, 0x00FF_FFFF);
    let mut text_area = area;
    DrawTextW(context, wide(HINT).as_ptr(), -1, &mut text_area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    for object in previous {
        SelectObject(context, object);
    }
    for object in [fill, line, font] {
        DeleteObject(object);
    }
}
