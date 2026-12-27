//! What Explorer does once at sign-in, for when Smooth is started in its place.
//! Left out: Store apps that start with Windows.
use crate::util::{reg_bytes, reg_delete, reg_text, run, take};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn system(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("System32").join(name)
}
fn windows(key: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\{key}")
}
/// Task Manager's switches.
fn approved(kind: &str) -> String {
    windows(&format!(r"Explorer\StartupApproved\{kind}"))
}

pub fn start() {
    hide_minimized();
    // Before the program below, which would start the same things, and those that are switched off as well.
    let run_keys = first(&marker("RunStuffHasBeenRun"));
    let folders = first(&marker("StartupHasBeenRun"));
    // Settings and other Store apps need a shell window. This is Windows' own for when Explorer is not the shell.
    if unsafe { GetShellWindow() }.is_invalid() {
        let _ = Command::new(system("ShellAppRuntime.exe")).spawn();
    }
    if !run_keys && !folders {
        return;
    }
    // Not `util::thread`: some programs that open files want another kind of thread, and more stack.
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            // Programs put their icons into the taskbar when they start.
            for _ in 0..100 {
                if FindWindowW(w!("Shell_TrayWnd"), None).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if GetSystemMetrics(SM_CLEANBOOT) != 0 {
                return;
            }
        }
        if run_keys {
            // What setup programs left for everybody. Explorer has it done by the same program.
            let _ = Command::new(system("runonce.exe")).arg("/Explorer").status();
            run_keys_here().iter().for_each(|c| command(c));
        }
        if folders {
            startup().iter().for_each(|f| {
                crate::util::open(&f.to_string_lossy());
            });
        }
        if run_keys {
            run_once(&windows("RunOnce"));
        }
    });
}

/// Without this Windows lines up the title bars of minimized windows above the taskbar.
fn hide_minimized() {
    let mut m = MINIMIZEDMETRICS { cbSize: size_of::<MINIMIZEDMETRICS>() as u32, ..Default::default() };
    unsafe {
        if SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, m.cbSize, Some(&mut m as *mut _ as _), Default::default()).is_ok() {
            m.iArrange = MINIMIZEDMETRICS_ARRANGE(m.iArrange.0 | ARW_HIDE);
            let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, m.cbSize, Some(&mut m as *mut _ as _), Default::default());
        }
    }
}

/// Explorer's own markers, so that it does not start everything again should it come back.
fn marker(name: &str) -> String {
    let mut session = 0;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    windows(&format!(r"Explorer\SessionInfo\{session}\{name}"))
}
/// Creates the marker, which goes away at sign-out. `false` if it was there.
fn first(marker: &str) -> bool {
    unsafe {
        let (mut key, mut how) = (HKEY::default(), REG_CREATE_KEY_DISPOSITION::default());
        let made = RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(marker), None, None, REG_OPTION_VOLATILE, KEY_WRITE, None, &mut key, Some(&mut how));
        if made.is_err() {
            return false;
        }
        let _ = RegCloseKey(key);
        how == REG_CREATED_NEW_KEY
    }
}

/// An odd first byte means off, no record means on.
fn off(root: HKEY, switches: &str, name: &str) -> bool {
    reg_bytes(root, switches, name).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0))
}

fn names(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            // No value has a longer name.
            let (mut b, mut n) = (vec![0u16; 16384], 16384);
            while RegEnumValueW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 16384;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
/// The commands in a Run key, without what is switched off and without Smooth itself.
fn entries(root: HKEY, path: &str, switches: &str) -> Vec<String> {
    names(root, path).iter().filter(|n| *n != smooth_core::APP && !off(root, switches, n)).filter_map(|n| reg_text(root, path, n)).filter(|c| !c.trim().is_empty()).collect()
}
fn run_keys_here() -> Vec<String> {
    [
        entries(HKEY_LOCAL_MACHINE, &windows("Run"), &approved("Run")),
        entries(HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", &approved("Run32")),
        entries(HKEY_CURRENT_USER, &windows("Run"), &approved("Run")),
    ]
    .concat()
}
/// These are removed before they run, or after that if the name says so.
fn run_once(path: &str) {
    for name in names(HKEY_CURRENT_USER, path) {
        let (text, after) = (reg_text(HKEY_CURRENT_USER, path, &name), name.starts_with('!'));
        if !after {
            reg_delete(HKEY_CURRENT_USER, path, &name);
        }
        text.iter().for_each(|c| command(c));
        if after {
            reg_delete(HKEY_CURRENT_USER, path, &name);
        }
    }
}

/// What is in the Startup folders of everybody and of this user, without what is switched off.
fn startup() -> Vec<PathBuf> {
    let from = |id: &GUID, root: HKEY| {
        let dir = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map(take).unwrap_or_default();
        files(Path::new(&dir), root, &approved("StartupFolder"))
    };
    [from(&FOLDERID_CommonStartup, HKEY_LOCAL_MACHINE), from(&FOLDERID_Startup, HKEY_CURRENT_USER)].concat()
}
fn files(dir: &Path, root: HKEY, switches: &str) -> Vec<PathBuf> {
    let hidden = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.file_attributes() & hidden == 0))
        .filter(|e| !off(root, switches, &e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    all.sort();
    all
}

/// Start a program from a command line. Windows finds the end of a path with spaces and without quotes itself.
fn command(line: &str) {
    let line = &expanded(line);
    let mut text: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let how = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut new = PROCESS_INFORMATION::default();
    unsafe {
        if CreateProcessW(None, Some(PWSTR(text.as_mut_ptr())), None, None, false, Default::default(), None, None, &how, &mut new).is_ok() {
            let _ = CloseHandle(new.hThread);
            let _ = CloseHandle(new.hProcess);
            return;
        }
    }
    // Something other than a program, or one that asks for administrator rights.
    let (file, args) = split(line);
    run(file, args, false);
}
/// Not every setup program marks a text with variables as such.
fn expanded(line: &str) -> String {
    let line = HSTRING::from(line);
    unsafe {
        let mut b = vec![0u16; ExpandEnvironmentStringsW(&line, None) as usize];
        ExpandEnvironmentStringsW(&line, Some(&mut b));
        crate::util::text(&b)
    }
}
fn split(line: &str) -> (&str, &str) {
    let line = line.trim();
    let (file, args) = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').unwrap_or((rest, "")),
        None => {
            // The first space after which there is a file, or else the first one.
            let end = line.match_indices(' ').map(|(i, _)| i).chain([line.len()]).find(|i| Path::new(&line[..*i]).is_file());
            line.split_at(end.or(line.find(' ')).unwrap_or(line.len()))
        }
    };
    (file, args.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::reg_delete_tree;

    /// A key that goes away with it.
    struct Key(String);
    impl Key {
        fn new(name: &str) -> Key {
            Key(format!(r"Software\SmoothTest-{name}-{}", std::process::id()))
        }
        fn set(&self, name: &str, kind: REG_VALUE_TYPE, v: &[u8]) {
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(&self.0), &HSTRING::from(name), kind.0, Some(v.as_ptr() as _), v.len() as u32).ok().unwrap() }
        }
        fn text(&self, name: &str, kind: REG_VALUE_TYPE, v: &str) {
            self.set(name, kind, &v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            reg_delete_tree(HKEY_CURRENT_USER, &self.0);
        }
    }

    #[test]
    fn run_keys() {
        let (run, switch) = (Key::new("run"), Key::new("switch"));
        for n in ["on", "off", "new", "Smooth"] {
            run.text(n, REG_SZ, n);
        }
        run.text("long", REG_EXPAND_SZ, r"%LOCALAPPDATA%\a.exe -x");
        switch.set("on", REG_BINARY, &[2, 0]);
        switch.set("off", REG_BINARY, &[3, 0]);
        let mut found = entries(HKEY_CURRENT_USER, &run.0, &switch.0);
        found.sort();
        let long = format!(r"{}\a.exe -x", std::env::var("LOCALAPPDATA").unwrap());
        assert_eq!(found, [long, "new".into(), "on".into()]);
    }

    #[test]
    fn startup_folder() {
        let dir = std::env::temp_dir().join(format!("smooth-startup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir(dir.join("folder")).unwrap();
        for f in ["on.lnk", "off.lnk", "new.bat", "desktop.ini"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        unsafe { SetFileAttributesW(&HSTRING::from(dir.join("desktop.ini").as_path()), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).unwrap() };
        let switch = Key::new("folder");
        switch.set("on.lnk", REG_BINARY, &[2, 0]);
        switch.set("off.lnk", REG_BINARY, &[3, 0]);
        let found = files(&dir, HKEY_CURRENT_USER, &switch.0);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, [dir.join("new.bat"), dir.join("on.lnk")]);
    }

    #[test]
    fn once() {
        let key = Key::new("once");
        assert_eq!([first(&key.0), first(&key.0)], [true, false]);
        let file = std::env::temp_dir().join(format!("smooth-once-{}", std::process::id()));
        // With a variable, although it is not marked as such.
        key.text("a", REG_SZ, &format!(r#"%SystemRoot%\System32\cmd.exe /d /c echo.>"{}""#, file.display()));
        run_once(&key.0);
        assert!(names(HKEY_CURRENT_USER, &key.0).is_empty());
        std::thread::sleep(Duration::from_secs(1));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn splits_like_windows() {
        assert_eq!(split(r#""C:\a b\c.exe"  -x "y z""#), (r"C:\a b\c.exe", r#"-x "y z""#));
        assert_eq!(split("a.exe"), ("a.exe", ""));
        assert_eq!(split("a.exe -x -y"), ("a.exe", "-x -y"));
        let file = std::env::temp_dir().join(format!("smooth split {}", std::process::id()));
        std::fs::write(&file, "").unwrap();
        let file = file.to_string_lossy();
        let both = [split(&file) == (&file, ""), split(&format!("{file} -x -y")) == (&file, "-x -y")];
        std::fs::remove_file(&*file).unwrap();
        assert_eq!(both, [true, true]);
    }

    /// Starts programs, one of them from a path with spaces and without quotes.
    #[test]
    fn commands_run() {
        let dir = std::env::temp_dir().join(format!("smooth run {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(system("cmd.exe"), dir.join("my cmd.exe")).unwrap();
        std::fs::write(dir.join("b.bat"), "@echo.>\"%~dp0b.txt\"").unwrap();
        command(&format!(r#"{} /d /c echo %ComSpec%>"{}""#, dir.join("my cmd.exe").display(), dir.join("a.txt").display()));
        crate::util::open(&dir.join("b.bat").to_string_lossy());
        let done = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            dir.join("a.txt").is_file() && dir.join("b.txt").is_file()
        });
        std::thread::sleep(Duration::from_millis(500));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(done);
    }

    /// Prints what this computer would start. `cargo test -p smooth-platform here -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn here() {
        println!("{}\n{:#?}\n{:#?}", marker("..."), run_keys_here(), startup());
        println!("once: {:#?}", names(HKEY_CURRENT_USER, &windows("RunOnce")));
    }
}
