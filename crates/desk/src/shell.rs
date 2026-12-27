//! The menus of the shell: what other programs have put in there, and the commands behind the keys. Never shown
//! themselves, see `popup`. Except for `object` all of it runs on the thread of `work`.
use crate::art::Image;
use crate::items::{self, Pidl};
use crate::row::{Act, Row, Sub};
use crate::{send, work, ROWS};
use smooth_platform::util;
use std::cell::RefCell;
use std::ffi::CString;
use std::rc::Rc;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// An object of the shell for some icons together, or for the desktop itself if there are none.
pub fn object<T: Interface>(win: HWND, p: &[Arc<Pidl>]) -> Result<T> {
    unsafe {
        let f = items::folder()?;
        if p.is_empty() {
            return f.CreateViewObject(win);
        }
        let ids: Vec<*const ITEMIDLIST> = p.iter().map(|p| p.0 as _).collect();
        f.GetUIObjectOf(win, &ids, None)
    }
}

const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;

/// A menu that has been filled.
struct Filled {
    c: IContextMenu,
    m: HMENU,
    win: HWND,
}
impl Drop for Filled {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.m) };
    }
}
/// An entry of the menu: by its number in there, or by its name.
enum Entry<'a> {
    Number(u32),
    Name(&'a str),
}
impl Filled {
    fn new(win: isize, p: &[Arc<Pidl>], how: u32) -> Result<Filled> {
        unsafe {
            let win = util::hwnd(win);
            let new = Filled { c: object(win, p)?, m: CreatePopupMenu()?, win };
            new.c.QueryContextMenu(new.m, 0, FIRST, LAST, how).ok()?;
            Ok(new)
        }
    }
    fn invoke(&self, what: Entry) -> Result<()> {
        unsafe {
            // Programs started from here work in this folder, as they do from Explorer.
            let dir = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).map(util::take).unwrap_or_default();
            let name = if let Entry::Name(n) = what { n } else { "" };
            // Everything twice, for old programs and for new ones.
            let (name8, name16) = (CString::new(name).unwrap_or_default(), HSTRING::from(name));
            let (dir8, dir16) = (CString::new(dir.as_str()).unwrap_or_default(), HSTRING::from(&dir));
            let (verb8, verb16) = match what {
                Entry::Number(n) => (PCSTR(n as usize as _), PCWSTR(n as usize as _)),
                Entry::Name(_) => (PCSTR(name8.as_ptr() as _), PCWSTR(name16.as_ptr())),
            };
            let down = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            let mut mask = CMIC_MASK_PTINVOKE | SEE_MASK_UNICODE;
            if down(VK_SHIFT) {
                mask |= CMIC_MASK_SHIFT_DOWN;
            }
            if down(VK_CONTROL) {
                mask |= CMIC_MASK_CONTROL_DOWN;
            }
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            let i = CMINVOKECOMMANDINFOEX {
                cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: mask,
                hwnd: self.win,
                lpVerb: verb8,
                lpVerbW: verb16,
                lpDirectory: PCSTR(dir8.as_ptr() as _),
                lpDirectoryW: PCWSTR(dir16.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: at,
                ..Default::default()
            };
            self.c.InvokeCommand(&i as *const _ as *const _)
        }
    }
    /// Submenus are only filled once somebody wants to see them.
    fn fill(&self, m: HMENU, at: u32) {
        if let Ok(c) = self.c.cast::<IContextMenu2>() {
            let _ = unsafe { c.HandleMenuMsg(WM_INITMENUPOPUP, WPARAM(m.0 as _), LPARAM(at as _)) };
        }
    }
    fn verb(&self, id: u32) -> String {
        let mut v = [0u16; 64];
        if (FIRST..=LAST).contains(&id) {
            let _ = unsafe { self.c.GetCommandString((id - FIRST) as usize, GCS_VERBW, None, PSTR(v.as_mut_ptr() as _), v.len() as u32) };
        }
        util::text(&v)
    }
    /// The entries of a menu, each with the name of its command.
    fn read(&self, m: HMENU) -> Vec<(String, Row)> {
        let one = |i: i32| unsafe {
            let mut t = [0u16; 260];
            let mask = MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING | MIIM_BITMAP;
            let mut x = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: mask, dwTypeData: PWSTR(t.as_mut_ptr()), cch: t.len() as u32, ..Default::default() };
            GetMenuItemInfoW(m, i as u32, true, &mut x).ok()?;
            if x.fType.contains(MFT_SEPARATOR) {
                return Some((String::new(), Row::line()));
            }
            let (text, keys) = plain(&util::text(&t));
            if text.is_empty() {
                return None;
            }
            // Not one of the numbers they were given.
            if x.hSubMenu.is_invalid() && !(FIRST..=LAST).contains(&x.wID) {
                return None;
            }
            let act = if x.hSubMenu.is_invalid() { Act::Shell(x.wID) } else { Act::Sub(Sub::Shell(x.hSubMenu.0 as isize, i as u32)) };
            let mut row = Row::new('\0', &text, &keys, act);
            row.on = !x.fState.contains(MFS_DISABLED);
            row.checked = x.fState.contains(MFS_CHECKED);
            // Small numbers stand for marks of Windows.
            row.image = Some(x.hbmpItem).filter(|b| (b.0 as isize).unsigned_abs() > 32).and_then(Image::of).map(Arc::new);
            Some((self.verb(x.wID), row))
        };
        (0..unsafe { GetMenuItemCount(Some(m)) }).filter_map(one).collect()
    }
    /// The menu that makes new files is known by its first entry.
    fn new_files(&self) -> Option<HMENU> {
        (0..unsafe { GetMenuItemCount(Some(self.m)) }).find_map(|i| {
            let s = unsafe { GetSubMenu(self.m, i) };
            if s.is_invalid() {
                return None;
            }
            self.fill(s, i as u32);
            (0..3).any(|i| self.verb(unsafe { GetMenuItemID(s, i) }).eq_ignore_ascii_case("NewFolder")).then_some(s)
        })
    }
}
/// The text of an entry without the marks for the underlined letter, and the keys that stand behind it.
fn plain(t: &str) -> (String, String) {
    let (t, keys) = t.split_once('\t').unwrap_or((t, ""));
    (t.replace("&&", "\0").replace('&', "").replace('\0', "&").trim().to_string(), keys.to_string())
}
/// Lines only between entries, and never two.
fn tidy(rows: Vec<Row>) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for r in rows {
        if !r.line || out.last().is_some_and(|l| !l.line) {
            out.push(r);
        }
    }
    out.pop_if(|l| l.line);
    out
}

/// What our own part of the menu has already.
const OURS: [&str; 15] = ["open", "openas", "opencontaining", "runas", "cut", "copy", "paste", "delete", "rename", "properties", "display", "personalize", "empty", "link", "pastelink"];

thread_local! {
    /// For the menu that is open.
    static MENU: RefCell<Option<(u32, Rc<Filled>)>> = const { RefCell::new(None) };
}
/// Rows for the menu that is open. The number tells whether it still is the one that asked.
pub type Rows = (u32, Sub, Vec<Row>);

/// Ask all programs for their entries. That takes up to half a second.
pub fn begin(win: isize, menu: u32, p: Vec<Arc<Pidl>>) {
    work::run(move || {
        let Ok(new) = Filled::new(win, &p, CMF_NORMAL | CMF_CANRENAME) else {
            return [Sub::New, Sub::More].into_iter().for_each(|s| send(win, ROWS, (menu, s, vec![]) as Rows));
        };
        // But a list of programs to open it with is more than we have.
        let kept = |(verb, r): &(String, Row)| r.sub() || !OURS.iter().any(|o| verb.eq_ignore_ascii_case(o));
        let mut rows: Vec<Row> = new.read(new.m).into_iter().filter(kept).map(|(_, r)| r).collect();
        if p.is_empty() {
            if let Some(m) = new.new_files() {
                let made = new.read(m).into_iter().filter(|(v, _)| !v.eq_ignore_ascii_case("NewFolder")).map(|(_, r)| match r.act {
                    Act::Shell(id) => Row { act: Act::NewFile(id), ..r },
                    _ => r,
                });
                let made = made.collect();
                rows.retain(|r| !matches!(r.act, Act::Sub(Sub::Shell(s, _)) if s == m.0 as isize));
                send(win, ROWS, (menu, Sub::New, tidy(made)) as Rows);
            }
        }
        send(win, ROWS, (menu, Sub::More, tidy(rows)) as Rows);
        // Other programs may have let the next one pass meanwhile.
        MENU.with_borrow_mut(|m| {
            if m.as_ref().is_none_or(|m| m.0 < menu) {
                *m = Some((menu, Rc::new(new)));
            }
        });
    });
}
pub fn submenu(win: isize, menu: u32, m: isize, at: u32) {
    work::run(move || {
        // Not borrowed meanwhile: other jobs may run in between.
        let Some(c) = MENU.with_borrow(|c| c.as_ref().filter(|c| c.0 == menu).map(|c| c.1.clone())) else { return };
        let h = HMENU(m as _);
        c.fill(h, at);
        send(win, ROWS, (menu, Sub::Shell(m, at), tidy(c.read(h).into_iter().map(|(_, r)| r).collect())) as Rows);
    });
}
/// The menu is closed; do what was chosen, if it is one of these.
pub fn end(chosen: Option<u32>) {
    work::run(move || {
        // Not borrowed meanwhile: a dialog may be open for long.
        if let (Some((_, c)), Some(id)) = (MENU.take(), chosen) {
            let _ = c.invoke(Entry::Number(id - FIRST));
        }
    });
}

/// Do what an entry of the menu does: `copy`, `cut`, `paste`, `delete`, `properties`. Whatever goes wrong the shell
/// itself tells the user.
pub fn verb(win: isize, p: Vec<Arc<Pidl>>, verb: &'static str) {
    work::run(move || {
        // The shell knows its own commands without asking everybody else.
        let quick = Filled::new(win, &p, CMF_DEFAULTONLY).and_then(|c| c.invoke(Entry::Name(verb)));
        // Never asks twice whether to delete.
        if verb != "delete" && quick.is_err_and(|e| e.code() != HRESULT::from_win32(ERROR_CANCELLED.0)) {
            let _ = Filled::new(win, &p, CMF_NORMAL).and_then(|c| c.invoke(Entry::Name(verb)));
        }
    });
}
/// What a double click does.
pub fn open(win: isize, p: Arc<Pidl>) {
    work::run(move || {
        let Ok(c) = Filled::new(win, &[p], CMF_DEFAULTONLY) else { return };
        let id = unsafe { GetMenuDefaultItem(c.m, 0, GET_MENU_DEFAULT_ITEM_FLAGS(0)) };
        if id != u32::MAX {
            let _ = c.invoke(Entry::Number(id - FIRST));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_lose_their_marks() {
        assert_eq!(plain("Rena&me\tF2"), ("Rename".into(), "F2".into()));
        assert_eq!(plain("Display && Eye &Comfort").0, "Display & Eye Comfort");
    }
    #[test]
    fn lines_are_only_between() {
        let r = |n: &str| if n.is_empty() { Row::line() } else { Row::new('\0', n, "", Act::Shell(1)) };
        let t = tidy(["", "a", "", "", "b", ""].map(r).into());
        assert_eq!(t.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["a", "", "b"]);
        assert!(tidy(vec![r("")]).is_empty());
    }
}
