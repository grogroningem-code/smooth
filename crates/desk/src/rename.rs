//! Giving things another name, in a field where their name is.
use crate::input::{redraw, refresh};
use crate::items::{self, Item, Pidl};
use crate::with;
use std::cell::{Cell, RefCell};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static FIELD: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static ITEM: RefCell<Option<Item>> = const { RefCell::new(None) };
}

pub fn rename(win: HWND) {
    let found = with(|d| {
        let i = d.focus.as_ref().and_then(|k| d.index(k))?;
        let l = d.label(d.cell_rect(d.cells[i]));
        Some((d.items[i].clone(), RECT { bottom: l.top + d.line + 6, ..l }, d.font))
    });
    let Some((item, r, font)) = found else { return };
    let Some(name) = items::editable(&item.pidl) else { return };
    unsafe {
        let style = WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE((ES_AUTOHSCROLL | ES_CENTER) as u32);
        let Ok(e) = CreateWindowExW(Default::default(), w!("EDIT"), &HSTRING::from(&name), style, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(win), None, None, None) else { return };
        SendMessageW(e, WM_SETFONT, Some(WPARAM(font.0 as _)), None);
        // Up to the ending, which is rarely meant to change.
        let end = name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len());
        SendMessageW(e, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(name[..end].encode_utf16().count() as _)));
        FIELD.set(e);
        ITEM.set(Some(item));
        let _ = SetFocus(Some(e));
    }
}
/// Enter and Escape while a name is typed.
pub fn key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN || m.hwnd.is_invalid() || m.hwnd != FIELD.get() {
        return false;
    }
    match VIRTUAL_KEY(m.wParam.0 as u16) {
        VK_RETURN => end_rename(true),
        VK_ESCAPE => end_rename(false),
        _ => return false,
    }
    true
}
pub fn end_rename(keep: bool) {
    // Closing the field takes the focus from it, which leads here again.
    let e = FIELD.replace(HWND::default());
    let Some(item) = ITEM.take().filter(|_| !e.is_invalid()) else { return };
    unsafe {
        let mut b = [0u16; 512];
        GetWindowTextW(e, &mut b);
        let _ = DestroyWindow(e);
        let win = with(|d| d.win);
        redraw(win);
        let name = smooth_platform::util::text(&b);
        if !keep || name.trim().is_empty() || items::editable(&item.pidl).as_ref() == Some(&name) {
            return;
        }
        let Ok(f) = items::folder() else { return };
        let mut new = std::ptr::null_mut();
        // If it cannot be done, the shell says why.
        if f.SetNameOf(Some(win), item.pidl.0, &HSTRING::from(name), SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FOREDITING.0), Some(&mut new)).is_ok() && !new.is_null() {
            let new = Pidl(new);
            if let Some(k) = items::key(&f, new.0) {
                // It keeps its place.
                with(|d| {
                    if let Some(c) = d.places.get(&item.key).copied() {
                        d.places.insert(k.clone(), c);
                    }
                    d.selected = [k.clone()].into();
                    d.focus = Some(k);
                });
            }
        }
        refresh();
    }
}
