//! Volume, brightness, lock and the state of this PC, straight through Windows.
use serene_core::notes::Level;
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::{eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::*;

type Try<T> = Result<T, String>;

/// Returns what it is now.
pub fn volume(l: Level) -> Try<u8> {
    let go = || -> windows::core::Result<u8> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let v: IAudioEndpointVolume = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            let to = l.from((v.GetMasterVolumeLevelScalar()? * 100.0).round() as u8);
            v.SetMasterVolumeLevelScalar(to as f32 / 100.0, std::ptr::null())?;
            // Louder is meant to be heard.
            if to > 0 && !matches!(l, Level::By(n) if n <= 0) {
                v.SetMute(false, std::ptr::null())?;
            }
            Ok(to)
        }
    };
    go().map_err(|_| "Windows has no speaker to change right now".into())
}

pub fn brightness(l: Level) -> Try<u8> {
    match laptop(l) {
        Ok(Some(to)) => Ok(to),
        _ => monitors(l).ok_or_else(|| "this screen can’t be dimmed by the PC. Its own buttons can".into()),
    }
}

/// The screen of a laptop. `None` if there is none.
fn laptop(l: Level) -> windows::core::Result<Option<u8>> {
    unsafe {
        let find: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let wmi = find.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)?;
        // 10 is Windows' own way to sign in, 0 means no other service.
        CoSetProxyBlanket(&wmi, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
        let first = |q: &str| -> windows::core::Result<Option<IWbemClassObject>> {
            let hits = wmi.ExecQuery(&BSTR::from("WQL"), &BSTR::from(q), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
            let (mut row, mut n) = ([None], 0);
            hits.Next(4000, &mut row, &mut n).ok()?;
            Ok(row[0].take())
        };
        let get = |o: &IWbemClassObject, name: PCWSTR| -> windows::core::Result<VARIANT> {
            let mut v = VARIANT::default();
            o.Get(name, 0, &mut v, None, None)?;
            Ok(v)
        };
        let Some(now) = first("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")? else { return Ok(None) };
        let now = u16::try_from(&get(&now, w!("CurrentBrightness"))?).or_else(|_| i32::try_from(&get(&now, w!("CurrentBrightness"))?).map(|n| n as u16))?;
        let to = l.from(now as u8);
        let Some(screen) = first("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")? else { return Ok(None) };
        let path = BSTR::try_from(&get(&screen, w!("__PATH"))?)?;
        let mut class = None;
        wmi.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)?;
        let mut with = None;
        class.ok_or(E_FAIL)?.GetMethod(w!("WmiSetBrightness"), 0, &mut with, std::ptr::null_mut())?;
        let with = with.ok_or(E_FAIL)?.SpawnInstance(0)?;
        with.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
        with.Put(w!("Brightness"), 0, &VARIANT::from(to), 0)?;
        wmi.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &with, None, None)?;
        Ok(Some(to))
    }
}

/// Screens with their own cable, if they listen to the PC.
fn monitors(l: Level) -> Option<u8> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> windows::core::BOOL {
        unsafe { (*(all.0 as *mut Vec<HMONITOR>)).push(m) };
        true.into()
    }
    let (mut all, mut done): (Vec<HMONITOR>, _) = (vec![], None);
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize));
        for m in all {
            let mut n = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut real = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m, &mut real).is_err() {
                continue;
            }
            for p in &real {
                let h = p.hPhysicalMonitor;
                let (mut least, mut now, mut most) = (0, 0, 0);
                if GetMonitorBrightness(h, &mut least, &mut now, &mut most) != 0 && most > least {
                    let to = l.from(((now.saturating_sub(least)) * 100 / (most - least)) as u8);
                    if SetMonitorBrightness(h, least + (most - least) * to as u32 / 100) != 0 {
                        done = Some(to);
                    }
                }
            }
            let _ = DestroyPhysicalMonitors(&real);
        }
    }
    done
}

pub fn lock() -> Try<()> {
    unsafe { windows::Win32::System::Shutdown::LockWorkStation() }.map_err(|_| "Windows didn’t lock the PC".into())
}

pub fn status() -> String {
    let mut out = vec![];
    unsafe {
        let mut p = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut p).is_ok() && p.BatteryLifePercent <= 100 {
            let left = if p.ACLineStatus == 0 && p.BatteryLifeTime != u32::MAX { format!(", about {} minutes left", p.BatteryLifeTime / 60) } else { String::new() };
            out.push(format!("battery {} %, {}{left}", p.BatteryLifePercent, if p.ACLineStatus == 1 { "plugged in" } else { "not plugged in" }));
        }
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            out.push(format!("memory {} % used of {} GB", m.dwMemoryLoad, (m.ullTotalPhys as f64 / 1e9 / 1.0737).round()));
        }
        let drive = std::env::var("SystemDrive").unwrap_or("C:".into()) + "\\";
        if let Some(free) = crate::free_space(std::path::Path::new(&drive)) {
            out.push(format!("{} GB free on {drive}", free >> 30));
        }
        let busy = || {
            let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
            let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
            Some((n(idle), n(kernel) + n(user)))
        };
        let was = busy();
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let (Some(a), Some(b)) = (was, busy()) {
            let all = (b.1 - a.1).max(1);
            out.push(format!("processor {} % busy", all.saturating_sub(b.0 - a.0) * 100 / all));
        }
        out.push(format!("running for {} hours", GetTickCount64() / 3_600_000));
    }
    format!("This PC: {}.", out.join(", "))
}

/// “2026-12-23 18:05:25”
pub fn now() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pc_and_changes_nothing() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let s = status();
        assert!(s.contains("memory") && s.contains("processor"), "{s}");
        // By nothing at all, so this only shows that it can.
        let t = std::time::Instant::now();
        let v = volume(Level::By(0));
        let one = t.elapsed();
        let b = brightness(Level::By(0));
        println!("{s} volume {v:?} in {one:?}, brightness {b:?} in {:?}", t.elapsed() - one);
    }
}
