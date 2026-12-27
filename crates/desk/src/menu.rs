//! What the menus offer.
use crate::items::{self, Item, Pidl};
use crate::popup::{self, Act, Row, Sub};
use crate::shell;
use smooth_platform::{clipboard, util};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;

thread_local! {
    static NUMBER: Cell<u32> = const { Cell::new(0) };
    static OWNER: Cell<isize> = const { Cell::new(0) };
}

/// The menu for some icons, the one that was clicked first.
fn for_icons(chosen: &[Item]) -> Vec<Row> {
    let first = &chosen[0];
    let ids: Vec<*const ITEMIDLIST> = chosen.iter().map(|i| i.pidl.0 as _).collect();
    let mut can = SFGAO_CANCOPY.0 | SFGAO_CANMOVE.0 | SFGAO_CANRENAME.0 | SFGAO_CANDELETE.0 | SFGAO_FOLDER.0;
    if items::folder().and_then(|f| unsafe { f.GetAttributesOf(&ids, &mut can) }).is_err() {
        can = 0;
    }
    let can = |a: u32| can & a != 0;
    let file = !first.key.starts_with("::");
    let kind = first.key.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    let program = matches!(kind.as_str(), "exe" | "lnk" | "bat" | "cmd" | "msc");
    let folder = can(SFGAO_FOLDER.0);
    let one = chosen.len() == 1;
    let mut m = vec![
        Row::button('\u{E8C6}', "Cut", Act::Verb("cut"), can(SFGAO_CANMOVE.0)),
        Row::button('\u{E8C8}', "Copy", Act::Verb("copy"), can(SFGAO_CANCOPY.0)),
        Row::button('\u{E8AC}', "Rename", Act::Rename, one && can(SFGAO_CANRENAME.0)),
        Row::button('\u{E74D}', "Delete", Act::Verb("delete"), can(SFGAO_CANDELETE.0)),
        Row::line(),
        Row::new('\u{E8E5}', "Open", "Enter", Act::Open),
    ];
    if first.key.eq_ignore_ascii_case(items::BIN) {
        m.push(Row::new('\u{E74D}', "Empty Recycle Bin", "", Act::Verb("empty")));
    }
    if one && program && !folder {
        m.push(Row::new('\u{E7EF}', "Run as administrator", "", Act::Verb("runas")));
    }
    if one && kind == "lnk" {
        m.push(Row::new('\u{E838}', "Open file location", "", Act::Verb("opencontaining")));
    }
    if one && file && !folder && !program {
        m.push(Row::new('\u{E7AC}', "Open with...", "", Act::Verb("openas")));
    }
    m.push(Row::line());
    if file {
        m.push(Row::new('\u{E71B}', "Copy path", "", Act::CopyPath));
    }
    m.push(Row::new('\u{E946}', "Properties", "Alt+Enter", Act::Verb("properties")));
    m
}
/// The menu for the desktop itself.
fn for_desktop() -> Vec<Row> {
    let files = unsafe { IsClipboardFormatAvailable(CF_HDROP).is_ok() || IsClipboardFormatAvailable(RegisterClipboardFormatW(CFSTR_SHELLIDLIST)).is_ok() };
    vec![
        Row::new('\u{E8F4}', "New folder", "", Act::NewFolder),
        Row::new('\u{E710}', "New", "", Act::Sub(Sub::New)),
        Row { on: files, ..Row::new('\u{E77F}', "Paste", "Ctrl+V", Act::Verb("paste")) },
        Row::line(),
        Row::new('\u{E72C}', "Refresh", "F5", Act::Refresh),
        Row::line(),
        Row::new('\u{E7F4}', "Display settings", "", Act::Go("ms-settings:display")),
        Row::new('\u{E771}', "Personalize", "", Act::Go("ms-settings:personalization-background")),
    ]
}
const CF_HDROP: u32 = 15;

/// Show the menu of some icons, or of the desktop. Returns what is left to do once it is closed.
pub fn show(win: HWND, chosen: &[Item], at: POINT) -> Option<Act> {
    let number = NUMBER.get() + 1;
    NUMBER.set(number);
    OWNER.set(util::id(win));
    let p: Vec<Arc<Pidl>> = chosen.iter().map(|i| i.pidl.clone()).collect();
    shell::begin(util::id(win), number, p.clone());
    let mut rows = if chosen.is_empty() { for_desktop() } else { for_icons(chosen) };
    rows.extend([Row::line(), Row::new('\u{E712}', "More options", "", Act::Sub(Sub::More))]);
    let act = popup::show(win, number, rows, at, |number, sub| {
        // The others come without being asked for.
        if let Sub::Shell(m, at) = sub {
            shell::submenu(OWNER.get(), number, m, at);
        }
    });
    shell::end(if let Some(Act::Shell(id) | Act::NewFile(id)) = act { Some(id) } else { None });
    let win = util::id(win);
    match act? {
        Act::Open => p.into_iter().for_each(|p| shell::open(win, p)),
        Act::Verb(v) => shell::verb(win, p, v),
        Act::CopyPath => copy_path(win, chosen),
        Act::Go(to) => util::thread("open", move || {
            util::run(to, "", false);
        }),
        other => return Some(other),
    }
    None
}

fn copy_path(win: isize, chosen: &[Item]) {
    let f = items::folder().ok();
    let paths: Vec<String> = chosen.iter().filter_map(|i| items::path(f.as_ref()?, i.pidl.0)).collect();
    clipboard::write(win, &clipboard::Clip::Text(paths.join("\r\n")));
}
/// Make a folder and say what it is called.
pub fn new_folder() -> Option<String> {
    let dir = PathBuf::from(unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.map(util::take).ok()?);
    let mut names = std::iter::once("New folder".to_string()).chain((2..100).map(|i| format!("New folder ({i})")));
    names.find(|n| std::fs::create_dir(dir.join(n)).is_ok())
}
