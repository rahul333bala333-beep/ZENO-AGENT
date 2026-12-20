//! OCR of one approved window with the built-in Windows.Media.Ocr engine.
//! The window's own pixels are rendered with PrintWindow into memory, read
//! once and dropped; nothing is written to disk or logged.

use super::AdapterError;
use std::time::Duration;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, IsIconic};

const PW_RENDERFULLCONTENT: u32 = 2;

fn capture(h: HWND) -> Result<(Vec<u8>, i32, i32), AdapterError> {
    unsafe {
        if IsIconic(h).as_bool() {
            return Err(AdapterError::Other("the window is minimized; restore it first".into()));
        }
        let mut r = RECT::default();
        GetClientRect(h, &mut r).map_err(|e| AdapterError::Other(e.to_string()))?;
        let (w, hgt) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || hgt <= 0 {
            return Err(AdapterError::Other("the window has no visible area".into()));
        }
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -hgt, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| AdapterError::Other(e.to_string()))?;
        let old = SelectObject(mem, bmp.into());
        let ok = PrintWindow(h, mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT | 1)).as_bool(); // client area, full content
        let len = (w * hgt * 4) as usize;
        let data = if ok && !bits.is_null() { std::slice::from_raw_parts(bits as *const u8, len).to_vec() } else { vec![] };
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if data.is_empty() {
            return Err(AdapterError::Other("Windows did not render the window for capture (it may be protected)".into()));
        }
        Ok((data, w, hgt))
    }
}

pub fn ocr_window(h: HWND) -> Result<String, AdapterError> {
    let (mut px, w, hgt) = capture(h)?;
    // DIB alpha is undefined; make it opaque.
    for a in px.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    let all_black = px.chunks(4).all(|p| p[0] < 4 && p[1] < 4 && p[2] < 4);
    if all_black {
        return Err(AdapterError::Other("the capture is blank (protected content or a GPU surface); nothing was read".into()));
    }
    let wr = |e: windows::core::Error| AdapterError::Other(format!("OCR: {}", e.message()));
    let writer = DataWriter::new().map_err(wr)?;
    writer.WriteBytes(&px).map_err(wr)?;
    let buf = writer.DetachBuffer().map_err(wr)?;
    drop(px);
    let bmp = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buf, BitmapPixelFormat::Bgra8, w, hgt, BitmapAlphaMode::Premultiplied).map_err(wr)?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| AdapterError::Other("no OCR language pack is installed".into()))?;
    let result = engine.RecognizeAsync(&bmp).and_then(|op| op.get()).map_err(wr)?;
    std::thread::sleep(Duration::from_millis(1));
    let mut lines = Vec::new();
    for l in result.Lines().map_err(wr)? {
        if let Ok(t) = l.Text() {
            lines.push(t.to_string());
        }
    }
    Ok(lines.join("\n"))
}
