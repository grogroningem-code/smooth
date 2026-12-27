//! Tries out what replaces Explorer: `alone files|desktop|run|snip|free|keep|wallpaper`. Explorer has to be closed.
use smooth_platform::{alone, taskbar, util, wallpaper};
use std::time::Duration;

fn main() {
    let what = std::env::args().nth(1).unwrap_or_default();
    println!("alone: {}", alone::alone());
    let m = util::monitors().into_iter().find(|m| m.primary).unwrap();
    let area = |cut: i32| windows::Win32::Foundation::RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h - cut };
    match what.as_str() {
        "files" => println!("opened: {}", alone::open_files()),
        "desktop" => alone::toggle_desktop(),
        // Twice from one process: what was hidden is only known here.
        "desktop2" => {
            alone::toggle_desktop();
            std::thread::sleep(Duration::from_secs(2));
            alone::toggle_desktop();
        }
        "run" => {
            println!("in front: {}", taskbar::run_dialog());
            std::thread::sleep(Duration::from_secs(4));
        }
        "snip" => println!("opened: {}", util::run("ms-screenclip:", "", false)),
        "free" => alone::keep_to(area(0)),
        "keep" => alone::keep_to(area(58)),
        _ => println!("{}", if matches!(wallpaper::current(m.x + 9, m.y + 9), wallpaper::Picture::File(_)) { "a picture" } else { "a colour" }),
    }
    println!("free for windows: {:?}", taskbar::work_area(m.id));
}
