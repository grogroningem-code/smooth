//! Tests for when Explorer is not running.
use super::*;
const ON: On = On { win_only: false, win: true, alt_tab: true, volume: true, clips: true, notes: true, switching: false, deaf: false };

#[test]
fn its_shortcuts_are_ours_and_do_not_open_start() {
    crate::alone::KEYS.set(true);
    let mut m = Machine::default();
    let (win, d) = (VK_LWIN.0, VK_D.0);
    let v = [(win, true), (d, true), (d, true), (d, false), (win, false)].map(|(k, down)| m.step(k, down, &ON, 0, false));
    // Windows has seen Win go down. Without another key it would open its own Start.
    assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Native(d, false)) });
    for v in &v[2..4] {
        assert_eq!(*v, Verdict { swallow: true, mask: false, key: None }, "held down it counts once");
    }
    assert_eq!(v[4], Verdict::default(), "Start must not open afterwards");
    let v = [(win, true), (VK_I.0, true), (VK_I.0, false), (win, false)].map(|(k, down)| m.step(k, down, &ON, 0, false));
    assert!(v.iter().all(|v| *v == Verdict::default()), "Windows does this one itself");
}
