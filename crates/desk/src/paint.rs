//! Draws the picture and the icons. Plain GDI: nothing moves here, and it costs no graphics memory.
use crate::art::Art;
use crate::desk::{Desk, Screen};
use smooth_platform::wallpaper::{self, Picture};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

/// A bitmap of 32 bits per pixel, first row on top, and its memory.
unsafe fn bitmap(w: i32, h: i32) -> Result<(HBITMAP, *mut u8)> {
    unsafe {
        let i = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(None, &i, DIB_RGB_COLORS, &mut bits, None, 0)?;
        Ok((b, bits as _))
    }
}

/// The picture for a part of the desktop, in just the size it is needed, filling it like Explorer does.
/// The large original is never in memory as a whole.
pub fn wallpaper(r: RECT) -> Screen {
    let plain = |rgb: u32| Screen { r, picture: None, colour: COLORREF(rgb) };
    match wallpaper::current(r.left, r.top) {
        Picture::Colour(r, g, b) => plain(u32::from_le_bytes([r, g, b, 0])),
        Picture::File(f) => match unsafe { load(&f, r.right - r.left, r.bottom - r.top) } {
            Ok(b) => Screen { r, picture: Some(b), colour: COLORREF(0) },
            Err(_) => plain(0),
        },
    }
}
unsafe fn load(path: &str, w: i32, h: i32) -> Result<HBITMAP> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut iw, mut ih) = (0, 0);
        frame.GetSize(&mut iw, &mut ih)?;
        let k = (w as f64 / iw as f64).max(h as f64 / ih as f64);
        let (sw, sh) = (((iw as f64 * k).round() as i32).max(w), ((ih as f64 * k).round() as i32).max(h));
        let small = f.CreateBitmapScaler()?;
        small.Initialize(&frame, sw as u32, sh as u32, WICBitmapInterpolationModeFant)?;
        let right = f.CreateFormatConverter()?;
        right.Initialize(&small, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (b, bits) = bitmap(w, h)?;
        let part = WICRect { X: (sw - w) / 2, Y: (sh - h) / 2, Width: w, Height: h };
        if let Err(e) = right.CopyPixels(&part, w as u32 * 4, std::slice::from_raw_parts_mut(bits, (w * h * 4) as usize)) {
            let _ = DeleteObject(b.into());
            return Err(e);
        }
        Ok(b)
    }
}

/// Shine a colour through a part of the screen.
unsafe fn tint(dc: HDC, r: RECT, rgb: [u8; 3], alpha: u8) {
    unsafe {
        let Ok((b, bits)) = bitmap(1, 1) else { return };
        std::ptr::copy_nonoverlapping([rgb[2], rgb[1], rgb[0], 255].as_ptr(), bits, 4);
        let from = CreateCompatibleDC(Some(dc));
        let old = SelectObject(from, b.into());
        let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: alpha, ..Default::default() };
        let _ = AlphaBlend(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, from, 0, 0, 1, 1, how);
        SelectObject(from, old);
        let _ = DeleteDC(from);
        let _ = DeleteObject(b.into());
    }
}

/// Behind an icon that is chosen or under the pointer.
fn highlight(a: &mut Art, r: RECT, alpha: f32, round: f32) {
    a.round(r, round, 0xFFFFFF, alpha);
    a.edge(r, round, 0xFFFFFF, alpha);
}

pub fn paint(d: &Desk) {
    unsafe {
        let mut p = PAINTSTRUCT::default();
        let screen = BeginPaint(d.win, &mut p);
        let r = p.rcPaint;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w > 0 && h > 0 {
            // Put together out of sight, only as large as what has changed.
            if let Ok(mut a) = Art::new(w, h) {
                all(d, &mut a, r);
                let _ = BitBlt(screen, r.left, r.top, w, h, Some(a.dc()), 0, 0, SRCCOPY);
            }
        }
        let _ = EndPaint(d.win, &p);
    }
}
/// Draw the part `dirty` of the desktop, which is all of `a`.
unsafe fn all(d: &Desk, a: &mut Art, dirty: RECT) {
    unsafe {
        let dc = a.dc();
        let moved = |r: RECT| RECT { left: r.left - dirty.left, top: r.top - dirty.top, right: r.right - dirty.left, bottom: r.bottom - dirty.top };
        let mut both = RECT::default();
        for s in &d.screens {
            if !IntersectRect(&mut both, &s.r, &dirty).as_bool() {
                continue;
            }
            if let Some(b) = s.picture {
                let from = CreateCompatibleDC(Some(dc));
                let old = SelectObject(from, b.into());
                let _ = BitBlt(dc, both.left - dirty.left, both.top - dirty.top, both.right - both.left, both.bottom - both.top, Some(from), both.left - s.r.left, both.top - s.r.top, SRCCOPY);
                SelectObject(from, old);
                let _ = DeleteDC(from);
            } else {
                let b = CreateSolidBrush(s.colour);
                FillRect(dc, &moved(both), b);
                let _ = DeleteObject(b.into());
            }
        }
        let lights = d.lights();
        for i in 0..d.items.len() {
            let cell = d.cell_rect(d.cells[i]);
            if !IntersectRect(&mut both, &cell, &dirty).as_bool() {
                continue;
            }
            if lights[i] > 0 {
                highlight(a, moved(cell), [0.0, 0.14, 0.26, 0.34][lights[i] as usize], 6.0 * d.scale);
            }
            d.draw(a, i, moved(cell));
        }
        if let Some(m) = d.marquee() {
            tint(dc, moved(m), [90, 160, 255], 70);
        }
    }
}
