//! The icons, each on its own. The list the shell keeps of them all comes with every size of every icon it has seen.
use smooth_platform::util;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Icon(pub HICON);
// Never changed once it is there.
unsafe impl Send for Icon {}
unsafe impl Sync for Icon {}
impl Drop for Icon {
    fn drop(&mut self) {
        let _ = unsafe { DestroyIcon(self.0) };
    }
}
fn own(i: HICON) -> Option<Arc<Icon>> {
    (!i.is_invalid()).then(|| Arc::new(Icon(i)))
}

fn load(file: PCWSTR, index: i32, flags: u32, size: u32) -> Option<Arc<Icon>> {
    let mut i = HICON::default();
    let _ = unsafe { SHDefExtractIconW(file, index, flags, Some(&mut i), None, size) };
    own(i)
}
/// One of those that come with Windows, or what the user has put in its place: `file,number` under a name in the registry.
pub fn stock(index: i32, other: Option<&str>, size: u32) -> Option<Arc<Icon>> {
    let changed = other.and_then(|n| util::reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons", n));
    if let Some((file, i)) = changed.as_ref().and_then(|c| c.rsplit_once(',')) {
        return load(PCWSTR(HSTRING::from(file).as_ptr()), i.trim().parse().unwrap_or(0), 0, size);
    }
    load(w!("shell32.dll"), index, 0, size)
}
/// The picture of an item, as the shell would show it, but without the arrow.
pub fn of(f: &IShellFolder, p: *const ITEMIDLIST, size: u32) -> Option<Arc<Icon>> {
    unsafe {
        let i: IShellItemImageFactory = SHCreateItemWithParent(None, f, p).ok()?;
        let b = i.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_ICONONLY).ok()?;
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: b, ..Default::default() });
        let _ = DeleteObject(b.into());
        let _ = DeleteObject(mask.into());
        own(icon.ok()?)
    }
}
