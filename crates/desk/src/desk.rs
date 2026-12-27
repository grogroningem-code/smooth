//! What the desktop knows, and the geometry of it.
use crate::art::{Art, Label};
use crate::items::Item;
use crate::place::{self, Cell, Places};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Screen {
    pub r: RECT,
    pub picture: Option<HBITMAP>,
    pub colour: COLORREF,
}

/// What the held left button does.
pub enum Grab {
    /// Pressed here; on an icon if `true`, and not moved yet.
    Press(POINT, bool),
    /// Choosing by a frame, with what was chosen before.
    Frame(POINT, POINT, HashSet<String>),
}

/// One cell, at 96 dots per inch: the icon and three lines below it.
const CELL: (i32, i32) = (86, 112);

pub struct Desk {
    pub win: HWND,
    /// Everything below is in the coordinates of the window. This is where that is on the screen.
    pub origin: POINT,
    pub screens: Vec<Screen>,
    /// Where icons may be: the main screen without the bar.
    pub area: RECT,
    pub icon: i32,
    pub font: HFONT,
    pub line: i32,
    pub scale: f32,
    pub items: Vec<Item>,
    pub cells: Vec<Cell>,
    pub places: Places,
    pub selected: HashSet<String>,
    /// The icon the arrow keys start from.
    pub focus: Option<String>,
    /// Under the pointer.
    pub hover: Option<usize>,
    /// Under what is being dragged.
    pub hot: Option<usize>,
    pub grab: Option<Grab>,
    /// New files go next to this cell: something was dropped or made there.
    pub near: Option<Cell>,
    /// To be renamed as soon as it is there: a certain one, or whatever is new.
    pub name_next: Option<Option<String>>,
    /// Explorer's places have not been fitted to our cells yet.
    foreign: bool,
    /// The labels, each drawn when it is first seen.
    pub labels: RefCell<HashMap<usize, Option<Label>>>,
    /// Wakes the thread that lists the items.
    pub again: HANDLE,
}

pub fn inside(r: &RECT, p: POINT) -> bool {
    unsafe { PtInRect(r, p) }.as_bool()
}
fn frame(a: POINT, b: POINT) -> RECT {
    RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x) + 1, bottom: a.y.max(b.y) + 1 }
}

impl Desk {
    pub fn new(again: HANDLE) -> Self {
        let (places, foreign) = place::load();
        Desk {
            win: HWND::default(),
            origin: POINT::default(),
            screens: vec![],
            area: RECT::default(),
            icon: 48,
            font: HFONT::default(),
            line: 15,
            scale: 1.0,
            items: vec![],
            cells: vec![],
            places,
            selected: HashSet::new(),
            focus: None,
            hover: None,
            hot: None,
            grab: None,
            near: None,
            name_next: None,
            foreign,
            labels: RefCell::default(),
            again,
        }
    }
    /// Look up everything that depends on the screens. The pictures come later.
    pub fn measure(&mut self) {
        let all = smooth_platform::util::monitors();
        let Some(main) = all.iter().find(|m| m.primary) else { return };
        self.origin = POINT { x: all.iter().map(|m| m.x).min().unwrap_or(0), y: all.iter().map(|m| m.y).min().unwrap_or(0) };
        let o = self.origin;
        self.scale = main.scale;
        unsafe {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(HMONITOR(main.id as _), &mut i);
            self.area = i.rcWork;
            let _ = OffsetRect(&mut self.area, -o.x, -o.y);
            self.icon = self.px(48);
            let mut f = LOGFONTW::default();
            let dpi = (main.scale * 96.0) as u32;
            let _ = SystemParametersInfoForDpi(SPI_GETICONTITLELOGFONT.0, size_of::<LOGFONTW>() as u32, Some(&mut f as *mut _ as _), 0, dpi);
            let _ = DeleteObject(self.font.into());
            self.font = CreateFontIndirectW(&f);
            let dc = GetDC(None);
            let old = SelectObject(dc, self.font.into());
            let mut m = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut m);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            self.line = m.tmHeight;
            self.labels.borrow_mut().clear();
        }
    }
    pub fn grid(&self) -> Cell {
        let n = |len: i32, cell: i32| (len / ((cell as f32 * self.scale) as i32).max(1)).max(1);
        (n(self.area.right - self.area.left, CELL.0), n(self.area.bottom - self.area.top, CELL.1))
    }
    pub fn cell_rect(&self, (c, r): Cell) -> RECT {
        let (cols, rows) = self.grid();
        let a = &self.area;
        let x = |c: i32| a.left + (a.right - a.left) * c / cols;
        let y = |r: i32| a.top + (a.bottom - a.top) * r / rows;
        // Room between two chosen neighbours.
        RECT { left: x(c) + 2, top: y(r) + 2, right: x(c + 1) - 2, bottom: y(r + 1) - 2 }
    }
    pub fn cell_at(&self, p: POINT) -> Cell {
        let (cols, rows) = self.grid();
        let a = &self.area;
        let n = |v: i32, from: i32, to: i32, n: i32| ((v - from) * n / (to - from).max(1)).clamp(0, n - 1);
        (n(p.x, a.left, a.right, cols), n(p.y, a.top, a.bottom, rows))
    }
    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale) as i32
    }
    pub fn icon_at(&self, cell: RECT) -> (i32, i32) {
        ((cell.left + cell.right - self.icon) / 2, cell.top + self.px(8))
    }
    /// Whole lines only.
    pub fn label(&self, cell: RECT) -> RECT {
        let top = self.icon_at(cell).1 + self.icon + self.px(4);
        let lines = ((cell.bottom - self.px(2) - top) / self.line.max(1)).max(1);
        RECT { left: cell.left + self.px(3), top, right: cell.right - self.px(3), bottom: top + lines * self.line }
    }
    /// The icon at a point: on its picture or its first two lines, so that there is room between them for a frame.
    pub fn hit(&self, p: POINT) -> Option<usize> {
        (0..self.items.len()).rev().find(|i| {
            let r = self.cell_rect(self.cells[*i]);
            let (x, y) = self.icon_at(r);
            let l = self.label(r);
            inside(&RECT { left: x, top: y, right: x + self.icon, bottom: l.top }, p) || inside(&RECT { bottom: l.bottom.min(l.top + 2 * self.line), ..l }, p)
        })
    }
    pub fn index(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|i| i.key == key)
    }
    pub fn chosen(&self) -> Vec<usize> {
        (0..self.items.len()).filter(|i| self.selected.contains(&self.items[*i].key)).collect()
    }

    pub fn marquee(&self) -> Option<RECT> {
        match &self.grab {
            Some(Grab::Frame(a, b, _)) => Some(frame(*a, *b)),
            _ => None,
        }
    }
    pub fn choose_framed(&mut self) {
        let Some(Grab::Frame(a, b, before)) = &self.grab else { return };
        let (f, mut now, mut both) = (frame(*a, *b), before.clone(), RECT::default());
        for (i, item) in self.items.iter().enumerate() {
            let c = self.cell_rect(self.cells[i]);
            let (x, y) = self.icon_at(c);
            let seen = RECT { left: x, top: y, right: x + self.icon, bottom: self.label(c).top + self.line };
            if unsafe { IntersectRect(&mut both, &seen, &f) }.as_bool() {
                now.insert(item.key.clone());
            }
        }
        self.selected = now;
    }

    /// How much each icon is lit up: chosen, under the pointer, or both.
    pub fn lights(&self) -> Vec<u8> {
        let one = |(i, item): (usize, &Item)| self.selected.contains(&item.key) as u8 * 2 + (self.hover == Some(i) || self.hot == Some(i)) as u8;
        self.items.iter().enumerate().map(one).collect()
    }
    /// The picture and the name of an icon, whose cell begins there.
    pub fn draw(&self, a: &mut Art, i: usize, cell: RECT) {
        let item = &self.items[i];
        let (x, y) = self.icon_at(cell);
        for i in [&item.icon, &item.arrow].into_iter().flatten() {
            let _ = unsafe { DrawIconEx(a.dc(), x, y, i.0, self.icon, self.icon, 0, None, DI_NORMAL) };
        }
        let r = self.label(cell);
        let mut labels = self.labels.borrow_mut();
        if let Some(l) = labels.entry(i).or_insert_with(|| Label::new(&item.name, self.font, r.right - r.left, r.bottom - r.top)) {
            a.label(l, r.left, r.top);
        }
    }
    /// What is dragged, as it lies on the desktop, and where in it the pointer is. Nothing that is far away.
    pub fn dragged(&self, from: POINT) -> Option<(Art, POINT)> {
        let far = self.px(500);
        let near = |r: &RECT| (r.left - from.x).abs() < far && (r.top - from.y).abs() < far;
        let all: Vec<(usize, RECT)> = (0..self.items.len()).filter(|i| self.selected.contains(&self.items[*i].key)).map(|i| (i, self.cell_rect(self.cells[i]))).filter(|(_, r)| near(r)).collect();
        let x = all.iter().map(|(_, r)| r.left).min()?;
        let y = all.iter().map(|(_, r)| r.top).min()?;
        let (w, h) = (all.iter().map(|(_, r)| r.right).max()? - x, all.iter().map(|(_, r)| r.bottom).max()? - y);
        let mut a = Art::new(w, h).ok()?;
        for (i, r) in all {
            self.draw(&mut a, i, RECT { left: r.left - x, top: r.top - y, right: r.right - x, bottom: r.bottom - y });
        }
        Some((a, POINT { x: from.x - x, y: from.y - y }))
    }
    pub fn arrange(&mut self) {
        let names: Vec<String> = self.items.iter().map(|i| i.key.clone()).collect();
        let grid = self.grid();
        if std::mem::take(&mut self.foreign) {
            place::spread(&mut self.places, grid.0);
        }
        self.cells = place::arrange(&names, &mut self.places, grid, self.near);
    }
    /// The answer is the one to be renamed now.
    pub fn set_items(&mut self, items: Vec<Item>) -> Option<String> {
        let before = self.places.clone();
        let there: HashSet<&String> = items.iter().map(|i| &i.key).collect();
        self.places.retain(|k, _| there.contains(k));
        self.selected.retain(|k| there.contains(k));
        let first = self.items.is_empty();
        let new = items.iter().find(|i| !first && !before.contains_key(&i.key)).map(|i| i.key.clone());
        self.items = items;
        self.labels.borrow_mut().clear();
        (self.hover, self.hot) = (None, None);
        self.arrange();
        if self.places != before {
            place::save(&self.places);
        }
        let new = new?;
        self.near = None;
        let name = self.name_next.take()?.unwrap_or(new);
        self.index(&name)?;
        self.selected = [name.clone()].into();
        self.focus = Some(name.clone());
        Some(name)
    }
    /// Move the chosen icons by as many cells as the pointer went.
    pub fn move_chosen(&mut self, from: POINT, to: POINT) {
        let (a, b) = (self.cell_at(from), self.cell_at(to));
        if a == b {
            return;
        }
        self.cells = place::shift(&self.cells, &self.chosen(), (b.0 - a.0, b.1 - a.1), self.grid());
        // What is seen now is what counts, also on a smaller screen.
        self.places = self.items.iter().map(|i| i.key.clone()).zip(self.cells.iter().copied()).collect();
        place::save(&self.places);
    }
}
