//! Small pictures of windows, as BMP files.

use std::mem::size_of;

use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    Graphics::Gdi::{
        BI_BITFIELDS, BITMAPINFO, BITMAPV4HEADER, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, GetDC, HALFTONE, HBITMAP, HDC, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
    },
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    UI::WindowsAndMessaging::{
        DI_NORMAL, DrawIconEx, GCLP_HICON, GetClassLongPtrW, GetSystemMetrics, GetWindowRect, HICON, ICON_BIG, IsHungAppWindow, IsIconic,
        PW_RENDERFULLCONTENT, SM_CXSCREEN, SM_CYSCREEN, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETICON,
    },
};

/// The biggest a preview gets.
const WIDTH: i32 = 400;
const HEIGHT: i32 = 225;
const ICON: i32 = 32;

/// Something to draw on, and its pixels.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    pixels: *mut u8,
    size: (i32, i32),
}

impl Canvas {
    fn new(size: (i32, i32)) -> Option<Self> {
        let mut pixels = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let header = header(size);
            let Ok(bitmap) = CreateDIBSection(Some(dc), (&raw const header).cast::<BITMAPINFO>(), DIB_RGB_COLORS, &mut pixels, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, pixels: pixels.cast(), size })
        }
    }

    /// `solid` is for what was drawn without saying how see-through it is.
    fn file(&self, solid: bool) -> Vec<u8> {
        let length = (self.size.0 * self.size.1 * 4) as usize;
        let header = header(self.size);
        let start = 14 + size_of::<BITMAPV4HEADER>();
        let mut file = Vec::with_capacity(start + length);
        file.extend(b"BM");
        file.extend(((start + length) as u32).to_le_bytes());
        file.extend([0; 4]);
        file.extend((start as u32).to_le_bytes());
        unsafe {
            let _ = GdiFlush();
            file.extend(std::slice::from_raw_parts((&raw const header).cast::<u8>(), size_of::<BITMAPV4HEADER>()));
            file.extend(std::slice::from_raw_parts(self.pixels, length));
        }
        let pixels = file[start..].as_chunks_mut::<4>().0;
        if solid || pixels.iter().all(|p| p[3] == 0) {
            // Old icons don't say it either.
            pixels.iter_mut().for_each(|p| p[3] = if solid || p[..3] != [0; 3] { 255 } else { 0 });
        }
        file
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

fn header((width, height): (i32, i32)) -> BITMAPV4HEADER {
    BITMAPV4HEADER {
        bV4Size: size_of::<BITMAPV4HEADER>() as u32,
        bV4Width: width,
        // Rows go from the top down.
        bV4Height: -height,
        bV4Planes: 1,
        bV4BitCount: 32,
        bV4V4Compression: BI_BITFIELDS,
        bV4RedMask: 0x00ff_0000,
        bV4GreenMask: 0x0000_ff00,
        bV4BlueMask: 0x0000_00ff,
        bV4AlphaMask: 0xff00_0000,
        // "sRGB"
        bV4CSType: 0x7352_4742,
        ..Default::default()
    }
}

/// Draws something this big, as small as a preview.
fn smaller((width, height): (i32, i32), draw: impl FnOnce(HDC) -> bool) -> Option<Vec<u8>> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let scale = (f64::from(WIDTH) / f64::from(width)).min(f64::from(HEIGHT) / f64::from(height)).min(1.0);
    let size = ((f64::from(width) * scale) as i32, (f64::from(height) * scale) as i32);
    let canvas = Canvas::new((size.0.max(1), size.1.max(1)))?;
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(dc, bitmap.into());
        let drawn = draw(dc);
        SetStretchBltMode(canvas.dc, HALFTONE);
        let copied = StretchBlt(canvas.dc, 0, 0, canvas.size.0, canvas.size.1, Some(dc), 0, 0, width, height, SRCCOPY).as_bool();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        (drawn && copied).then(|| canvas.file(true))
    }
}

/// What's in a window, also when others cover it. None for one that's minimized or doesn't answer.
pub fn preview(window: isize) -> Option<Vec<u8>> {
    let window = HWND(window as _);
    let mut area = RECT::default();
    unsafe {
        if IsIconic(window).as_bool() || IsHungAppWindow(window).as_bool() || GetWindowRect(window, &mut area).is_err() {
            return None;
        }
        smaller((area.right - area.left, area.bottom - area.top), |dc| {
            PrintWindow(window, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool()
        })
    }
}

/// The main screen.
pub fn screen() -> Option<Vec<u8>> {
    unsafe {
        let size = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        smaller(size, |dc| {
            let screen = GetDC(None);
            let drawn = StretchBlt(dc, 0, 0, size.0, size.1, Some(screen), 0, 0, size.0, size.1, SRCCOPY).as_bool();
            ReleaseDC(None, screen);
            drawn
        })
    }
}

pub fn icon(window: isize) -> Option<Vec<u8>> {
    let window = HWND(window as _);
    unsafe {
        let mut found = 0;
        SendMessageTimeoutW(window, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut found));
        if found == 0 {
            found = GetClassLongPtrW(window, GCLP_HICON);
        }
        if found == 0 {
            return None;
        }
        let canvas = Canvas::new((ICON, ICON))?;
        DrawIconEx(canvas.dc, 0, 0, HICON(found as _), ICON, ICON, 0, None, DI_NORMAL).ok()?;
        Some(canvas.file(false))
    }
}
