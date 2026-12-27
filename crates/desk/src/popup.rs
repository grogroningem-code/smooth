//! Our own menus: dark and round, there at once. What takes longer to find out comes in while the menu is open.
use crate::panel::{layout, place, Level, Look, PAD, SHADE};
use crate::row::{self, Act, Row, Sub};
use smooth_platform::util;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Before a submenu opens, or closes because the pointer has moved on.
const PATIENCE: Duration = Duration::from_millis(150);
const CLASS: PCWSTR = w!("SmoothDeskMenu");

/// What the menu leaves to others.
#[derive(Clone, Copy)]
pub struct Ours {
    /// Find the entries of a submenu and hand them to `fill`.
    pub ask: fn(u32, Sub),
    /// The entries of a submenu, if they are known at once.
    pub own: fn(Sub) -> Option<Vec<Row>>,
    /// Do what leaves the menu open: more (1), less (-1), or neither.
    pub tune: fn(Act, i32),
}
struct Menu {
    number: u32,
    ours: Ours,
    look: Look,
    /// Where menus may be.
    area: RECT,
    levels: Vec<Level>,
    /// Come in before anybody asked for them.
    ready: Vec<(Sub, Vec<Row>)>,
    /// The pointer has come to an entry; what that means for submenus is still to be done.
    moved: Option<(usize, Instant)>,
    /// Chosen before its command had come in.
    wanted: Option<usize>,
    chosen: Option<Act>,
    closed: bool,
}
thread_local! {
    static OPEN: RefCell<Option<Menu>> = const { RefCell::new(None) };
}
fn with<T>(f: impl FnOnce(&mut Menu) -> T) -> Option<T> {
    OPEN.with_borrow_mut(|m| m.as_mut().map(f))
}

impl Menu {
    fn add(&mut self, what: Option<Sub>, rows: Vec<Row>, by: RECT) {
        let (mut size, places) = layout(&rows, &self.look);
        size.cy = size.cy.min(self.area.bottom - self.area.top);
        if what == Some(Sub::Fonts) {
            size.cy = size.cy.min(self.look.px(488));
        }
        let at = place(size, by, self.area);
        unsafe {
            let module: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(Into::into);
            let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let Ok(win) = CreateWindowExW(style, CLASS, None, WS_POPUP, 0, 0, 0, 0, None, None, module, None) else { return };
            let mut l = Level { win, at, what, rows, places, top: 0, base: None, lit: None };
            let _ = l.draw(&self.look);
            if let Some(i) = l.rows.iter().position(|r| r.checked) {
                l.reveal(i, &self.look);
            }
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
        let by = RECT { left: l.at.left + self.look.px(2), right: l.at.right - self.look.px(2), top: l.at.top + p.top - l.top - self.look.px(PAD), bottom: 0 };
        self.keep(level + 1);
        let at = self.ready.iter().position(|(s, _)| *s == sub);
        let rows = (self.ours.own)(sub).or_else(|| at.map(|i| self.ready[i].1.clone()));
        let ask = rows.is_none();
        self.add(Some(sub), rows.unwrap_or_else(|| vec![Row { on: false, ..Row::new('\0', "Loading...", "", Act::Nothing) }]), by);
        ask.then_some(sub)
    }
    /// `way`: see `Ours::tune`.
    fn choose(&mut self, level: usize, way: i32) -> Option<Sub> {
        let l = self.levels.get(level)?;
        let i = l.lit?;
        let r = l.rows.get(i).filter(|r| r.on)?;
        match r.act {
            Act::Sub(_) => return self.open(level),
            Act::Later(_) => self.wanted = Some(i),
            Act::Nothing => {}
            Act::Tune(_) if r.step && way == 0 => {}
            a @ Act::Tune(_) => {
                (self.ours.tune)(a, way);
                for l in &mut self.levels {
                    if let Some(rows) = l.what.and_then(self.ours.own).filter(|r| r.len() == l.rows.len()) {
                        l.rows = rows;
                        let _ = l.draw(&self.look);
                    }
                }
            }
            a => {
                self.chosen = Some(a);
                self.closed = true;
            }
        }
        None
    }
    /// The commands for what is shown from last time. All stays where it is, only what there is no more cannot be
    /// chosen. The answer is what is not shown.
    fn arrive(&mut self, new: Vec<Row>) -> Vec<Row> {
        let Some(l) = self.levels.first_mut() else { return new };
        let new = row::merge(&mut l.rows, new, &mut self.wanted);
        let _ = l.draw(&self.look);
        if l.lit.is_some_and(|i| matches!(l.rows[i].act, Act::Sub(Sub::Shell(..)))) {
            self.moved = Some((0, Instant::now()));
        }
        new
    }
    fn wheel(&mut self, by: i32) {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let Some(i) = self.levels.iter().rposition(|l| unsafe { PtInRect(&l.at, p) }.as_bool()) else { return };
        let l = &mut self.levels[i];
        if l.lit.is_some_and(|r| l.rows[r].step) {
            self.choose(i, by);
            return;
        }
        l.turn(by, &self.look);
        let row = l.hit(POINT { x: p.x - l.at.left, y: p.y - l.at.top }, &self.look);
        self.light(i, row);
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
                self.levels[level].reveal(i as usize, &self.look);
                return self.light(level, Some(i as usize));
            }
        }
    }
    fn key(&mut self, k: VIRTUAL_KEY) -> Option<Sub> {
        let top = self.levels.len() - 1;
        let lit = |f: fn(&Row) -> bool| self.levels[top].lit.is_some_and(|i| f(&self.levels[top].rows[i]));
        let (button, step, sub) = (lit(|r| r.button), lit(|r| r.step), lit(Row::sub));
        match k {
            VK_ESCAPE if top == 0 => self.closed = true,
            VK_LEFT if step => return self.choose(top, -1),
            VK_RIGHT if step => return self.choose(top, 1),
            VK_LEFT if button => self.step(-1),
            VK_RIGHT if button => self.step(1),
            VK_ESCAPE | VK_LEFT if top > 0 => self.keep(top),
            VK_UP => self.step(-1),
            VK_DOWN => self.step(1),
            VK_RETURN | VK_SPACE | VK_RIGHT => {
                if k == VK_RIGHT && !sub {
                    return None;
                }
                let ask = self.choose(top, 0);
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
                    let row = o.levels[level].hit(p, &o.look);
                    if m != WM_MOUSEMOVE {
                        o.light(level, row);
                        let way = row.map_or(0, |i| o.levels[level].way(i, p.x, &o.look));
                        return o.choose(level, way);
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
fn ask_for(s: Sub) {
    if let Some((n, ours)) = with(|m| (m.number, m.ours)) {
        (ours.ask)(n, s);
    }
}

/// Rows have come in for a submenu.
pub fn fill(number: u32, what: Sub, mut rows: Vec<Row>) {
    with(|m| {
        if m.number != number {
            return;
        }
        if what == Sub::More {
            rows = m.arrive(rows);
            while rows.last().is_some_and(|r| r.line) {
                rows.pop();
            }
            rows.dedup_by(|a, b| a.line && b.line);
            if rows.first().is_some_and(|r| r.line) {
                rows.remove(0);
            }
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
    // Somebody was faster than the commands.
    if let Some(Some(sub)) = with(|m| {
        let i = m.wanted.filter(|_| what == Sub::More && m.number == number)?;
        m.wanted = None;
        m.keep(1);
        m.light(0, Some(i));
        m.choose(0, 0)
    }) {
        ask_for(sub);
    }
}

/// Show a menu at a point of the screen until something is chosen or it is closed.
pub fn show(owner: HWND, number: u32, rows: Vec<Row>, at: POINT, ours: Ours) -> Option<Act> {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None).ok()?.into(), hCursor: LoadCursorW(None, IDC_ARROW).ok()?, lpszClassName: CLASS, ..Default::default() };
        // Fails if it is there already.
        RegisterClassW(&class);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut i);
        let scale = util::monitors().iter().find(|m| m.id == monitor.0 as isize).map_or(1.0, |m| m.scale);
        let mut m = Menu { number, ours, look: Look::new(scale), area: i.rcWork, levels: vec![], ready: vec![], moved: None, wanted: None, chosen: None, closed: false };
        // The pointer must not be on the first entry already.
        m.add(None, rows, RECT { left: at.x, top: at.y, right: at.x + 1, bottom: at.y });
        if m.levels.is_empty() {
            return None;
        }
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
                    WM_MOUSEWHEEL => {
                        with(|o| o.wheel(((m.wParam.0 >> 16) as i16).signum() as i32));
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
