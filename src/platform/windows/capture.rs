//! Reads what a monitor shows, together with the pointer.
use super::monitor::{self, ExtraMonitor};
use super::viewer::Buffer;
use super::*;
use crate::platform::Capture;
use crate::protocol::PointerShape;
use std::time::Instant;
use ::windows::core::Interface;
use ::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use ::windows::Win32::Graphics::Direct3D11::*;
use ::windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED};
use ::windows::Win32::Graphics::Dxgi::*;

/// Reading the screen without the graphics card is slow, so do it less often.
const SLOW_INTERVAL: Duration = Duration::from_millis(33);
const CHECK_INTERVAL: Duration = Duration::from_millis(500);
/// The screen is unavailable for a moment when its mode changes.
const MISSING_TIMEOUT: Duration = Duration::from_secs(5);

pub struct ScreenCapture {
    device: String,
    area: Rect,
    /// Of the last image. The monitor may have changed since.
    size: (u32, u32),
    checked: Instant,
    missing_since: Option<Instant>,
    source: Source,
    cursor: HCURSOR,
    hotspot: Point,
    /// Removes the monitor again. Fields are dropped in order, so the capture
    /// has ended by then.
    _extra: Option<ExtraMonitor>,
}

enum Source {
    Duplication(Duplication),
    /// Access was lost, which happens during UAC prompts and mode changes.
    Lost,
    /// The slower way, for systems without desktop duplication.
    Copy { buffer: Option<Buffer>, copied: Instant },
}

impl ScreenCapture {
    pub fn new(device: String, extra: Option<ExtraMonitor>) -> Result<Self> {
        let Some(area) = monitor::area(&device) else { bail!("the monitor is not available") };
        let source = Duplication::new(&device).map_or_else(
            |_| Source::Copy { buffer: None, copied: Instant::now() - SLOW_INTERVAL },
            Source::Duplication,
        );
        let (checked, hotspot) = (Instant::now(), Point { x: 0, y: 0 });
        let size = (area.width() as u32, area.height() as u32);
        Ok(Self { device, area, size, checked, missing_since: None, source, cursor: null_mut(), hotspot, _extra: extra })
    }

    /// Follows changes of the size and position. Returns false while the
    /// monitor is missing.
    fn check(&mut self) -> Result<bool> {
        if self.missing_since.is_none() && self.checked.elapsed() < CHECK_INTERVAL {
            return Ok(true);
        }
        self.checked = Instant::now();
        match monitor::area(&self.device) {
            Some(area) => {
                self.area = area;
                self.missing_since = None;
                Ok(true)
            }
            None => {
                let since = *self.missing_since.get_or_insert_with(Instant::now);
                ensure!(since.elapsed() < MISSING_TIMEOUT, "the monitor was disconnected");
                Ok(false)
            }
        }
    }
}

impl Capture for ScreenCapture {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn next(&mut self, wait: Duration, image: &mut Vec<u8>) -> Result<bool> {
        if !self.check()? {
            std::thread::sleep(wait);
            return Ok(false);
        }
        match &mut self.source {
            Source::Duplication(duplication) => match duplication.next(wait, image) {
                Ok(is_changed) => {
                    if is_changed {
                        self.size = duplication.size;
                    }
                    Ok(is_changed)
                }
                Err(_) => {
                    self.source = Source::Lost;
                    Ok(false)
                }
            },
            Source::Lost => {
                match Duplication::new(&self.device) {
                    Ok(duplication) => self.source = Source::Duplication(duplication),
                    Err(_) => std::thread::sleep(wait.max(Duration::from_millis(100))),
                }
                Ok(false)
            }
            Source::Copy { buffer, copied } => {
                if copied.elapsed() < SLOW_INTERVAL {
                    std::thread::sleep(wait);
                    return Ok(false);
                }
                *copied = Instant::now();
                let (width, height) = (self.area.width(), self.area.height());
                if buffer.as_ref().is_none_or(|b| (b.width, b.height) != (width, height)) {
                    *buffer = Some(Buffer::new(width, height)?);
                }
                let Some(buffer) = buffer else { return Ok(false) };
                let is_copied = unsafe {
                    let desktop = GetDC(null_mut());
                    let (left, top) = (self.area.left, self.area.top);
                    let is_copied = BitBlt(buffer.context, 0, 0, width, height, desktop, left, top, SRCCOPY);
                    ReleaseDC(null_mut(), desktop);
                    is_copied != 0
                };
                // Not possible while Windows shows its own secure screens.
                if is_copied {
                    image.clear();
                    image.extend_from_slice(buffer.pixels());
                    self.size = (width as u32, height as u32);
                }
                Ok(is_copied)
            }
        }
    }

    fn pointer(&mut self) -> Option<Point> {
        if matches!(&self.source, Source::Duplication(duplication) if !duplication.is_pointer_separate) {
            return None;
        }
        let info = cursor_info()?;
        let position = Point { x: info.ptScreenPos.x, y: info.ptScreenPos.y };
        self.area.contains(position).then(|| Point {
            x: position.x - self.area.left - self.hotspot.x,
            y: position.y - self.area.top - self.hotspot.y,
        })
    }

    fn pointer_shape(&mut self) -> Option<PointerShape> {
        let info = cursor_info()?;
        if info.hCursor == self.cursor {
            return None;
        }
        let (shape, hotspot) = unsafe { read_cursor(info.hCursor) }.ok()?;
        self.cursor = info.hCursor;
        self.hotspot = hotspot;
        Some(shape)
    }
}

/// None while the pointer is hidden.
fn cursor_info() -> Option<CURSORINFO> {
    unsafe {
        let mut info: CURSORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        (GetCursorInfo(&mut info) != 0 && info.flags == CURSOR_SHOWING && !info.hCursor.is_null()).then_some(info)
    }
}

/// Draws a pointer on black and on white; the difference is its opacity.
unsafe fn read_cursor(cursor: HCURSOR) -> Result<(PointerShape, Point)> {
    let mut info: ICONINFO = std::mem::zeroed();
    ensure!(GetIconInfo(cursor, &mut info) != 0, "the pointer cannot be read");
    let mut bitmap: BITMAP = std::mem::zeroed();
    GetObjectW(info.hbmMask, std::mem::size_of::<BITMAP>() as i32, (&mut bitmap as *mut BITMAP).cast());
    let is_monochrome = info.hbmColor.is_null();
    DeleteObject(info.hbmMask);
    if !is_monochrome {
        DeleteObject(info.hbmColor);
    }
    // Without a colour bitmap, the mask holds two pictures above each other.
    let (width, height) = (bitmap.bmWidth, if is_monochrome { bitmap.bmHeight / 2 } else { bitmap.bmHeight });
    let draw = |background: u8| -> Result<Buffer> {
        let mut buffer = Buffer::new(width, height)?;
        buffer.pixels_mut().fill(background);
        DrawIconEx(buffer.context, 0, 0, cursor, width, height, 0, null_mut(), DI_NORMAL);
        Ok(buffer)
    };
    let (black, white) = (draw(0)?, draw(255)?);
    let (on_black, on_white) = (black.pixels().as_chunks().0, white.pixels().as_chunks().0);
    let pixels = on_black.iter().zip(on_white);
    let pixels = pixels.flat_map(|(on_black, on_white)| pointer_pixel(on_black, on_white)).collect();
    let shape = PointerShape { width: u16::try_from(width)?, height: u16::try_from(height)?, pixels };
    Ok((shape, Point { x: info.xHotspot as i32, y: info.yHotspot as i32 }))
}

fn pointer_pixel(on_black: &[u8; 4], on_white: &[u8; 4]) -> [u8; 4] {
    // Text pointers invert what is below them, which the receiver cannot
    // repeat. Grey is visible on light and dark backgrounds.
    if on_black[1] > on_white[1] {
        return [110, 110, 110, 255];
    }
    [on_black[0], on_black[1], on_black[2], 255 - (on_white[1] - on_black[1])]
}

/// The desktop as the graphics card composes it, without the pointer.
struct Duplication {
    duplication: IDXGIOutputDuplication,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    copy: Option<ID3D11Texture2D>,
    size: (u32, u32),
    /// False if the pointer is elsewhere, or already part of the image.
    is_pointer_separate: bool,
}

impl Duplication {
    fn new(name: &str) -> Result<Self> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            for adapter in (0..).map_while(|index| factory.EnumAdapters1(index).ok()) {
                for output in (0..).map_while(|index| adapter.EnumOutputs(index).ok()) {
                    let description = output.GetDesc()?;
                    if from_wide(&description.DeviceName) != name {
                        continue;
                    }
                    // The image would have to be turned; the other way does that.
                    let rotation = description.Rotation;
                    ensure!(
                        rotation == DXGI_MODE_ROTATION_IDENTITY || rotation == DXGI_MODE_ROTATION_UNSPECIFIED,
                        "the monitor is rotated"
                    );
                    return Self::of_output(&adapter.cast()?, &output.cast()?);
                }
            }
        }
        bail!("the monitor was not found")
    }

    unsafe fn of_output(adapter: &IDXGIAdapter, output: &IDXGIOutput1) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (Some(device), Some(context)) = (device, context) else { bail!("no graphics device") };
        let duplication = output.DuplicateOutput(&device)?;
        Ok(Self { duplication, device, context, copy: None, size: (0, 0), is_pointer_separate: true })
    }

    /// Fails when the duplication has to be created again.
    fn next(&mut self, wait: Duration, image: &mut Vec<u8>) -> Result<bool> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            match self.duplication.AcquireNextFrame(wait.as_millis() as u32, &mut info, &mut resource) {
                Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                result => result?,
            }
            if info.LastMouseUpdateTime != 0 {
                self.is_pointer_separate = info.PointerPosition.Visible.as_bool();
            }
            // Zero means that only the pointer moved.
            let is_changed = info.LastPresentTime != 0 || self.copy.is_none();
            let result = match resource {
                Some(resource) if is_changed => self.read(&resource, image).map(|()| true),
                _ => Ok(false),
            };
            self.duplication.ReleaseFrame()?;
            result
        }
    }

    unsafe fn read(&mut self, resource: &IDXGIResource, image: &mut Vec<u8>) -> Result<()> {
        let texture: ID3D11Texture2D = resource.cast()?;
        let mut description = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut description);
        ensure!(description.Format == DXGI_FORMAT_B8G8R8A8_UNORM, "unknown picture format");
        let size = (description.Width, description.Height);
        if self.copy.is_none() || self.size != size {
            let readable = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: Default::default(),
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as _,
                MiscFlags: Default::default(),
                MipLevels: 1,
                ArraySize: 1,
                ..description
            };
            self.device.CreateTexture2D(&readable, None, Some(&mut self.copy))?;
            self.size = size;
        }
        let Some(copy) = &self.copy else { bail!("no memory for the picture") };
        self.context.CopyResource(copy, &texture);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        self.context.Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let row = size.0 as usize * 4;
        image.clear();
        for y in 0..size.1 as usize {
            // SAFETY: the mapped texture has `RowPitch` bytes per row.
            let line = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
            image.extend_from_slice(std::slice::from_raw_parts(line, row));
        }
        self.context.Unmap(copy, 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_pixels_keep_colour_and_opacity() {
        assert_eq!(pointer_pixel(&[0, 0, 0, 0], &[255, 255, 255, 0]), [0, 0, 0, 0]);
        assert_eq!(pointer_pixel(&[9, 8, 7, 0], &[9, 8, 7, 0]), [9, 8, 7, 255]);
        assert_eq!(pointer_pixel(&[50, 50, 50, 0], &[178, 178, 178, 0]), [50, 50, 50, 127]);
        assert_eq!(pointer_pixel(&[255, 255, 255, 0], &[0, 0, 0, 0])[3], 255);
    }
}
