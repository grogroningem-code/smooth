//! Offers the "now playing" component of Windows 10, which Explorer otherwise does, for as long as this runs.
//! `cargo run --profile fast -p smooth-platform --example nowplaying -- 60` keeps it for 60 seconds.
//! Then it gives the list back and stays for another 12 seconds. With `anyway` after the number it does so beside another keeper.
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;

const MANAGER: GUID = GUID::from_u128(0xBCBB9860_C012_4AD7_A938_6E337AE6ABA5);

fn main() -> Result<()> {
    let seconds = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(60);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let taken = CoCreateInstance::<_, IUnknown>(&MANAGER, None, CLSCTX_LOCAL_SERVER);
        println!("before: {:?}", taken.as_ref().map(|_| "somebody offers it").map_err(|e| e.code()));
        if taken.is_ok() && std::env::args().nth(2).as_deref() != Some("anyway") {
            return Ok(());
        }
        let dll = LoadLibraryExW(w!("NPSM.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        // No arguments: read in the machine code of 10.0.19041.7811. It also tells the players that there is a new one.
        let register = GetProcAddress(dll, s!("RegisterNowPlayingSessionManagerFactory")).ok_or_else(Error::from_thread)?;
        let r = HRESULT(register() as i32);
        println!("offered for {seconds} s: {r:?}");
        r.ok()?;
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        if let Some(f) = GetProcAddress(dll, s!("UnregisterNowPlayingSessionManagerFactory")) {
            f();
            println!("given back; still here for 12 s");
            std::thread::sleep(std::time::Duration::from_secs(12));
        }
    }
    Ok(())
}
