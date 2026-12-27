//! One panel of a menu: where its entries are, and how it looks.
use crate::art::{self, Art};
use crate::row::{Row, Sub};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PANEL: u32 = 0x222326;
const INK: u32 = 0xCDD0D5;
const ONE_LINE: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_VCENTER.0 | DT_NOPREFIX.0 | DT_END_ELLIPSIS.0);
const CENTRED: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(ONE_LINE.0 | DT_CENTER.0);

fn font(name: impl Param<PCWSTR>, high: f32) -> HFONT {
    unsafe { CreateFontW(-high as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY, 0, name) }
}
/// Fonts and sizes for one scale.
pub struct Look {
    scale: f32,
    text: HFONT,
    small: HFONT,
    symbols: HFONT,
    arrow: HFONT,
}
impl Look {
    pub fn new(scale: f32) -> Look {
        let font = |name: PCWSTR, size: f32| font(name, size * scale);
        Look { scale, text: font(w!("Segoe UI"), 13.0), small: font(w!("Segoe UI"), 12.0), symbols: font(w!("Segoe MDL2 Assets"), 15.0), arrow: font(w!("Segoe MDL2 Assets"), 10.0) }
    }
    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale) as i32
    }
}
impl Drop for Look {
    fn drop(&mut self) {
        for f in [self.text, self.small, self.symbols, self.arrow] {
            let _ = unsafe { DeleteObject(f.into()) };
        }
    }
}

/// One of the menus beside each other.
pub struct Level {
    pub win: HWND,
    /// On the screen, without the shadow.
    pub at: RECT,
    pub what: Option<Sub>,
    pub rows: Vec<Row>,
    /// From the top of the first one.
    pub places: Vec<RECT>,
    /// How far that is above the panel, if not all of them fit.
    pub top: i32,
    /// Without anything lit up.
    pub base: Option<Art>,
    pub lit: Option<usize>,
}
/// Sizes at 96 dots per inch.
pub const SHADE: i32 = 14;
const ROW: i32 = 30;
pub const PAD: i32 = 4;
const SYMBOL: i32 = 16;
/// Less, the value, more.
const STEP: i32 = 92;

/// The size of a menu and where its entries are.
pub fn layout(rows: &[Row], l: &Look) -> (SIZE, Vec<RECT>) {
    let buttons = rows.iter().filter(|r| r.button).count() as i32;
    let one = |r: &Row| {
        let keys = match r.keys.as_str() {
            _ if r.step => l.px(24 + STEP),
            "" => 0,
            k => art::width(k, l.small) + l.px(24),
        };
        art::width(&r.text, l.text) + keys
    };
    let widest = rows.iter().filter(|r| !r.button).map(one).max().unwrap_or(0);
    let each = rows.iter().filter(|r| r.button).map(|r| art::width(&r.text, l.small) + l.px(20)).max().unwrap_or(0);
    // Symbol, text, keys, the arrow of a submenu, and the space between them.
    let w = (widest + l.px(4 + 8 + SYMBOL + 10 + 28 + 4)).max(each * buttons + l.px(2 * PAD)).clamp(l.px(210), l.px(460));
    let mut y = l.px(PAD);
    let high = l.px(52);
    let mut out = vec![];
    for (i, r) in rows.iter().enumerate() {
        if r.button {
            let x = |i: i32| l.px(PAD) + (w - l.px(2 * PAD)) * i / buttons;
            out.push(RECT { left: x(i as i32), top: y, right: x(i as i32 + 1), bottom: y + high });
            if i as i32 + 1 == buttons {
                y += high;
            }
            continue;
        }
        let h = l.px(if r.line { 9 } else { ROW });
        out.push(RECT { left: l.px(PAD), top: y, right: w - l.px(PAD), bottom: y + h });
        y += h;
    }
    (SIZE { cx: w, cy: y + l.px(PAD) }, out)
}
/// Beside a rectangle, or at the pointer if that has no width: to the right if there is room, and never off the screen.
pub fn place(size: SIZE, by: RECT, area: RECT) -> RECT {
    let x = if by.right + size.cx <= area.right { by.right } else { by.left - size.cx };
    let x = x.min(area.right - size.cx).max(area.left);
    let y = by.top.min(area.bottom - size.cy).max(area.top);
    RECT { left: x, top: y, right: x + size.cx, bottom: y + size.cy }
}

impl Level {
    /// Whether an entry can be seen as a whole.
    fn seen(&self, i: usize, l: &Look) -> bool {
        let (p, h) = (&self.places[i], self.at.bottom - self.at.top - l.px(PAD));
        p.top >= self.top + l.px(PAD) && p.bottom <= self.top + h
    }
    /// The entry at a point of the panel.
    pub fn hit(&self, p: POINT, l: &Look) -> Option<usize> {
        let p = POINT { y: p.y + self.top, ..p };
        (0..self.rows.len()).find(|i| unsafe { PtInRect(&self.places[*i], p) }.as_bool() && self.seen(*i, l))
    }
    /// What a click there does to a value.
    pub fn way(&self, i: usize, x: i32, l: &Look) -> i32 {
        let right = self.places[i].right - l.px(8);
        match right - x {
            d if d < l.px(24) => 1,
            d if (l.px(STEP - 24)..l.px(STEP + 6)).contains(&d) => -1,
            _ => 0,
        }
    }
    /// Three entries up or down.
    pub fn turn(&mut self, by: i32, l: &Look) {
        let want = self.top + l.px(PAD) - by * 3 * l.px(ROW);
        let i = self.places.iter().position(|p| p.top >= want).unwrap_or(self.places.len());
        self.scroll(i, l);
    }
    /// Begin with this entry, or as near to it as there are entries to fill the panel.
    pub fn scroll(&mut self, first: usize, l: &Look) {
        let room = self.at.bottom - self.at.top - 2 * l.px(PAD);
        let end = self.places.last().map_or(0, |p| p.bottom);
        let last = self.places.iter().position(|p| end - p.top <= room).unwrap_or(0);
        self.top = self.places.get(first.min(last)).map_or(0, |p| p.top - l.px(PAD));
        let _ = self.draw(l);
    }
    /// Scroll until an entry can be seen.
    pub fn reveal(&mut self, i: usize, l: &Look) {
        if self.seen(i, l) {
            return;
        }
        let (p, room) = (self.places[i], self.at.bottom - self.at.top - 2 * l.px(PAD));
        let below = self.places.iter().position(|q| p.bottom - q.top <= room).unwrap_or(i);
        self.scroll(if p.top < self.top { i } else { below }, l);
    }
    pub fn draw(&mut self, l: &Look) -> Result<()> {
        let s = l.px(SHADE);
        let (w, h) = (self.at.right - self.at.left, self.at.bottom - self.at.top);
        let mut a = Art::new(w + 2 * s, h + 2 * s)?;
        let all = RECT { left: s, top: s, right: s + w, bottom: s + h };
        let round = l.px(12) as f32;
        a.shadow(all, round, s * 2 / 3);
        a.round(all, round, PANEL, 1.0);
        a.edge(all, round, INK, 0.12);
        let end = self.places.last().map_or(0, |p| p.bottom) + l.px(PAD);
        if end > h {
            let (from, long) = (all.top + round as i32, h - 2 * round as i32);
            let bar = RECT { left: all.right - l.px(4), top: from + long * self.top / end, right: all.right - l.px(2), bottom: from + long * (self.top + h).min(end) / end };
            a.round(bar, l.px(1) as f32, INK, 0.3);
        }
        for (i, r) in self.rows.iter().enumerate().filter(|(i, _)| self.seen(*i, l)) {
            let p = self.places[i];
            let p = RECT { left: p.left + s, top: p.top + s - self.top, right: p.right + s, bottom: p.bottom + s - self.top };
            if r.line {
                let y = (p.top + p.bottom) / 2;
                a.round(RECT { left: p.left + l.px(4), top: y, right: p.right - l.px(4), bottom: y + 1 }, 0.0, INK, 0.1);
                continue;
            }
            let ink = if r.on { 1.0 } else { 0.34 };
            let symbol = r.glyph.to_string();
            if r.button {
                let mid = p.top + l.px(30);
                a.text(&symbol, l.symbols, RECT { top: p.top + l.px(6), bottom: mid, ..p }, CENTRED, INK, ink * 0.85);
                a.text(&r.text, l.small, RECT { top: mid, bottom: p.bottom - l.px(4), ..p }, CENTRED, INK, ink * 0.77);
                continue;
            }
            let x = p.left + l.px(8);
            let i = RECT { left: x, right: x + l.px(SYMBOL) + 2, ..p };
            if r.checked {
                a.text("\u{E73E}", l.symbols, i, CENTRED, INK, ink);
            } else if let Some(m) = &r.image {
                a.image(m, x + (l.px(SYMBOL) - m.w) / 2, (p.top + p.bottom - m.h) / 2, ink);
            } else if r.glyph != '\0' {
                a.text(&symbol, l.symbols, i, CENTRED, INK, ink * 0.85);
            }
            let t = RECT { left: x + l.px(SYMBOL + 10), right: p.right - l.px(8), ..p };
            let right = DRAW_TEXT_FORMAT(ONE_LINE.0 | DT_RIGHT.0);
            if let Some(f) = &r.font {
                let f = font(&HSTRING::from(f), 15.0 * l.scale);
                a.text(&r.text, f, t, ONE_LINE, INK, ink);
                let _ = unsafe { DeleteObject(f.into()) };
                continue;
            }
            a.text(&r.text, l.text, t, ONE_LINE, INK, ink);
            if r.step {
                let t = RECT { left: t.right - l.px(STEP), ..t };
                a.text("\u{E738}", l.arrow, RECT { right: t.left + l.px(24), ..t }, CENTRED, INK, 0.7);
                a.text(&r.keys, l.text, t, CENTRED, INK, 1.0);
                a.text("\u{E710}", l.arrow, RECT { left: t.right - l.px(24), ..t }, CENTRED, INK, 0.7);
                continue;
            }
            if r.sub() {
                a.text("\u{E76C}", l.arrow, t, right, INK, ink * 0.58);
            }
            if !r.keys.is_empty() {
                a.text(&r.keys, l.small, RECT { right: t.right - l.px(if r.sub() { 18 } else { 0 }), ..t }, right, INK, ink * 0.58);
            }
        }
        self.base = Some(a);
        self.present(l)
    }
    /// Bring it to the screen, with the entry under the pointer lit up.
    pub fn present(&mut self, l: &Look) -> Result<()> {
        let s = l.px(SHADE);
        let lit = self.lit.filter(|i| self.seen(*i, l)).map(|i| self.places[i]);
        let Some(base) = &mut self.base else { return Ok(()) };
        let mut a = Art::new(base.w, base.h)?;
        a.copy(base);
        if let Some(p) = lit {
            a.round(RECT { left: p.left + s, top: p.top + s - self.top, right: p.right + s, bottom: p.bottom + s - self.top }, l.px(8) as f32, INK, 0.09);
        }
        let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let to = POINT { x: self.at.left - s, y: self.at.top - s };
        unsafe { UpdateLayeredWindow(self.win, None, Some(&to), Some(&SIZE { cx: a.w, cy: a.h }), Some(a.dc()), Some(&POINT::default()), COLORREF(0), Some(&how), ULW_ALPHA) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_stay_on_the_screen() {
        let area = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
        let at = |left, top, right| {
            let r = place(SIZE { cx: 200, cy: 300 }, RECT { left, top, right, bottom: 0 }, area);
            (r.left, r.top)
        };
        assert_eq!(at(100, 100, 101), (101, 100));
        assert_eq!(at(900, 700, 901), (700, 500), "to the left of the pointer, and up");
        assert_eq!(at(750, 10, 950), (550, 10), "a submenu on the other side");
    }
    #[test]
    fn long_menus_scroll() {
        let l = Look::new(1.0);
        // The buttons share one line.
        let mut rows = vec![Row::button('\0', "x", crate::row::Act::Nothing, true); 4];
        rows.extend(vec![Row::new('\0', "x", "", crate::row::Act::Nothing); 20]);
        let (size, places) = layout(&rows, &l);
        let at = RECT { right: size.cx, bottom: 10 * ROW + 2 * PAD, ..Default::default() };
        let mut v = Level { win: HWND::default(), at, what: None, rows, places, top: 0, base: None, lit: None };
        for _ in 0..8 {
            v.turn(-1, &l);
        }
        assert!(v.seen(23, &l), "the wheel gets past them");
        for _ in 0..8 {
            v.turn(1, &l);
        }
        assert_eq!(v.top, 0);
        let rows = vec![Row::new('\0', "x", "", crate::row::Act::Nothing); 100];
        let (size, places) = layout(&rows, &l);
        let at = RECT { right: size.cx, bottom: 10 * ROW + 2 * PAD, ..Default::default() };
        let mut v = Level { win: HWND::default(), at, what: None, rows, places, top: 0, base: None, lit: None };
        let shown = |v: &Level| ((0..100).find(|i| v.seen(*i, &l)).unwrap(), (0..100).filter(|i| v.seen(*i, &l)).count());
        assert_eq!(shown(&v), (0, 10));
        v.reveal(50, &l);
        assert_eq!(shown(&v), (41, 10), "just far enough down");
        v.reveal(45, &l);
        assert_eq!(shown(&v), (41, 10), "is there already");
        v.reveal(3, &l);
        assert_eq!(shown(&v), (3, 10));
        v.scroll(99, &l);
        assert_eq!(shown(&v), (90, 10), "no empty panel at the end");
        assert_eq!(v.hit(POINT { x: 20, y: PAD + 1 }, &l), Some(90));
    }
}
