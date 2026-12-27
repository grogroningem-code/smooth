//! What is on the desktop, as the shell has it: files of the user and of everybody, and the Recycle Bin and its like.
use crate::icon::{self, Icon};
use smooth_platform::util;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::SystemServices::SFGAO_LINK;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::Common::*;
use windows::Win32::UI::Shell::*;

/// The shell's name for a thing on the desktop.
pub struct Pidl(pub *mut ITEMIDLIST);
// Plain memory that nobody changes.
unsafe impl Send for Pidl {}
unsafe impl Sync for Pidl {}
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}

#[derive(Clone)]
pub struct Item {
    pub pidl: Arc<Pidl>,
    /// Its file name, or `::{...}`: what the shell can find it by.
    pub key: String,
    pub name: String,
    pub icon: Option<Arc<Icon>>,
    /// Drawn over it.
    pub arrow: Option<Arc<Icon>>,
}

pub fn folder() -> Result<IShellFolder> {
    unsafe { SHGetDesktopFolder() }
}
fn name(f: &IShellFolder, p: *const ITEMIDLIST, how: SHGDNF) -> Option<String> {
    unsafe {
        let mut r = STRRET::default();
        f.GetDisplayNameOf(p, how, &mut r).ok()?;
        let mut s = PWSTR::null();
        StrRetToStrW(&mut r, Some(p), &mut s).ok()?;
        Some(util::take(s))
    }
}
pub fn key(f: &IShellFolder, p: *const ITEMIDLIST) -> Option<String> {
    name(f, p, SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FORPARSING.0))
}
/// What to change when it is given another name.
pub fn editable(p: &Pidl) -> Option<String> {
    name(&folder().ok()?, p.0, SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FOREDITING.0))
}

pub fn path(f: &IShellFolder, p: *const ITEMIDLIST) -> Option<String> {
    name(f, p, SHGDN_FORPARSING)
}

pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
/// Of the things that are no files Windows shows the Recycle Bin and those the user has asked for.
fn wanted(key: &str) -> bool {
    let Some(id) = key.strip_prefix("::") else { return true };
    let hidden = util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel", id);
    hidden.unwrap_or(!key.eq_ignore_ascii_case(BIN) as u32) == 0
}

pub fn list(size: u32) -> Result<Vec<Item>> {
    let advanced = |n| util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", n) == Some(1);
    unsafe {
        let f = folder()?;
        let mut how = SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0;
        if advanced("Hidden") {
            how |= SHCONTF_INCLUDEHIDDEN.0;
            if advanced("ShowSuperHidden") {
                how |= SHCONTF_INCLUDESUPERHIDDEN.0;
            }
        }
        let mut all = None;
        f.EnumObjects(HWND::default(), how as u32, &mut all).ok()?;
        let mut out = vec![];
        // For what has none of its own, and what is laid over shortcuts.
        let (paper, arrow) = (icon::stock(0, None, size), icon::stock(-30, Some("29"), size));
        let Some(all) = all else { return Ok(out) };
        loop {
            let mut p = [std::ptr::null_mut()];
            // Half a list because of an error would lose places.
            if all.Next(&mut p, None).ok().map(|_| p[0].is_null())? {
                break;
            }
            let pidl = Pidl(p[0]);
            let Some(key) = key(&f, pidl.0).filter(|k| wanted(k)) else { continue };
            // The user and everybody may each have a file of this name.
            let twice = out.iter().any(|i: &Item| i.key == key);
            let key = path(&f, pidl.0).filter(|_| twice).unwrap_or(key);
            let name = name(&f, pidl.0, SHGDN_NORMAL).unwrap_or_else(|| key.clone());
            let icon = icon::of(&f, pidl.0, size).or_else(|| paper.clone());
            let mut link = SFGAO_LINK.0;
            let is_link = f.GetAttributesOf(&[pidl.0 as _], &mut link).is_ok() && link & SFGAO_LINK.0 != 0;
            out.push(Item { pidl: Arc::new(pidl), key, name, icon, arrow: arrow.clone().filter(|_| is_link) });
        }
        out.sort_by_key(|i| (!i.key.starts_with("::"), i.name.to_lowercase()));
        Ok(out)
    }
}

/// Of the icons, in pixels.
pub static SIZE: AtomicI32 = AtomicI32::new(48);
/// List everything now, whenever a file comes or goes, and when `again` is set. Sleeps in between.
pub fn watch(again: isize, tell: impl Fn(Vec<Item>) + Send + 'static) {
    util::thread("items", move || unsafe {
        // The threads of the shell are all of the other kind, on which some icons come out blank.
        CoUninitialize();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        let mut waits = vec![HANDLE(again as _)];
        for id in [&FOLDERID_Desktop, &FOLDERID_PublicDesktop] {
            let dir = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map(util::take);
            waits.extend(dir.and_then(|d| FindFirstChangeNotificationW(&HSTRING::from(d), false, what)).ok());
        }
        loop {
            // An empty desktop because of an error would lose all places.
            if let Ok(l) = list(SIZE.load(Relaxed) as u32) {
                tell(l);
            }
            let mut wait = INFINITE;
            // Files often change several times in a row.
            loop {
                let r = WaitForMultipleObjects(&waits, false, wait);
                let i = (r.0 - WAIT_OBJECT_0.0) as usize;
                if i >= waits.len() {
                    if r != WAIT_TIMEOUT {
                        return;
                    }
                    break;
                }
                if i > 0 {
                    let _ = FindNextChangeNotification(waits[i]);
                }
                wait = 150;
            }
        }
    });
}
