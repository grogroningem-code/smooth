//! Dragging files to the desktop, away from it and around on it. The shell knows what is to be done with them.
use crate::items::Pidl;
use crate::{input, shell, with};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

thread_local! {
    /// Where the drag of our own icons has started.
    static OURS: Cell<Option<POINT>> = const { Cell::new(None) };
}

/// An icon that takes files, or the desktop, and what the shell does with files there.
struct Over {
    hit: Option<usize>,
    on_icon: bool,
    target: Option<IDropTarget>,
}

#[implement(IDropTarget)]
struct Target {
    win: HWND,
    data: RefCell<Option<IDataObject>>,
    over: RefCell<Option<Over>>,
    /// Draws the dragged picture under the pointer.
    helper: Option<IDropTargetHelper>,
}

fn here(win: HWND, pt: &POINTL) -> POINT {
    let mut p = POINT { x: pt.x, y: pt.y };
    let _ = unsafe { ScreenToClient(win, &mut p) };
    p
}

impl Target {
    /// Turn to what is under the pointer now.
    fn turn(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, offered: DROPEFFECT) {
        let p = here(self.win, pt);
        let (hit, pidl) = with(|d| {
            // Not onto what is being dragged.
            let i = d.hit(p).filter(|i| OURS.get().is_none() || !d.selected.contains(&d.items[*i].key));
            (i, i.map(|i| d.items[i].pidl.clone()))
        });
        if self.over.borrow().as_ref().is_some_and(|o| o.hit == hit) {
            return;
        }
        self.leave();
        let icon = pidl.and_then(|p| shell::object::<IDropTarget>(self.win, &[p]).ok());
        let on_icon = icon.is_some();
        let target = icon.or_else(|| shell::object(self.win, &[]).ok());
        if let (Some(t), Some(d)) = (&target, &*self.data.borrow()) {
            let mut e = offered;
            let _ = unsafe { t.DragEnter(d, keys, *pt, &mut e) };
        }
        *self.over.borrow_mut() = Some(Over { hit, on_icon, target });
        self.light(hit.filter(|_| on_icon));
    }
    /// What a drop at this point would do.
    fn ask(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, offered: DROPEFFECT) -> DROPEFFECT {
        self.turn(keys, pt, offered);
        match &*self.over.borrow() {
            Some(o) if OURS.get().is_some() && !o.on_icon => DROPEFFECT_MOVE,
            Some(Over { target: Some(t), .. }) => {
                let mut e = offered;
                match unsafe { t.DragOver(keys, *pt, &mut e) } {
                    Ok(()) => e,
                    Err(_) => DROPEFFECT_NONE,
                }
            }
            _ => DROPEFFECT_NONE,
        }
    }
    fn light(&self, hot: Option<usize>) {
        input::change(self.win, |d| d.hot = hot);
    }
    fn leave(&self) {
        if let Some(Over { target: Some(t), .. }) = self.over.take() {
            let _ = unsafe { t.DragLeave() };
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        self.data.replace(d.cloned());
        unsafe {
            *out = self.ask(keys, pt, *out);
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(self.win, d, &POINT { x: pt.x, y: pt.y }, *out);
            }
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.ask(keys, pt, *out);
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, *out);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = &self.helper {
            let _ = unsafe { h.DragLeave() };
        }
        self.leave();
        self.light(None);
        self.data.take();
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let offered = *out;
            *out = self.ask(keys, pt, offered);
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, *out);
            }
            let p = here(self.win, pt);
            self.light(None);
            self.data.take();
            if let Some(from) = OURS.get().filter(|_| self.over.borrow().as_ref().is_some_and(|o| !o.on_icon)) {
                self.leave();
                with(|d| d.move_chosen(from, p));
                let _ = InvalidateRect(Some(self.win), None, false);
                // Nothing for the source to do: the files have not moved.
                *out = DROPEFFECT_NONE;
                return Ok(());
            }
            let Some(Over { target: Some(t), on_icon, .. }) = self.over.take() else { return Ok(()) };
            if !on_icon {
                with(|d| d.near = Some(d.cell_at(p)));
            }
            *out = offered;
            match d.as_ref() {
                Some(d) => t.Drop(d, keys, *pt, out),
                None => t.DragLeave(),
            }
        }
    }
}

pub fn accept(win: HWND) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, data: RefCell::default(), over: RefCell::default(), helper }.into();
        let _ = RegisterDragDrop(win, &t);
    }
}
/// Drag some icons until the button is released.
pub fn start(win: HWND, p: &[Arc<Pidl>], from: POINT) {
    unsafe {
        let Ok(d) = shell::object::<IDataObject>(win, p) else { return };
        // The icons themselves. The shell would take a large picture of the first one.
        if let Some((a, at)) = with(|d| d.dragged(from)) {
            let size = SIZE { cx: a.w, cy: a.h };
            let i = SHDRAGIMAGE { sizeDragImage: size, ptOffset: at, hbmpDragImage: a.bitmap(), crColorKey: COLORREF(u32::MAX) };
            let r = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).and_then(|h| h.InitializeFromBitmap(&i, &d));
            if r.is_err() {
                let _ = DeleteObject(i.hbmpDragImage.into());
            }
        }
        OURS.set(Some(from));
        let _ = SHDoDragDrop(Some(win), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
        OURS.set(None);
    }
}
