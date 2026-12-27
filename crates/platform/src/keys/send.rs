//! Keys pressed by the program itself.
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Marks them, so that the hook lets them pass.
pub const OURS: usize = 0x534d_4f4f;

/// False if Windows did not take it.
pub fn mask_key() -> bool {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe { SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32) == 2 }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}
