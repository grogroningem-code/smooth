//! Does the media part find the players again after the program that kept the list of them has ended?
//! Needs Explorer and Smooth closed, and the examples `nowplaying` (in the part of Explorer) and `player` built.
use smooth_platform::media::{self, Cmd};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn main() {
    let dir = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let run = |name: &str, seconds: &str| Command::new(dir.join(name)).arg(seconds).spawn().unwrap();
    let wait = |s| std::thread::sleep(Duration::from_secs(s));
    let mut keeper = run("nowplaying.exe", "60");
    wait(1);
    let mut player = run("player.exe", "60");
    wait(1);
    let seen = Arc::new(Mutex::new(vec![]));
    let s = seen.clone();
    let tx = media::start(Arc::new(|_| {}), Arc::new(move |p| *s.lock().unwrap() = p));
    let found = || seen.lock().unwrap().iter().any(|p| p.app == "player.exe");
    wait(2);
    let before = found();
    let _ = keeper.kill();
    wait(1);
    let _ = tx.send(Cmd::Explorer);
    wait(4);
    // The list from before would still be there if nobody had asked again, so make the player change.
    let changes = found();
    let _ = player.kill();
    wait(2);
    let after = found();
    let ok = before && changes && !after;
    println!("found before: {before}, after the takeover: {changes}, once the player has ended: {after}: {}", if ok { "good" } else { "BAD" });
    std::process::exit(!ok as i32);
}
