//! Everything Serene does through Windows itself.
#![cfg(windows)]
pub mod already;
pub mod apps;
pub mod desktop;
pub mod draw;
pub mod login;
pub mod marks;
pub mod mic;
pub mod pc;
pub mod picture;
pub mod renamed;
pub mod screen;
pub mod secret;
pub mod shell;
pub mod speak;

pub use desktop::WinDesktop;
pub use marks::Marks;

/// Work in real pixels on every screen. Call before any window exists.
pub fn init() {
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub(crate) fn wide(s: &str) -> windows::core::HSTRING {
    windows::core::HSTRING::from(s)
}

/// Ends this program when Serene ends, even if Serene crashes.
pub fn end_with_us(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::JobObjects::*;
    unsafe {
        let Ok(job) = CreateJobObjectW(None, None) else { return };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size_of_val(&info) as u32);
        // The job is left open on purpose. Windows closes it when Serene ends.
        let _ = AssignProcessToJobObject(job, windows::Win32::Foundation::HANDLE(child.as_raw_handle()));
    }
}

/// Bytes free on the drive that holds this folder, which may not exist yet.
pub fn free_space(folder: &std::path::Path) -> Option<u64> {
    let near = folder.ancestors().find(|p| p.is_dir())?;
    let mut free = 0;
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&windows::core::HSTRING::from(near), Some(&mut free), None, None).ok()? };
    Some(free)
}

/// Is Microsoft's C++ runtime here? Serene has its own, but the speech and
/// local AI programs need it, and a fresh Windows doesn't have it.
pub fn has_runtime() -> bool {
    use windows::Win32::System::LibraryLoader::*;
    ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"].iter().all(|f| unsafe {
        let found = LoadLibraryExW(&wide(f), None, LOAD_LIBRARY_SEARCH_SYSTEM32);
        found.map(|h| drop(windows::Win32::Foundation::FreeLibrary(h))).is_ok()
    })
}

/// Bytes of memory in this PC.
pub fn memory() -> Option<u64> {
    use windows::Win32::System::SystemInformation::*;
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some(m.ullTotalPhys)
}

/// Whether Windows is set to an English region, such as en-IN or en-GB.
pub fn speaks_english() -> bool {
    let mut name = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    n > 2 && String::from_utf16_lossy(&name[..n as usize - 1]).to_lowercase().starts_with("en")
}

/// “20 Dec 22:41:05”, as the clock on this PC says.
pub fn clock() -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02} {} {:02}:{:02}:{:02}", t.wDay, MONTHS[(t.wMonth.clamp(1, 12) - 1) as usize], t.wHour, t.wMinute, t.wSecond)
}
