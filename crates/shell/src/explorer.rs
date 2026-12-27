//! What to do when Explorer has started, for the first time or again.
use crate::app::{App, Tick};
use smooth_platform::{media, taskbar};

impl App {
    pub fn explorer_started(&mut self) {
        // A new taskbar knows nothing about the old one, nor about our strips.
        if !self.run.trial {
            taskbar::cover_again();
        }
        for s in &mut self.screens {
            s.forget_strip();
        }
        self.reserve();
        self.after(Tick::Cover, 1500);
        let _ = self.to.media.send(media::Cmd::Explorer);
    }
}
