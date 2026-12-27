//! Pretends to play something, to test the media controls: `player [seconds]`. Says when it is told to play or pause.
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() -> Result<()> {
    let seconds: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(60);
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Test player"), WS_OVERLAPPED, 0, 0, 10, 10, None, None, None, None)?;
        let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let c: SystemMediaTransportControls = interop.GetForWindow(h)?;
        c.SetIsEnabled(true)?;
        c.SetIsPlayEnabled(true)?;
        c.SetIsPauseEnabled(true)?;
        c.ButtonPressed(&TypedEventHandler::new(|c: Ref<SystemMediaTransportControls>, a: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            let b = a.ok()?.Button()?;
            println!("told: {}", if b == SystemMediaTransportControlsButton::Pause { "pause" } else { "play" });
            c.ok()?.SetPlaybackStatus(if b == SystemMediaTransportControlsButton::Pause { MediaPlaybackStatus::Paused } else { MediaPlaybackStatus::Playing })
        }))?;
        let d = c.DisplayUpdater()?;
        d.SetType(MediaPlaybackType::Music)?;
        d.MusicProperties()?.SetTitle(h!("Smooth test tone"))?;
        d.Update()?;
        c.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
        println!("playing");
        SetTimer(Some(h), 1, seconds as u32 * 1000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_TIMER {
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
