//! The mouse and the keyboard.
use crate::desk::{self, Desk, Grab};
use crate::items::{Item, Pidl};
use crate::place::Cell;
use crate::rename::{self, end_rename};
use crate::row::Act;
use crate::{drag, menu, shell, with};
use smooth_platform::util;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn redraw(win: HWND) {
    let _ = unsafe { InvalidateRect(Some(win), None, false) };
}
pub fn refresh() {
    let again = with(|d| d.again);
    let _ = unsafe { SetEvent(again) };
}
fn point(l: LPARAM) -> POINT {
    POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 }
}
fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Do something that may change what is lit up, and draw just that again.
pub fn change<T>(win: HWND, f: impl FnOnce(&mut Desk) -> T) -> T {
    with(|d| {
        let (lights, frame) = (d.lights(), d.marquee());
        let out = f(d);
        let again = |r: RECT| unsafe {
            let _ = InvalidateRect(Some(win), Some(&r), false);
        };
        for (i, (old, new)) in lights.iter().zip(d.lights()).enumerate() {
            if *old != new {
                again(d.cell_rect(d.cells[i]));
            }
        }
        // Only where it has grown or shrunk: the rest of it stays as it is.
        let now = d.marquee();
        if frame != now {
            unsafe {
                let [old, new] = [frame, now].map(|r| CreateRectRgnIndirect(&r.unwrap_or_default()));
                CombineRgn(Some(old), Some(old), Some(new), RGN_XOR);
                let _ = InvalidateRgn(win, Some(old), false);
                let _ = DeleteObject(old.into());
                let _ = DeleteObject(new.into());
            }
        }
        out
    })
}
fn chosen() -> Vec<Arc<Pidl>> {
    chosen_items().into_iter().map(|i| i.pidl).collect()
}
fn chosen_items() -> Vec<Item> {
    with(|d| {
        let mut v = d.chosen();
        // The shell takes the first one for the one that was clicked.
        v.sort_by_key(|i| d.focus.as_ref() != Some(&d.items[*i].key));
        v.into_iter().map(|i| d.items[i].clone()).collect()
    })
}

pub fn message(win: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match m {
        WM_LBUTTONDOWN => press(win, point(l)),
        WM_MOUSEMOVE => moved(win, point(l)),
        WM_LBUTTONUP => release(win, point(l)),
        WM_CAPTURECHANGED => {
            change(win, |d| d.grab = None);
        }
        WM_LBUTTONDBLCLK => {
            let i = with(|d| d.hit(point(l)).map(|i| d.items[i].pidl.clone()));
            if let Some(i) = i {
                shell::open(util::id(win), i);
            }
        }
        WM_MOUSELEAVE => change(win, |d| d.hover = None),
        WM_RBUTTONDOWN => {
            end_rename(true);
            let _ = unsafe { SetFocus(Some(win)) };
            change(win, |d| {
                let key = d.hit(point(l)).map(|i| d.items[i].key.clone());
                if key.as_ref().is_none_or(|k| !d.selected.contains(k)) {
                    d.selected = key.iter().cloned().collect();
                }
                d.focus = key;
            });
        }
        WM_CONTEXTMENU => context(win, l),
        WM_KEYDOWN => return key(win, VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
        // With Alt.
        WM_SYSKEYDOWN if w.0 == VK_RETURN.0 as usize => shell::verb(util::id(win), chosen(), "properties"),
        WM_COMMAND if (w.0 >> 16) as u32 == EN_KILLFOCUS => end_rename(true),
        _ => return None,
    }
    Some(LRESULT(0))
}

fn press(win: HWND, p: POINT) {
    end_rename(true);
    unsafe {
        let _ = SetFocus(Some(win));
        SetCapture(win);
    }
    let more = down(VK_CONTROL) || down(VK_SHIFT);
    change(win, |d| {
        (d.near, d.name_next) = (None, None);
        let hit = d.hit(p).map(|i| d.items[i].key.clone());
        let already = hit.as_ref().is_some_and(|k| d.selected.contains(k));
        // One of several stays with them: they may be about to be dragged together.
        if !more && !already {
            d.selected.clear();
        }
        if let Some(k) = &hit {
            if more && already {
                d.selected.remove(k);
            } else {
                d.selected.insert(k.clone());
            }
        }
        d.grab = Some(Grab::Press(p, hit.is_some()));
        d.focus = hit;
    });
}
fn moved(win: HWND, p: POINT) {
    let far = |a: POINT| unsafe { (p.x - a.x).abs() > GetSystemMetrics(SM_CXDRAG) || (p.y - a.y).abs() > GetSystemMetrics(SM_CYDRAG) };
    let from = change(win, |d| {
        if d.hover.is_none() {
            // Says when the pointer has gone elsewhere.
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: win, dwHoverTime: 0 };
            let _ = unsafe { TrackMouseEvent(&mut t) };
        }
        d.hover = d.hit(p);
        match d.grab.take() {
            Some(Grab::Press(from, true)) if far(from) && !d.selected.is_empty() => return Some(from),
            Some(Grab::Press(from, false)) if far(from) => d.grab = Some(Grab::Frame(from, p, d.selected.clone())),
            Some(Grab::Frame(from, _, before)) => d.grab = Some(Grab::Frame(from, p, before)),
            other => d.grab = other,
        }
        if d.marquee().is_some() {
            d.choose_framed();
        }
        None
    });
    if let Some(from) = from {
        let _ = unsafe { ReleaseCapture() };
        drag::start(win, &chosen(), from);
    }
}
fn release(win: HWND, p: POINT) {
    let more = down(VK_CONTROL) || down(VK_SHIFT);
    change(win, |d| {
        if let Some(Grab::Press(_, true)) = d.grab.take() {
            if !more {
                d.selected = d.hit(p).map(|i| d.items[i].key.clone()).into_iter().collect();
            }
        }
    });
    let _ = unsafe { ReleaseCapture() };
}

fn all(win: HWND) {
    change(win, |d| d.selected = d.items.iter().map(|i| i.key.clone()).collect());
}
fn context(win: HWND, l: LPARAM) {
    let mut at = point(l);
    // From the keyboard: on the chosen icon.
    if l.0 as i32 == -1 {
        at = with(|d| {
            let c = d.focus.as_ref().and_then(|k| d.index(k)).map_or(d.area, |i| d.cell_rect(d.cells[i]));
            POINT { x: (c.left + c.right) / 2 + d.origin.x, y: (c.top + c.bottom) / 2 + d.origin.y }
        });
    }
    let p = chosen_items();
    if p.is_empty() {
        with(|d| d.near = Some(d.cell_at(POINT { x: at.x - d.origin.x, y: at.y - d.origin.y })));
    }
    match menu::show(win, &p, at) {
        Some(Act::Rename) => rename::rename(win),
        Some(Act::Refresh) => refresh(),
        Some(Act::SelectAll) => all(win),
        Some(Act::Sort(by)) => {
            let items = with(|d| d.items.clone());
            let order = desk::order(&items, by);
            with(|d| d.sort(&order));
            redraw(win);
        }
        Some(Act::Unsort) => {
            with(|d| d.unsort());
            redraw(win);
        }
        Some(Act::NewFolder) => {
            let name = menu::new_folder();
            with(|d| d.name_next = name.map(Some));
        }
        Some(Act::NewFile(_)) => with(|d| d.name_next = Some(None)),
        _ => {}
    }
}

fn key(win: HWND, k: VIRTUAL_KEY) -> bool {
    let (id, ctrl) = (util::id(win), down(VK_CONTROL));
    let some = with(|d| {
        d.name_next = None;
        !d.selected.is_empty()
    });
    match k {
        VK_RETURN => chosen().into_iter().for_each(|i| shell::open(id, i)),
        VK_DELETE if some => shell::verb(id, chosen(), "delete"),
        VK_F2 => rename::rename(win),
        VK_F5 => refresh(),
        VK_ESCAPE => change(win, |d| d.selected.clear()),
        VK_A if ctrl => all(win),
        VK_C if ctrl && some => shell::verb(id, chosen(), "copy"),
        VK_X if ctrl && some => shell::verb(id, chosen(), "cut"),
        VK_V if ctrl => shell::verb(id, vec![], "paste"),
        VK_LEFT => step(win, (-1, 0)),
        VK_RIGHT => step(win, (1, 0)),
        VK_UP => step(win, (0, -1)),
        VK_DOWN => step(win, (0, 1)),
        _ => return false,
    }
    true
}
/// Choose the next icon in a direction, preferably straight ahead.
fn step(win: HWND, by: Cell) {
    change(win, |d| {
        let at = d.focus.as_ref().and_then(|k| d.index(k)).map(|i| d.cells[i]);
        let far = |c: &Cell| {
            let Some(at) = at else { return Some(c.0 * 100 + c.1) };
            let (x, y) = (c.0 - at.0, c.1 - at.1);
            let (along, aside) = (x * by.0 + y * by.1, (x * by.1 + y * by.0).abs());
            (along > 0).then_some(along + aside * 3)
        };
        let next = d.cells.iter().enumerate().filter_map(|(i, c)| Some((far(c)?, i))).min();
        if let Some((_, i)) = next {
            let k = d.items[i].key.clone();
            if !down(VK_SHIFT) {
                d.selected.clear();
            }
            d.selected.insert(k.clone());
            d.focus = Some(k);
        }
    });
}
