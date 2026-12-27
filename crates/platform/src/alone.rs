//! What Explorer does for everybody, for when it is not running.
use crate::taskbar::explorer_bars;
use crate::util::hwnd;
use crate::wallpaper::Picture;
use crate::wins::{foreground, front, Lister};
use std::cell::Cell;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn alone() -> bool {
    explorer_bars().is_empty()
}

thread_local! {
    /// As of the last press of the Windows key. Every key asks, so it has to be known already.
    pub static KEYS: Cell<bool> = const { Cell::new(false) };
}
pub fn look() {
    KEYS.set(alone());
}
/// Is Win with this key left to the shell? `hidden`: Windows does not know that Win is down, so it can do none of them.
/// Without Explorer these do nothing; the others still belong to other parts of Windows.
pub fn native(v: VIRTUAL_KEY, shift: bool, hidden: bool) -> bool {
    ours(v, shift, hidden, KEYS.get())
}
fn ours(v: VIRTUAL_KEY, shift: bool, hidden: bool, alone: bool) -> bool {
    if shift {
        // Alone it is no use either: nobody is there to take the screenshot.
        return v == VK_S && hidden;
    }
    matches!(v, VK_D | VK_E | VK_M | VK_R) && (hidden || alone) || matches!(v, VK_G | VK_I | VK_L | VK_P | VK_UP | VK_DOWN) && hidden
}

/// What Win+E opens: Explorer has a name for it, under which another file manager can put itself.
pub fn open_files() -> bool {
    unsafe { ShellExecuteW(None, w!("opennewwindow"), w!("shell:::{52205fd8-5dfb-447d-801a-d0b52f2e83e1}"), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}

/// What was hidden, and which of it was in front.
struct Hidden {
    all: Vec<isize>,
    front: isize,
}
/// Hide all windows, or bring back those that were hidden if nothing else has been opened since.
pub fn toggle_desktop() {
    static HIDDEN: Mutex<Hidden> = Mutex::new(Hidden { all: vec![], front: 0 });
    let mut hidden = HIDDEN.lock().unwrap();
    let before = foreground();
    let can = |h: isize| unsafe { GetWindowLongW(hwnd(h), GWL_STYLE) } as u32 & WS_MINIMIZEBOX.0 != 0;
    let open: Vec<isize> = Lister::default().list().iter().filter(|w| !w.minimized && can(w.hwnd)).map(|w| w.hwnd).collect();
    let away: Vec<isize> = hidden.all.iter().copied().filter(|h| unsafe { IsIconic(hwnd(*h)) }.as_bool()).collect();
    // A program that runs as administrator only takes the command of its own menu.
    let show = |h: isize, how, command: u32| unsafe {
        if !ShowWindowAsync(hwnd(h), how).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0));
        }
    };
    // They do it in their own time. Whoever presses again quickly must not find half of it.
    let settle = |all: &[isize], small: bool| {
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(300) && all.iter().any(|h| unsafe { IsIconic(hwnd(*h)) }.as_bool() != small) {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    if comes_back(&open, &hidden.all, &away) {
        // The one that was in front comes last.
        away.iter().rev().for_each(|h| show(*h, SW_RESTORE, SC_RESTORE));
        settle(&away, false);
        front(if away.contains(&hidden.front) { hidden.front } else { away[0] });
        hidden.all.clear();
    } else {
        open.iter().for_each(|h| show(*h, SW_SHOWMINNOACTIVE, SC_MINIMIZE));
        settle(&open, true);
        hidden.front = before;
        hidden.all = [open, away].concat();
    }
}
/// Some windows do not stay hidden, but open again by themselves. They are no reason to hide everything once more.
fn comes_back(open: &[isize], hidden: &[isize], away: &[isize]) -> bool {
    !away.is_empty() && open.iter().all(|h| hidden.contains(h))
}

/// The window that runs a command. It belongs to this process and has a thread of its own.
pub fn run_window() -> bool {
    type RunFileDlg = unsafe extern "system" fn(HWND, HICON, PCWSTR, PCWSTR, PCWSTR, u32);
    // Known by its number only. Microsoft does not document it, but it has been the same since Windows 95.
    let run = unsafe { LoadLibraryExW(w!("shell32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|m| GetProcAddress(m, PCSTR(61 as _))) };
    let Some(run) = run else { return false };
    let r = std::thread::Builder::new().name("run-window".into()).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run: RunFileDlg = std::mem::transmute(run);
        run(HWND::default(), HICON::default(), PCWSTR::null(), PCWSTR::null(), PCWSTR::null(), 0);
        CoUninitialize();
    });
    r.is_ok()
}

/// Where Explorer has it: at the bottom left. By itself it comes up in the opposite corner.
pub fn place_run_window(h: HWND) {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY), &mut i).as_bool() && GetWindowRect(h, &mut r).is_ok() {
            let _ = SetWindowPos(h, None, i.rcWork.left, i.rcWork.bottom - (r.bottom - r.top), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// Maximised windows on the screen of `free` keep to it.
pub fn keep_to(free: RECT) {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // Everybody is told of a change, us included, so only when there is one.
        if GetMonitorInfoW(MonitorFromRect(&free, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() && i.rcWork != free {
            let mut free = free;
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut free as *mut _ as _), SPIF_SENDCHANGE);
        }
    }
}

pub fn wallpaper() -> Picture {
    let mut b = [0u16; 1024];
    let _ = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, Some(b.as_mut_ptr() as _), Default::default()) };
    let path = crate::util::text(&b);
    if std::path::Path::new(&path).is_file() {
        return Picture::File(path);
    }
    let c = unsafe { GetSysColor(COLOR_BACKGROUND) };
    Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8)
}
pub fn set_wallpaper(path: &str) -> bool {
    let path = HSTRING::from(path);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(path.as_ptr() as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_desktop_brings_back_what_it_has_hidden() {
        assert!(!comes_back(&[1, 2], &[], &[]), "nothing hidden yet");
        assert!(comes_back(&[], &[1, 2], &[1, 2]));
        assert!(comes_back(&[2], &[1, 2], &[1]), "2 has opened again by itself");
        assert!(!comes_back(&[3], &[1, 2], &[1, 2]), "3 is new");
        assert!(!comes_back(&[1, 2], &[1, 2], &[]), "all are open again");
    }
    #[test]
    fn only_dead_shortcuts_are_taken_over() {
        let all = |hidden, alone| {
            [(VK_D, false), (VK_E, false), (VK_M, false), (VK_R, false), (VK_S, true), (VK_I, false), (VK_UP, false), (VK_W, false), (VK_E, true)].map(|(v, shift)| ours(v, shift, hidden, alone))
        };
        assert_eq!(all(false, false), [false; 9]);
        assert_eq!(all(true, false), [true, true, true, true, true, true, true, false, false]);
        assert_eq!(all(false, true), [true, true, true, true, false, false, false, false, false]);
    }
}
