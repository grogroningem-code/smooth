//! The desktop for when Explorer is not running: one window behind all others with the picture and the icons.
//! While Explorer runs it only waits. `--quit` ends the running one.
#![windows_subsystem = "windows"]
mod art;
mod desk;
mod drag;
mod icon;
mod input;
mod items;
mod menu;
mod others;
mod paint;
mod panel;
mod place;
mod popup;
mod rename;
mod row;
mod shell;
mod style;
mod work;
use desk::{Desk, Screen};
use items::Item;
use smooth_platform::{alone, taskbar, util};
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The class Windows itself uses for windows of the desktop, so that nobody takes this one for a full-screen program.
const CLASS: PCWSTR = w!("WorkerW");
const TITLE: PCWSTR = w!("Smooth desktop");
const ITEMS: u32 = WM_APP + 1;
const PICTURES: u32 = WM_APP + 2;
const QUIT: u32 = WM_APP + 3;
const ROWS: u32 = WM_APP + 4;

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
}
/// Nothing that waits for the user or calls the shell may happen in here: both can send messages to the window.
pub fn with<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(|d| f(d.as_mut().expect("the desktop is there before its window is")))
}

/// Hand something over to the thread of the window.
pub fn send<T>(win: isize, m: u32, what: T) {
    let p = Box::into_raw(Box::new(what));
    unsafe {
        if PostMessageW(Some(util::hwnd(win)), m, WPARAM(0), LPARAM(p as _)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// Load the pictures aside, because a large one takes a while.
fn load_pictures(d: &Desk) {
    let (win, o) = (util::id(d.win), d.origin);
    util::thread("pictures", move || {
        let one = |m: &util::Monitor| {
            let mut s = paint::wallpaper(RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h });
            let _ = unsafe { OffsetRect(&mut s.r, -o.x, -o.y) };
            s
        };
        send(win, PICTURES, util::monitors().iter().map(one).collect::<Vec<Screen>>());
    });
}
/// Cover all screens.
fn fit(win: HWND) {
    let o = with(|d| {
        d.measure();
        d.arrange();
        load_pictures(d);
        d.origin
    });
    unsafe {
        let _ = SetWindowPos(win, Some(HWND_BOTTOM), o.x, o.y, GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN), SWP_NOACTIVATE);
    }
    input::redraw(win);
}

unsafe extern "system" fn proc(win: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => with(|d| paint::paint(d)),
            WM_ERASEBKGND => return LRESULT(1),
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(l.0 as *mut WINDOWPOS);
                p.hwndInsertAfter = HWND_BOTTOM;
                p.flags &= !SWP_NOZORDER;
            }
            ITEMS => {
                let v = *Box::from_raw(l.0 as *mut Vec<Item>);
                let name = with(|d| d.set_items(v));
                input::redraw(win);
                if name.is_some() {
                    rename::rename(win);
                }
            }
            PICTURES => {
                let v = *Box::from_raw(l.0 as *mut Vec<Screen>);
                let old = with(|d| std::mem::replace(&mut d.screens, v));
                for b in old.into_iter().filter_map(|s| s.picture) {
                    let _ = DeleteObject(b.into());
                }
                input::redraw(win);
            }
            ROWS => {
                let (menu, what, rows) = *Box::from_raw(l.0 as *mut shell::Rows);
                menu::came(menu, what, rows);
            }
            WM_SETTINGCHANGE if w.0 == SPI_SETDESKWALLPAPER.0 as usize => with(|d| load_pictures(d)),
            WM_SETTINGCHANGE if w.0 == SPI_SETWORKAREA.0 as usize => {
                with(|d| {
                    d.measure();
                    d.arrange();
                });
                input::redraw(win);
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => fit(win),
            // Alt+F4 is not meant for the desktop.
            WM_CLOSE => {}
            QUIT => {
                let _ = DestroyWindow(win);
            }
            WM_DESTROY => {
                let _ = RevokeDragDrop(win);
                PostQuitMessage(0);
            }
            _ => {
                // Explorer brings a desktop of its own.
                if m == RegisterWindowMessageW(w!("TaskbarCreated")) && !alone::alone() {
                    let _ = DestroyWindow(win);
                    return LRESULT(0);
                }
                return input::message(win, m, w, l).unwrap_or_else(|| DefWindowProcW(win, m, w, l));
            }
        }
        LRESULT(0)
    }
}

/// Wait until Explorer has gone for good. `false`: `quit` came first.
fn wait(quit: HANDLE) -> bool {
    unsafe {
        while let Some(bar) = taskbar::explorer_bars().first() {
            let mut pid = 0;
            GetWindowThreadProcessId(*bar, Some(&mut pid));
            if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                // Holds almost nothing in memory meanwhile.
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                WaitForMultipleObjects(&[quit, p], false, INFINITE);
                let _ = CloseHandle(p);
            }
            // Windows may be starting it again.
            if WaitForSingleObject(quit, 3000) == WAIT_OBJECT_0 {
                return false;
            }
        }
        WaitForSingleObject(quit, 0) != WAIT_OBJECT_0
    }
}

fn main() -> Result<()> {
    unsafe {
        let quit = CreateEventW(None, true, false, w!("Local\\SmoothDesk"))?;
        let running = GetLastError() == ERROR_ALREADY_EXISTS;
        if std::env::args().any(|a| a == "--quit") {
            SetEvent(quit)?;
            return FindWindowW(CLASS, TITLE).map_or(Ok(()), |w| PostMessageW(Some(w), QUIT, WPARAM(0), LPARAM(0)));
        }
        if running || !wait(quit) {
            return Ok(());
        }
        OleInitialize(None)?;
        work::start();
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: module, hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        let again = CreateEventW(None, false, false, None)?;
        DESK.set(Some(Desk::new(again)));
        let win = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, TITLE, WS_POPUP | WS_CLIPCHILDREN, 0, 0, 1, 1, None, None, Some(module), None)?;
        with(|d| d.win = win);
        drag::accept(win);
        fit(win);
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        let to = util::id(win);
        items::watch(again.0 as isize, move |v| send(to, ITEMS, v));
        // What came before there was a window to tell.
        if WaitForSingleObject(quit, 0) == WAIT_OBJECT_0 || !alone::alone() {
            DestroyWindow(win)?;
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if !rename::key(&m) {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        OleUninitialize();
        // Explorer is back. A fresh copy waits for the next time.
        if WaitForSingleObject(quit, 0) != WAIT_OBJECT_0 {
            CloseHandle(quit)?;
            let _ = std::process::Command::new(std::env::current_exe().unwrap_or_default()).spawn();
        }
        Ok(())
    }
}
