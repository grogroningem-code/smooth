//! What other programs had to offer last time. Asking them takes up to half a second, or two after a start, so a menu
//! first shows this and gets the commands for it while it is open.
use crate::place;
use crate::row::{Act, Row};
use smooth_platform::util;
use std::cell::RefCell;
use std::path::PathBuf;

/// The kind of thing it was for, whether it is a submenu, the keys and the text. A line has no text.
type Known = Vec<[String; 4]>;
thread_local! {
    static KNOWN: RefCell<Option<Known>> = const { RefCell::new(None) };
}
fn file() -> PathBuf {
    util::data_dir().join("desktop-menus.txt")
}
fn with<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    KNOWN.with_borrow_mut(|k| f(k.get_or_insert_with(|| parse(&std::fs::read_to_string(file()).unwrap_or_default()))))
}
fn parse(s: &str) -> Known {
    let line = |l: &str| l.split('\t').map(String::from).collect::<Vec<_>>().try_into().ok();
    s.lines().filter_map(line).collect()
}

pub fn last(kind: &str) -> Vec<Row> {
    let one = |[_, sub, keys, text]: &[String; 4]| if text.is_empty() { Row::line() } else { Row::new('\0', text, keys, Act::Later(sub == "1")) };
    with(|k| k.iter().filter(|l| l[0] == kind).map(one).collect())
}
pub fn remember(kind: &str, rows: &[Row]) {
    let clean = |t: &str| t.replace(['\t', '\r', '\n'], " ");
    let one = |r: &Row| [kind.to_string(), (r.sub() as u8).to_string(), clean(&r.keys), clean(&r.text)];
    let new: Known = rows.iter().map(one).collect();
    let all = with(|k| {
        // Nothing at all is more likely a mistake.
        if new.is_empty() || k.iter().filter(|l| l[0] == kind).eq(&new) {
            return None;
        }
        k.retain(|l| l[0] != kind);
        k.extend(new);
        Some(k.iter().map(|l| l.join("\t") + "\n").collect::<String>())
    });
    if let Some(all) = all {
        place::write(file(), all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_survive_the_file() {
        let k = parse("txt\t1\t\t7-Zip\nbroken\ntxt\t0\t\t\nexe\t0\tF9\tScan\n");
        assert_eq!(k.len(), 3);
        KNOWN.set(Some(k));
        let r = last("txt");
        assert_eq!((r.len(), r[0].sub(), r[0].text.as_str(), r[1].line), (2, true, "7-Zip", true));
        assert_eq!(last("exe")[0].keys, "F9");
        assert!(last("jpg").is_empty());
    }
}
