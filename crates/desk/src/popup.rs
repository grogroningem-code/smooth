//! Our own menus: dark and round, there at once. What takes longer to find out comes in while the menu is open.
use crate::art::{self, Art, Image};
use smooth_platform::util;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A menu that opens beside its entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sub {
    /// What other programs have to offer.
    More,
    New,
    /// One of theirs: the menu of Windows and its place in the one above.
    Shell(isize, u32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Nothing,
    Open,
    Verb(&'static str),
    Rename,
    Refresh,
    CopyPath,
    NewFolder,
    /// An address Windows knows what to do with.
    Go(&'static str),
    /// An entry of the menu of Windows.
    Shell(u32),
    /// One that leaves something new behind.
    NewFile(u32),
    Sub(Sub),
}
#[derive(Clone)]
pub struct Row {
    /// From the symbol font of Windows, or none.
    pub glyph: char,
    pub image: Option<Arc<Image>>,
    pub text: String,
    pub keys: String,
    pub act: Act,
    pub on: bool,
    pub checked: bool,
    pub line: bool,
    /// One of those beside each other at the top.
    pub button: bool,
}
impl Row {
    pub fn new(glyph: char, text: &str, keys: &str, act: Act) -> Row {
        Row { glyph, image: None, text: text.into(), keys: keys.into(), act, on: true, checked: false, line: false, button: false }
    }
    pub fn button(glyph: char, text: &str, act: Act, on: bool) -> Row {
        Row { button: true, on, ..Row::new(glyph, text, "", act) }
    }
    pub fn line() -> Row {
        Row { line: true, on: false, ..Row::new('\0', "", "", Act::Nothing) }
    }
}

const PANEL: u32 = 0x222326;
const INK: u32 = 0xCDD0D5;
const CLASS: PCWSTR = w!("SmoothDeskMenu");
/// Before a submenu opens, or closes because the pointer has moved on.
const PATIENCE: Duration = Duration::from_millis(150);
const ONE_LINE: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_VCENTER.0 | DT_NOPREFIX.0 | DT_END_ELLIPSIS.0);
const CENTRED: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(ONE_LINE.0 | DT_CENTER.0);

/// Fonts and sizes for one scale.
struct Look {
    scale: f32,
    text: HFONT,
    small: HFONT,
    symbols: HFONT,
    arrow: HFONT,
}
impl Look {
    fn new(scale: f32) -> Look {
        let font = |name: PCWSTR, size: f32| unsafe { CreateFontW(-(size * scale) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY, 0, name) };
        Look { scale, text: font(w!("Segoe UI"), 13.0), small: font(w!("Segoe UI"), 12.0), symbols: font(w!("Segoe MDL2 Assets"), 15.0), arrow: font(w!("Segoe MDL2 Assets"), 10.0) }
    }
    fn px(&self, v: i32) -> i32 {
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
struct Level {
    win: HWND,
    /// On the screen, without the shadow.
    at: RECT,
    what: Option<Sub>,
    rows: Vec<Row>,
    /// Within `at`.
    places: Vec<RECT>,
    /// Without anything lit up.
    base: Option<Art>,
    lit: Option<usize>,
}
struct Menu {
    number: u32,
    look: Look,
    /// Where menus may be.
    area: RECT,
    levels: Vec<Level>,
    /// Come in before anybody asked for them.
    ready: Vec<(Sub, Vec<Row>)>,
    /// The pointer has come to an entry; what that means for submenus is still to be done.
    moved: Option<(usize, Instant)>,
    chosen: Option<Act>,
    closed: bool,
}
thread_local! {
    static OPEN: RefCell<Option<Menu>> = const { RefCell::new(None) };
}
fn with<T>(f: impl FnOnce(&mut Menu) -> T) -> Option<T> {
    OPEN.with_borrow_mut(|m| m.as_mut().map(f))
}

/// Sizes at 96 dots per inch.
const SHADE: i32 = 14;
const ROW: i32 = 30;
const PAD: i32 = 4;
const SYMBOL: i32 = 16;

/// The size of a menu and where its entries are.
fn layout(rows: &[Row], l: &Look) -> (SIZE, Vec<RECT>) {
    let buttons = rows.iter().filter(|r| r.button).count() as i32;
    let one = |r: &Row| {
        let keys = if r.keys.is_empty() { 0 } else { art::width(&r.keys, l.small) + l.px(24) };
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
fn place(size: SIZE, by: RECT, area: RECT) -> RECT {
    let x = if by.right + size.cx <= area.right { by.right } else { by.left - size.cx };
    let x = x.min(area.right - size.cx).max(area.left);
    let y = by.top.min(area.bottom - size.cy).max(area.top);
    RECT { left: x, top: y, right: x + size.cx, bottom: y + size.cy }
}

impl Level {
    fn draw(&mut self, l: &Look) -> Result<()> {
        let s = l.px(SHADE);
        let (w, h) = (self.at.right - self.at.left, self.at.bottom - self.at.top);
        let mut a = Art::new(w + 2 * s, h + 2 * s)?;
        let all = RECT { left: s, top: s, right: s + w, bottom: s + h };
        let round = l.px(12) as f32;
        a.shadow(all, round, s * 2 / 3);
        a.round(all, round, PANEL, 1.0);
        a.edge(all, round, INK, 0.12);
        for (r, p) in self.rows.iter().zip(&self.places) {
            let p = RECT { left: p.left + s, top: p.top + s, right: p.right + s, bottom: p.bottom + s };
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
            a.text(&r.text, l.text, t, ONE_LINE, INK, ink);
            if matches!(r.act, Act::Sub(_)) {
                a.text("\u{E76C}", l.arrow, t, DRAW_TEXT_FORMAT(ONE_LINE.0 | DT_RIGHT.0), INK, ink * 0.58);
            } else if !r.keys.is_empty() {
                a.text(&r.keys, l.small, t, DRAW_TEXT_FORMAT(ONE_LINE.0 | DT_RIGHT.0), INK, ink * 0.58);
            }
        }
        self.base = Some(a);
        self.present(l)
    }
    /// Bring it to the screen, with the entry under the pointer lit up.
    fn present(&mut self, l: &Look) -> Result<()> {
        let s = l.px(SHADE);
        let Some(base) = &mut self.base else { return Ok(()) };
        let mut a = Art::new(base.w, base.h)?;
        a.copy(base);
        if let Some(p) = self.lit.and_then(|i| self.places.get(i)) {
            a.round(RECT { left: p.left + s, top: p.top + s, right: p.right + s, bottom: p.bottom + s }, l.px(8) as f32, INK, 0.09);
        }
        let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let to = POINT { x: self.at.left - s, y: self.at.top - s };
        unsafe { UpdateLayeredWindow(self.win, None, Some(&to), Some(&SIZE { cx: a.w, cy: a.h }), Some(a.dc()), Some(&POINT::default()), COLORREF(0), Some(&how), ULW_ALPHA) }
    }
}
impl Menu {
    fn add(&mut self, what: Option<Sub>, rows: Vec<Row>, by: RECT) {
        let (size, places) = layout(&rows, &self.look);
        let at = place(size, by, self.area);
        unsafe {
            let module: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(Into::into);
            let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let Ok(win) = CreateWindowExW(style, CLASS, None, WS_POPUP, 0, 0, 0, 0, None, None, module, None) else { return };
            let mut l = Level { win, at, what, rows, places, base: None, lit: None };
            let _ = l.draw(&self.look);
            let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
            self.levels.push(l);
        }
    }
    /// Close all but the first ones.
    fn keep(&mut self, n: usize) {
        for l in self.levels.drain(n.min(self.levels.len())..) {
            let _ = unsafe { DestroyWindow(l.win) };
        }
    }
    fn light(&mut self, level: usize, row: Option<usize>) {
        let Some(l) = self.levels.get_mut(level) else { return };
        let row = row.filter(|i| !l.rows[*i].line);
        if l.lit != row {
            l.lit = row;
            let _ = l.present(&self.look);
        }
    }
    /// Open the submenu of the entry that is lit up. What is not here yet is said to be on its way.
    fn open(&mut self, level: usize) -> Option<Sub> {
        self.moved = None;
        let l = self.levels.get(level)?;
        let i = l.lit?;
        let sub = match l.rows[i].act {
            Act::Sub(s) if l.rows[i].on => s,
            _ => {
                self.keep(level + 1);
                return None;
            }
        };
        if self.levels.get(level + 1).is_some_and(|n| n.what == Some(sub)) {
            return None;
        }
        let p = l.places[i];
        let by = RECT { left: l.at.left + self.look.px(2), right: l.at.right - self.look.px(2), top: l.at.top + p.top - self.look.px(PAD), bottom: 0 };
        self.keep(level + 1);
        let at = self.ready.iter().position(|(s, _)| *s == sub);
        let rows = at.map(|i| self.ready[i].1.clone());
        let ask = rows.is_none();
        self.add(Some(sub), rows.unwrap_or_else(|| vec![Row { on: false, ..Row::new('\0', "Loading...", "", Act::Nothing) }]), by);
        ask.then_some(sub)
    }
    fn choose(&mut self, level: usize) -> Option<Sub> {
        let l = self.levels.get(level)?;
        let r = l.rows.get(l.lit?)?;
        match r.act {
            Act::Sub(_) => return self.open(level),
            Act::Nothing => {}
            a if r.on => {
                self.chosen = Some(a);
                self.closed = true;
            }
            _ => {}
        }
        None
    }
    /// The next entry that can be chosen.
    fn step(&mut self, by: i32) {
        let level = self.levels.len() - 1;
        let l = &self.levels[level];
        let n = l.rows.len() as i32;
        let mut i = l.lit.map_or(if by > 0 { -1 } else { n }, |i| i as i32);
        for _ in 0..n {
            i = (i + by).rem_euclid(n);
            if l.rows[i as usize].on {
                self.moved = None;
                return self.light(level, Some(i as usize));
            }
        }
    }
    fn key(&mut self, k: VIRTUAL_KEY) -> Option<Sub> {
        let top = self.levels.len() - 1;
        let button = self.levels[top].lit.is_some_and(|i| self.levels[top].rows[i].button);
        match k {
            VK_ESCAPE if top == 0 => self.closed = true,
            VK_LEFT if button => self.step(-1),
            VK_RIGHT if button => self.step(1),
            VK_ESCAPE | VK_LEFT if top > 0 => self.keep(top),
            VK_UP => self.step(-1),
            VK_DOWN => self.step(1),
            VK_RETURN | VK_SPACE | VK_RIGHT => {
                if k == VK_RIGHT && !self.levels[top].lit.is_some_and(|i| matches!(self.levels[top].rows[i].act, Act::Sub(_))) {
                    return None;
                }
                let ask = self.choose(top);
                if self.levels.len() > top + 1 {
                    self.step(1);
                }
                return ask;
            }
            _ => {}
        }
        None
    }
}

unsafe extern "system" fn proc(win: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP => {
                let ask = with(|o| {
                    let level = o.levels.iter().position(|l| l.win == win)?;
                    let s = o.look.px(SHADE);
                    let p = POINT { x: l.0 as i16 as i32 - s, y: (l.0 >> 16) as i16 as i32 - s };
                    let row = o.levels[level].places.iter().position(|r| PtInRect(r, p).as_bool());
                    if m != WM_MOUSEMOVE {
                        o.light(level, row);
                        return o.choose(level);
                    }
                    if row != o.levels[level].lit {
                        o.light(level, row);
                        o.moved = Some((level, Instant::now()));
                    }
                    None
                });
                if let Some(Some(sub)) = ask {
                    ask_for(sub);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(win, m, w, l)
    }
}
thread_local! {
    static ASK: std::cell::Cell<fn(u32, Sub)> = const { std::cell::Cell::new(|_, _| {}) };
}
fn ask_for(s: Sub) {
    if let Some(n) = with(|m| m.number) {
        ASK.get()(n, s);
    }
}

/// Rows have come in for a submenu.
pub fn fill(number: u32, what: Sub, mut rows: Vec<Row>) {
    with(|m| {
        if m.number != number {
            return;
        }
        if rows.is_empty() {
            rows.push(Row { on: false, ..Row::new('\0', "Nothing here", "", Act::Nothing) });
        }
        let Some(i) = m.levels.iter().position(|l| l.what == Some(what)) else {
            return m.ready.push((what, rows));
        };
        m.ready.push((what, rows));
        // Again from the start, at the same entry.
        m.keep(i);
        m.open(i - 1);
    });
}

/// Show a menu at a point of the screen until something is chosen or it is closed. `ask` gets the rows of a submenu
/// that have not come in yet, and hands them to `fill`.
pub fn show(owner: HWND, number: u32, rows: Vec<Row>, at: POINT, ask: fn(u32, Sub)) -> Option<Act> {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None).ok()?.into(), hCursor: LoadCursorW(None, IDC_ARROW).ok()?, lpszClassName: CLASS, ..Default::default() };
        // Fails if it is there already.
        RegisterClassW(&class);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut i);
        let scale = util::monitors().iter().find(|m| m.id == monitor.0 as isize).map_or(1.0, |m| m.scale);
        let mut m = Menu { number, look: Look::new(scale), area: i.rcWork, levels: vec![], ready: vec![], moved: None, chosen: None, closed: false };
        // The pointer must not be on the first entry already.
        m.add(None, rows, RECT { left: at.x, top: at.y, right: at.x + 1, bottom: at.y });
        if m.levels.is_empty() {
            return None;
        }
        ASK.set(ask);
        OPEN.set(Some(m));
        let _ = SetForegroundWindow(owner);
        run(owner);
        let mut m = OPEN.take()?;
        m.keep(0);
        m.chosen
    }
}
fn run(owner: HWND) {
    unsafe {
        let front = GetForegroundWindow();
        let pressed = || [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        let mut held = pressed();
        while with(|m| m.closed) == Some(false) {
            let mut m = MSG::default();
            while with(|m| m.closed) == Some(false) && PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let ours = with(|o| o.levels.iter().any(|l| l.win == m.hwnd)) == Some(true);
                match m.message {
                    WM_QUIT => {
                        PostQuitMessage(m.wParam.0 as i32);
                        with(|m| m.closed = true);
                    }
                    // Belongs to the desktop, but only after the menu is gone.
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN if !ours => {
                        with(|m| m.closed = true);
                        let _ = PostMessageW(Some(m.hwnd), m.message, m.wParam, m.lParam);
                    }
                    WM_KEYDOWN | WM_SYSKEYDOWN => {
                        if let Some(Some(sub)) = with(|o| o.key(VIRTUAL_KEY(m.wParam.0 as u16))) {
                            ask_for(sub);
                        }
                    }
                    WM_KEYUP | WM_SYSKEYUP => {}
                    _ => {
                        DispatchMessageW(&m);
                    }
                }
            }
            let late = with(|m| m.moved.filter(|(_, t)| t.elapsed() >= PATIENCE).and_then(|(level, _)| m.open(level)));
            if let Some(Some(sub)) = late {
                ask_for(sub);
            }
            // Somebody clicked elsewhere, or another program has come to the front.
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let now = pressed();
            let out = with(|m| !m.levels.iter().any(|l| PtInRect(&l.at, p).as_bool())) == Some(true);
            let f = GetForegroundWindow();
            if now && !held && out || f != front && f != owner {
                with(|m| m.closed = true);
            }
            held = now;
            MsgWaitForMultipleObjects(None, false, 30, QS_ALLINPUT);
        }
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
}
