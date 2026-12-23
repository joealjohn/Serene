//! Text copied in another app can be pasted. This runs in a window station of its
//! own, which has its own clipboard, so what somebody copied is never touched.
use egui_winit::clipboard::Clipboard;
use windows::core::PCWSTR;
use windows::Win32::System::StationsAndDesktops::{CreateWindowStationW, GetProcessWindowStation, GetUserObjectInformationW, SetProcessWindowStation, UOI_NAME};

#[test]
fn reads_what_another_app_copied() {
    unsafe {
        const ALL: u32 = 0x37F;
        let own = CreateWindowStationW(PCWSTR::null(), 0, ALL, None).unwrap();
        SetProcessWindowStation(own).unwrap();
        // The one people use is called WinSta0. Never go near its clipboard.
        let mut name = [0u16; 128];
        let now = windows::Win32::Foundation::HANDLE(GetProcessWindowStation().unwrap().0);
        GetUserObjectInformationW(now, UOI_NAME, Some(name.as_mut_ptr() as *mut _), 256, None).unwrap();
        let name = String::from_utf16_lossy(&name);
        assert!(!name.to_lowercase().starts_with("winsta0"), "{name}");
    }
    // Two of them share text only through Windows.
    let (mut other, mut ours) = unsafe { (Clipboard::new(None), Clipboard::new(None)) };
    // It can keep what an earlier run left, so the words differ each time.
    let words = format!("sk-ant-pretend-{:?}", std::time::SystemTime::now());
    assert_ne!(ours.get().as_deref(), Some(&words[..]));
    other.set_text(words.clone());
    assert_eq!(ours.get(), Some(words));
}
