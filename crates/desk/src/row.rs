//! The entries of our menus.
use crate::art::Image;
use std::sync::Arc;

/// A menu that opens beside its entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sub {
    /// What other programs have to offer.
    More,
    New,
    Sort,
    Settings,
    Fonts,
    /// One of theirs: the menu of Windows and its place in the one above.
    Shell(isize, u32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Nothing,
    Open,
    Verb(&'static str),
    Rename,
    Refresh,
    CopyPath,
    SelectAll,
    Sort(By),
    /// Back to the places before that.
    Unsort,
    /// Changes how the desktop looks. The menu stays open.
    Tune(Tune),
    NewFolder,
    /// An address Windows knows what to do with.
    Go(&'static str),
    /// An entry of the menu of Windows.
    Shell(u32),
    /// One that leaves something new behind.
    NewFile(u32),
    /// An entry of another program from last time, `true` for a submenu. Its command is still on its way.
    Later(bool),
    Sub(Sub),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Name,
    Type,
    Size,
    Date,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tune {
    /// By its place in the list.
    Font(usize),
    Text,
    Bold,
    Icon,
    Across,
    Down,
    Reset,
}
#[derive(Clone)]
pub struct Row {
    /// From the symbol font of Windows, or none.
    pub glyph: char,
    pub image: Option<Arc<Image>>,
    pub text: String,
    pub keys: String,
    pub act: Act,
    pub on: bool,
    pub checked: bool,
    pub line: bool,
    /// One of those beside each other at the top.
    pub button: bool,
    /// With a value that goes up and down.
    pub step: bool,
    /// Shown in this font.
    pub font: Option<String>,
}
impl Row {
    pub fn new(glyph: char, text: &str, keys: &str, act: Act) -> Row {
        Row { glyph, image: None, text: text.into(), keys: keys.into(), act, on: true, checked: false, line: false, button: false, step: false, font: None }
    }
    pub fn button(glyph: char, text: &str, act: Act, on: bool) -> Row {
        Row { button: true, on, ..Row::new(glyph, text, "", act) }
    }
    pub fn step(text: &str, value: i32, what: Tune) -> Row {
        Row { step: true, ..Row::new('\0', text, &value.to_string(), Act::Tune(what)) }
    }
    pub fn sub(&self) -> bool {
        matches!(self.act, Act::Sub(_) | Act::Later(true))
    }
    pub fn line() -> Row {
        Row { line: true, on: false, ..Row::new('\0', "", "", Act::Nothing) }
    }
}

/// The commands for what is shown from last time. All stays where it is, only what there is no more cannot be chosen.
/// `wanted` was clicked meanwhile. The answer is what is not shown.
pub fn merge(shown: &mut [Row], mut new: Vec<Row>, wanted: &mut Option<usize>) -> Vec<Row> {
    let texts: Vec<String> = shown.iter().map(|r| r.text.clone()).collect();
    let mut used = vec![false; new.len()];
    let mut next = 0;
    for (i, r) in shown.iter_mut().enumerate().filter(|(_, r)| matches!(r.act, Act::Later(_))) {
        while new.get(next).is_some_and(|n| n.line) {
            next += 1;
        }
        let same = (0..new.len()).find(|n| !used[*n] && new[*n].text == r.text && new[*n].sub() == r.sub());
        // Some change their text, like Pin and Unpin. Then it is the one that follows the same entry.
        let other = |n: &usize| *n < new.len() && !used[*n] && new[*n].sub() == r.sub() && !texts.contains(&new[*n].text);
        match same.or_else(|| Some(next).filter(other)) {
            Some(n) => {
                if new[n].text != r.text && *wanted == Some(i) {
                    // Not what was clicked.
                    *wanted = None;
                }
                (used[n], next) = (true, n + 1);
                *r = Row { glyph: r.glyph, ..new[n].clone() };
            }
            None => (r.on, r.act) = (false, Act::Nothing),
        }
    }
    let mut used = used.into_iter();
    new.retain(|_| used.next() != Some(true));
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(t: &[&str], act: fn(u32) -> Act) -> Vec<Row> {
        t.iter().enumerate().map(|(i, t)| if t.is_empty() { Row::line() } else { Row::new('\0', t, "", act(i as u32)) }).collect()
    }
    #[test]
    fn every_entry_gets_its_own_command() {
        let mut shown = rows(&["Scan", "Gone", "", "Pin", "Share"], |_| Act::Later(false));
        let new = rows(&["Share", "Scan", "", "Unpin", "Extra"], Act::Shell);
        let mut wanted = Some(3);
        let rest = merge(&mut shown, new, &mut wanted);
        assert_eq!((shown[0].act, shown[4].act), (Act::Shell(1), Act::Shell(0)));
        // Nothing is known about it but that it comes after `Scan`.
        assert_eq!((shown[1].text.as_str(), shown[1].act), ("Unpin", Act::Shell(3)));
        assert_eq!((shown[3].text.as_str(), shown[3].act), ("Extra", Act::Shell(4)));
        assert!(rest.iter().all(|r| r.line));
        let more = merge(&mut rows(&["Scan"], |_| Act::Later(false)), rows(&["Scan", "Extra"], Act::Shell), &mut None);
        assert_eq!(more[0].text, "Extra", "what is not shown is not lost");
    }
    #[test]
    fn a_changed_entry_is_not_what_was_clicked() {
        let mut shown = rows(&["Scan", "", "Pin"], |_| Act::Later(false));
        let mut wanted = Some(2);
        merge(&mut shown, rows(&["Scan", "", "Unpin"], Act::Shell), &mut wanted);
        assert_eq!((shown[2].text.as_str(), shown[2].act, wanted), ("Unpin", Act::Shell(2), None));
        let mut shown = rows(&["Scan"], |_| Act::Later(false));
        let mut wanted = Some(0);
        merge(&mut shown, vec![], &mut wanted);
        assert_eq!((shown[0].on, shown[0].act), (false, Act::Nothing));
    }
}
