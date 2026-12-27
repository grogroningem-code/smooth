//! Pictures with see-through parts: put together once here, then only copied to the screen.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

/// 32 bits per pixel, first row on top; colours already multiplied by how solid they are.
pub struct Art {
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u32,
}
impl Drop for Art {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// How far a point is outside a rounded rectangle, or negative inside.
fn away(x: f32, y: f32, r: &RECT, round: f32) -> f32 {
    let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    let dx = (x - cx).abs() - (r.right - r.left) as f32 / 2.0 + round;
    let dy = (y - cy).abs() - (r.bottom - r.top) as f32 / 2.0 + round;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - round
}
/// How much of a pixel is inside it, from 0 to 1. `x` and `y` are the middle of the pixel.
fn inside(x: f32, y: f32, r: &RECT, round: f32) -> f32 {
    (0.5 - away(x, y, r, round)).clamp(0.0, 1.0)
}
/// Put a colour (0xRRGGBB) over a pixel.
fn over(p: &mut u32, rgb: u32, alpha: f32) {
    let a = (alpha * 255.0).round() as u32;
    let mix = |shift: u32, new: u32| ((new * a + (*p >> shift & 255) * (255 - a) + 127) / 255) << shift;
    *p = mix(24, 255) | mix(16, rgb >> 16 & 255) | mix(8, rgb >> 8 & 255) | mix(0, rgb & 255);
}
/// Put letters of a colour over a pixel, `cover` from `mask`.
fn ink(p: &mut u32, cover: u32, rgb: u32, alpha: f32) {
    let much = |shift: u32| ((cover >> shift & 255) as f32 * alpha) as u32;
    let mix = |shift: u32, new: u32, a: u32| ((new * a + (*p >> shift & 255) * (255 - a) + 127) / 255) << shift;
    let most = much(16).max(much(8)).max(much(0));
    *p = mix(24, 255, most) | mix(16, rgb >> 16 & 255, much(16)) | mix(8, rgb >> 8 & 255, much(8)) | mix(0, rgb & 255, much(0));
}

impl Art {
    pub fn new(w: i32, h: i32) -> Result<Art> {
        unsafe {
            let i = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &i, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, bitmap.into());
            Ok(Art { w, h, dc, bitmap, before, bits: bits as _ })
        }
    }
    pub fn dc(&self) -> HDC {
        self.dc
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe {
            // Drawing may still be on its way.
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }
    pub fn copy(&mut self, from: &mut Art) {
        self.pixels().copy_from_slice(from.pixels());
    }
    /// The part of `r` that is in the picture, pixel by pixel.
    fn each(&mut self, r: RECT, mut f: impl FnMut(i32, i32, &mut u32)) {
        let (w, h) = (self.w, self.h);
        let p = self.pixels();
        for y in r.top.max(0)..r.bottom.min(h) {
            for x in r.left.max(0)..r.right.min(w) {
                f(x, y, &mut p[(y * w + x) as usize]);
            }
        }
    }
    pub fn round(&mut self, r: RECT, round: f32, rgb: u32, alpha: f32) {
        self.each(r, |x, y, p| over(p, rgb, alpha * inside(x as f32 + 0.5, y as f32 + 0.5, &r, round)));
    }
    /// Only the outermost pixel of it.
    pub fn edge(&mut self, r: RECT, round: f32, rgb: u32, alpha: f32) {
        let i = RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 };
        self.each(r, |x, y, p| {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            over(p, rgb, alpha * (inside(x, y, &r, round) - inside(x, y, &i, round - 1.0)).max(0.0));
        });
    }
    /// What lies `far` around a panel is a little darker.
    pub fn shadow(&mut self, r: RECT, round: f32, far: i32) {
        let all = RECT { right: self.w, bottom: self.h, ..Default::default() };
        let low = RECT { top: r.top + far / 3, bottom: r.bottom + far / 3, ..r };
        self.each(all, |x, y, p| {
            let left = 1.0 - (away(x as f32 + 0.5, y as f32 + 0.5, &low, round) / far as f32).clamp(0.0, 1.0);
            over(p, 0, 0.27 * left * left);
        });
    }
    pub fn text(&mut self, t: &str, font: HFONT, r: RECT, how: DRAW_TEXT_FORMAT, rgb: u32, alpha: f32) {
        let Some((m, w)) = mask(t, font, r.right - r.left, r.bottom - r.top, how) else { return };
        self.each(r, |x, y, p| ink(p, m[((y - r.top) * w + x - r.left) as usize], rgb, alpha));
    }
    /// Put a label where its text begins.
    pub fn label(&mut self, l: &Label, x: i32, y: i32) {
        let (x, y) = (x - SHADOW, y - SHADOW);
        self.each(RECT { left: x, top: y, right: x + l.w, bottom: y + l.h }, |px, py, p| {
            let l = l.pixels[((py - y) * l.w + px - x) as usize];
            if l != 0 {
                over(p, 0, (l >> 24) as f32 / 255.0);
                ink(p, l, 0xFFFFFF, 1.0);
            }
        });
    }
    /// Only the bitmap, which then belongs to the caller.
    pub fn bitmap(self) -> HBITMAP {
        unsafe {
            let _ = GdiFlush();
            SelectObject(self.dc, self.before);
            let _ = DeleteDC(self.dc);
        }
        let b = self.bitmap;
        std::mem::forget(self);
        b
    }
    pub fn image(&mut self, i: &Image, x: i32, y: i32, alpha: f32) {
        self.each(RECT { left: x, top: y, right: x + i.w, bottom: y + i.h }, |px, py, p| {
            let s = i.pixels[((py - y) * i.w + px - x) as usize];
            let rest = 255 - ((s >> 24) as f32 * alpha) as u32;
            let mix = |shift: u32| (((s >> shift & 255) as f32 * alpha) as u32 + (*p >> shift & 255) * rest / 255).min(255) << shift;
            *p = mix(24) | mix(16) | mix(8) | mix(0);
        });
    }
    pub fn show(&self, dc: HDC, x: i32, y: i32) {
        let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let _ = unsafe { AlphaBlend(dc, x, y, self.w, self.h, self.dc, 0, 0, self.w, self.h, how) };
    }
}

/// White letters with a shadow, readable on any picture: how much each colour of a pixel is covered by them, and on top
/// of that how dark the shadow is.
pub struct Label {
    w: i32,
    h: i32,
    pixels: Vec<u32>,
}
/// Room for the shadow around a label.
const SHADOW: i32 = 3;
const SOFT: [(i32, i32, f32); 5] = [(0, 0, 0.45), (1, 0, 0.2), (-1, 0, 0.2), (0, 1, 0.2), (0, -1, 0.2)];
impl Label {
    pub fn new(t: &str, font: HFONT, w: i32, h: i32) -> Option<Label> {
        let (m, _) = mask(t, font, w, h, LABEL)?;
        let at = |x: i32, y: i32| if (0..w).contains(&x) && (0..h).contains(&y) { m[(y * w + x) as usize] } else { 0 };
        let (all_w, all_h) = (w + 2 * SHADOW, h + 2 * SHADOW);
        let one = |i: i32| {
            let (x, y) = (i % all_w - SHADOW, i / all_w - SHADOW);
            // The letters of the surroundings, moved down to the right by one.
            let near: f32 = SOFT.iter().map(|(dx, dy, much)| (at(x - 1 + dx, y - 1 + dy) >> 8 & 255) as f32 * much).sum();
            (near.min(220.0) as u32) << 24 | at(x, y)
        };
        Some(Label { w: all_w, h: all_h, pixels: (0..all_w * all_h).map(one).collect() })
    }
}
const LABEL: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_CENTER.0 | DT_WORDBREAK.0 | DT_EDITCONTROL.0 | DT_NOPREFIX.0 | DT_END_ELLIPSIS.0);

/// How much letters cover of each pixel, for red, green and blue: with ClearType these differ. And the width of a row.
fn mask(t: &str, font: HFONT, w: i32, h: i32, how: DRAW_TEXT_FORMAT) -> Option<(Vec<u32>, i32)> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut a = Art::new(w, h).ok()?;
    let mut t: Vec<u16> = t.encode_utf16().collect();
    unsafe {
        let old = SelectObject(a.dc, font.into());
        SetBkMode(a.dc, TRANSPARENT);
        SetTextColor(a.dc, COLORREF(0xFFFFFF));
        DrawTextW(a.dc, &mut t, &mut RECT { right: w, bottom: h, ..Default::default() }, how);
        SelectObject(a.dc, old);
    }
    Some((a.pixels().iter().map(|p| p & 0xFFFFFF).collect(), w))
}
/// How wide a line of text is.
pub fn width(t: &str, font: HFONT) -> i32 {
    let t: Vec<u16> = t.encode_utf16().collect();
    unsafe {
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, font.into());
        let mut s = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &t, &mut s);
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        s.cx
    }
}

/// A small picture on its way between threads.
pub struct Image {
    pub w: i32,
    pub h: i32,
    pixels: Vec<u32>,
}
impl Image {
    pub fn of(b: HBITMAP) -> Option<Image> {
        unsafe {
            let mut i = BITMAP::default();
            GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut i as *mut _ as _));
            let (w, h) = (i.bmWidth, i.bmHeight.abs());
            if !(1..=64).contains(&w) || !(1..=64).contains(&h) {
                return None;
            }
            let mut pixels = vec![0u32; (w * h) as usize];
            let mut i = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            GetDIBits(dc, b, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            // Made without see-through parts.
            if pixels.iter().all(|p| p >> 24 == 0) {
                pixels.iter_mut().for_each(|p| *p |= 0xFF00_0000);
            }
            Some(Image { w, h, pixels })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_mix() {
        let mut p = 0;
        over(&mut p, 0xFF8000, 1.0);
        assert_eq!(p, 0xFFFF8000);
        over(&mut p, 0x0000FF, 0.0);
        assert_eq!(p, 0xFFFF8000);
        let mut p = 0;
        over(&mut p, 0xFFFFFF, 0.5);
        assert_eq!(p, 0x80808080, "already multiplied");
    }
    #[test]
    fn letters_cover_each_colour_by_itself() {
        let mut p = 0xFF000000;
        ink(&mut p, 0xFF8000, 0xFFFFFF, 1.0);
        assert_eq!(p, 0xFFFF8000);
    }
    #[test]
    fn corners_are_round() {
        let r = RECT { left: 0, top: 0, right: 20, bottom: 10 };
        assert_eq!((inside(0.5, 0.5, &r, 4.0), inside(10.0, 5.0, &r, 4.0), inside(0.5, 5.0, &r, 4.0)), (0.0, 1.0, 1.0));
        assert_eq!(inside(21.0, 5.0, &r, 4.0), 0.0);
    }
}
