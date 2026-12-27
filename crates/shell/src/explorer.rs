//! What has to do with Explorer: that it has started, for the first time or again, and the shortcuts it answers.
use crate::app::{App, Tick};
use smooth_platform::{alone, media, taskbar, util, wins};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    pub fn explorer_started(&mut self) {
        // A new taskbar knows nothing about the old one, nor about our strips.
        if !self.run.trial {
            taskbar::cover_again();
        }
        // Without Explorer the message is our own, for the tray, and the room for the bar is still kept.
        if !alone::alone() {
            for s in &mut self.screens {
                s.forget_strip();
            }
        }
        self.reserve();
        self.after(Tick::Cover, 1500);
        let _ = self.to.media.send(media::Cmd::Explorer);
    }
    /// What Windows does with Win and a letter. Only asked for when Windows did not get to see the keys, or Explorer is not there to act on them.
    pub fn native(&mut self, k: VIRTUAL_KEY, shift: bool) {
        let program = match k {
            VK_L => return util::session::lock(),
            VK_UP | VK_DOWN => return wins::resize(wins::foreground(), k == VK_UP),
            VK_S if shift => "ms-screenclip:",
            VK_G => "ms-gamebar:",
            VK_I => "ms-settings:",
            VK_P => "DisplaySwitch.exe",
            VK_E => {
                self.close(false);
                return util::thread("open", || {
                    alone::open_files();
                });
            }
            VK_R => {
                self.close(false);
                return util::thread("run", || {
                    taskbar::run_dialog();
                });
            }
            VK_D | VK_M => return self.show_desktop(),
            _ => return,
        };
        self.close(false);
        util::thread("open", move || {
            util::run(program, "", false);
        });
    }
}
