//! A thread for everything the shell does for us. Other programs take part in that, and some take their time.
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Job = Box<dyn FnOnce() + Send>;
const JOB: u32 = WM_APP;
static WINDOW: OnceLock<isize> = OnceLock::new();

unsafe extern "system" fn proc(win: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == JOB {
            Box::from_raw(l.0 as *mut Job)();
            return LRESULT(0);
        }
        DefWindowProcW(win, m, w, l)
    }
}
/// With a window, so that the next job also gets there while a dialog of the last one is open.
unsafe fn window() -> Result<HWND> {
    unsafe {
        OleInitialize(None)?;
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: w!("SmoothDeskWork"), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(Default::default(), class.lpszClassName, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module), None)
    }
}
pub fn start() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let _ = tx.send(window().map(|w| w.0 as isize));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
    if let Ok(Ok(w)) = rx.recv() {
        let _ = WINDOW.set(w);
    }
}
pub fn run(f: impl FnOnce() + Send + 'static) {
    let Some(w) = WINDOW.get() else { return };
    let p = Box::into_raw(Box::new(Box::new(f) as Job));
    unsafe {
        if PostMessageW(Some(HWND(*w as _)), JOB, WPARAM(0), LPARAM(p as _)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}
