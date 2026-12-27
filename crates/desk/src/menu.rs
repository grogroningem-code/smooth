//! What the menus offer.
use crate::items::{self, Item, Pidl};
use crate::popup::{self, Ours};
use crate::row::{Act, By, Row, Sub, Tune};
use crate::style::{self, Style};
use crate::{input, others, place, shell, with};
use smooth_platform::{clipboard, util};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;

thread_local! {
    static NUMBER: Cell<u32> = const { Cell::new(0) };
    static OWNER: Cell<isize> = const { Cell::new(0) };
    /// Of what the last menu was for, see `others`.
    static KIND: RefCell<String> = const { RefCell::new(String::new()) };
}

/// What tells which other programs have something to say.
fn kind(chosen: &[Item]) -> String {
    let Some(i) = chosen.first() else { return "desktop".into() };
    let mut folder = SFGAO_FOLDER.0;
    let _ = items::folder().and_then(|f| unsafe { f.GetAttributesOf(&[i.pidl.0 as _], &mut folder) });
    let k = match i.key.rsplit_once('.') {
        _ if i.key.starts_with("::") => &i.key,
        _ if folder & SFGAO_FOLDER.0 != 0 && !i.key.to_lowercase().ends_with(".zip") => "folder",
        Some((_, e)) => e,
        None => "none",
    };
    format!("{}{}", if chosen.len() > 1 { "+" } else { "" }, k.to_lowercase())
}
fn files_copied() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP).is_ok() || IsClipboardFormatAvailable(RegisterClipboardFormatW(CFSTR_SHELLIDLIST)).is_ok() }
}

/// The menu for some icons, the one that was clicked first. `others` loses what is shown further up.
fn for_icons(chosen: &[Item], others: &mut Vec<Row>) -> Vec<Row> {
    let first = &chosen[0];
    let ids: Vec<*const ITEMIDLIST> = chosen.iter().map(|i| i.pidl.0 as _).collect();
    let mut can = SFGAO_CANCOPY.0 | SFGAO_CANMOVE.0 | SFGAO_CANRENAME.0 | SFGAO_CANDELETE.0 | SFGAO_CANLINK.0 | SFGAO_FOLDER.0;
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
    if let Some(i) = others.iter().position(|r| r.sub() && r.text.starts_with("Open with")) {
        m.push(Row { glyph: '\u{E7AC}', ..others.remove(i) });
    } else if one && file && !folder && !program {
        m.push(Row::new('\u{E7AC}', "Open with...", "", Act::Verb("openas")));
    }
    if one && file && folder {
        m.push(Row { on: files_copied(), ..Row::new('\u{E77F}', "Paste into folder", "", Act::Verb("paste")) });
    }
    m.push(Row::line());
    if file {
        m.push(Row::new('\u{E71B}', "Copy path", "", Act::CopyPath));
    }
    if can(SFGAO_CANLINK.0) {
        m.push(Row::new('\u{E8A7}', "Create shortcut", "", Act::Verb("link")));
    }
    m.push(Row::new('\u{E946}', "Properties", "Alt+Enter", Act::Verb("properties")));
    m
}
/// The menu for the desktop itself.
fn for_desktop() -> Vec<Row> {
    let files = files_copied();
    vec![
        Row::new('\u{E8F4}', "New folder", "", Act::NewFolder),
        Row::new('\u{E710}', "New", "", Act::Sub(Sub::New)),
        Row { on: files, ..Row::new('\u{E77F}', "Paste", "Ctrl+V", Act::Verb("paste")) },
        Row { on: files, ..Row::new('\u{E8A7}', "Paste shortcut", "", Act::Verb("pastelink")) },
        Row::line(),
        Row::new('\u{E8CB}', "Sort by", "", Act::Sub(Sub::Sort)),
        Row::new('\u{E8B3}', "Select all", "Ctrl+A", Act::SelectAll),
        Row::new('\u{E72C}', "Refresh", "F5", Act::Refresh),
        Row::line(),
        Row::new('\u{E713}', "Desktop settings", "", Act::Sub(Sub::Settings)),
        Row::new('\u{E7F4}', "Display settings", "", Act::Go("ms-settings:display")),
        Row::new('\u{E771}', "Personalize", "", Act::Go("ms-settings:personalization-background")),
    ]
}
const CF_HDROP: u32 = 15;

/// The submenus that are ours alone.
fn own(s: Sub) -> Option<Vec<Row>> {
    Some(match s {
        Sub::Sort => vec![
            Row::new('\0', "Name", "", Act::Sort(By::Name)),
            Row::new('\0', "Type", "", Act::Sort(By::Type)),
            Row::new('\0', "Size", "", Act::Sort(By::Size)),
            Row::new('\0', "Date modified", "", Act::Sort(By::Date)),
            Row::line(),
            Row { on: place::kept(), ..Row::new('\u{E7A7}', "Back to my own order", "", Act::Unsort) },
        ],
        Sub::Settings => {
            let s = with(|d| d.style.clone());
            let font = if s.font.is_empty() { "Windows default" } else { &s.font };
            vec![
                Row::new('\u{E8D2}', "Font", font, Act::Sub(Sub::Fonts)),
                Row { glyph: '\u{E8E9}', ..Row::step("Text size", s.text, Tune::Text) },
                Row { checked: s.bold, ..Row::new('\u{E8DD}', "Bold", "", Act::Tune(Tune::Bold)) },
                Row::line(),
                Row { glyph: '\u{E8B9}', ..Row::step("Icon size", s.icon, Tune::Icon) },
                Row::step("Space between columns", s.across, Tune::Across),
                Row::step("Space between rows", s.down, Tune::Down),
                Row::line(),
                Row { on: s != Style::default(), ..Row::new('\u{E7A7}', "Back to the defaults", "", Act::Tune(Tune::Reset)) },
            ]
        }
        Sub::Fonts => {
            let now = with(|d| d.style.font.clone());
            let one = |(i, f): (usize, String)| Row { checked: f == now, font: Some(f.clone()), ..Row::new('\0', &f, "", Act::Tune(Tune::Font(i + 1))) };
            let mut rows = vec![Row { checked: now.is_empty(), ..Row::new('\0', "Windows default", "", Act::Tune(Tune::Font(0))) }];
            rows.extend(style::fonts().into_iter().enumerate().map(one));
            rows
        }
        _ => return None,
    })
}
/// Something of the settings was clicked. The desktop behind the menu shows it at once.
fn tune(a: Act, way: i32) {
    let Act::Tune(t) = a else { return };
    let (again, win) = with(|d| {
        let new = d.style.changed(t, way);
        if new != d.style {
            d.set_style(new);
        }
        (d.again, d.win)
    });
    input::redraw(win);
    // Icons of the new size.
    if matches!(t, Tune::Icon | Tune::Reset) {
        let _ = unsafe { SetEvent(again) };
    }
}
/// Rows have come in for a submenu.
pub fn came(number: u32, what: Sub, rows: Vec<Row>) {
    if what == Sub::More && number == NUMBER.get() {
        KIND.with_borrow(|k| others::remember(k, &rows));
    }
    popup::fill(number, what, rows);
}

/// Show the menu of some icons, or of the desktop. Returns what is left to do once it is closed.
pub fn show(win: HWND, chosen: &[Item], at: POINT) -> Option<Act> {
    let number = NUMBER.get() + 1;
    NUMBER.set(number);
    OWNER.set(util::id(win));
    let p: Vec<Arc<Pidl>> = chosen.iter().map(|i| i.pidl.clone()).collect();
    shell::begin(util::id(win), number, p.clone());
    KIND.set(kind(chosen));
    let mut others = KIND.with_borrow(|k| others::last(k));
    let mut rows = if chosen.is_empty() { for_desktop() } else { for_icons(chosen, &mut others) };
    rows.push(Row::line());
    rows.extend(others);
    rows.push(Row::line());
    rows.dedup_by(|a, b| a.line && b.line);
    rows.push(Row::new('\u{E712}', "More options", "", Act::Sub(Sub::More)));
    let ask = |number, sub| {
        // The rest comes without being asked for.
        if let Sub::Shell(m, at) = sub {
            shell::submenu(OWNER.get(), number, m, at);
        }
    };
    let act = popup::show(win, number, rows, at, Ours { ask, own, tune });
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
