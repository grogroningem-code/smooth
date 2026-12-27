//! What the user can change about the look of the icons, and the file it is kept in.
use crate::place;
use crate::row::Tune;
use smooth_platform::util;
use std::path::PathBuf;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// Empty: the one Windows uses for icons.
    pub font: String,
    /// In points.
    pub text: i32,
    pub bold: bool,
    /// The rest at 96 dots per inch.
    pub icon: i32,
    pub across: i32,
    pub down: i32,
}
impl Default for Style {
    fn default() -> Self {
        Style { font: String::new(), text: 9, bold: false, icon: 48, across: 38, down: 7 }
    }
}
fn file() -> PathBuf {
    util::data_dir().join("desktop-style.txt")
}
impl Style {
    pub fn load() -> Style {
        Style::parse(&std::fs::read_to_string(file()).unwrap_or_default())
    }
    pub fn save(&self) {
        place::write(file(), self.write());
    }
    fn write(&self) -> String {
        format!("font\t{}\ntext\t{}\nbold\t{}\nicon\t{}\nacross\t{}\ndown\t{}\n", self.font, self.text, self.bold as i32, self.icon, self.across, self.down)
    }
    fn parse(t: &str) -> Style {
        let mut s = Style::default();
        for (name, v) in t.lines().filter_map(|l| l.split_once('\t')) {
            let n = v.parse::<i32>();
            match (name, n) {
                ("font", _) => s.font = v.into(),
                ("text", Ok(n)) => s.text = n,
                ("bold", Ok(n)) => s.bold = n != 0,
                ("icon", Ok(n)) => s.icon = n,
                ("across", Ok(n)) => s.across = n,
                ("down", Ok(n)) => s.down = n,
                _ => {}
            }
        }
        s.within()
    }
    fn within(mut self) -> Style {
        self.text = self.text.clamp(6, 24);
        self.icon = self.icon.clamp(24, 128);
        self.across = self.across.clamp(6, 150);
        self.down = self.down.clamp(-33, 111);
        self
    }
    /// One step up (1) or down (-1), or a choice.
    pub fn changed(&self, what: Tune, way: i32) -> Style {
        let mut s = self.clone();
        match what {
            Tune::Font(0) => s.font.clear(),
            Tune::Font(i) => s.font = fonts().into_iter().nth(i - 1).unwrap_or_default(),
            Tune::Text => s.text += way,
            Tune::Bold => s.bold = !s.bold,
            Tune::Icon => s.icon += way * 8,
            Tune::Across => s.across += way * 4,
            Tune::Down => s.down += way * 4,
            Tune::Reset => s = Style::default(),
        }
        s.within()
    }
    /// `f` is the font of Windows. What has not been changed stays as it is there.
    pub fn apply(&self, f: &mut LOGFONTW, scale: f32) {
        if !self.font.is_empty() {
            f.lfFaceName = [0; 32];
            self.font.encode_utf16().take(31).zip(&mut f.lfFaceName).for_each(|(c, to)| *to = c);
        }
        if self.text != Style::default().text {
            f.lfHeight = -(self.text as f32 * scale * 96.0 / 72.0).round() as i32;
        }
        if self.bold {
            f.lfWeight = FW_BOLD.0 as i32;
        }
    }
}

unsafe extern "system" fn found(f: *const LOGFONTW, _: *const TEXTMETRICW, kind: u32, out: LPARAM) -> i32 {
    unsafe {
        let name = util::text(&(*f).lfFaceName);
        // Without those of old programs, for symbols, or for writing from top to bottom.
        if kind & TRUETYPE_FONTTYPE != 0 && (*f).lfCharSet != SYMBOL_CHARSET && !name.starts_with('@') {
            (*(out.0 as *mut Vec<String>)).push(name);
        }
    }
    1
}
/// The names of all that are installed.
pub fn fonts() -> Vec<String> {
    let mut out: Vec<String> = vec![];
    unsafe {
        let dc = GetDC(None);
        let any = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        EnumFontFamiliesExW(dc, &any, Some(found), LPARAM(&mut out as *mut _ as _), 0);
        ReleaseDC(None, dc);
    }
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_survive_the_file() {
        let s = Style { font: "Gill Sans MT".into(), text: 11, bold: true, icon: 64, across: 50, down: 3 };
        assert_eq!(Style::parse(&s.write()), s);
        assert_eq!(Style::parse("icon\tbig\nnonsense\n"), Style::default());
        assert_eq!(Style::parse("icon\t9999\n").icon, 128);
    }
    #[test]
    fn steps_end_somewhere() {
        let mut s = Style::default();
        assert_eq!((s.changed(Tune::Icon, 1).icon, s.changed(Tune::Icon, -1).icon), (56, 40));
        for _ in 0..50 {
            s = s.changed(Tune::Icon, 1).changed(Tune::Across, -1);
        }
        assert_eq!((s.icon, s.across), (128, 6));
        assert_eq!(s.changed(Tune::Reset, 0), Style::default());
    }
    #[test]
    fn fonts_are_listed_once() {
        let f = fonts();
        assert_eq!(f.iter().filter(|n| *n == "Segoe UI").count(), 1);
    }
}
