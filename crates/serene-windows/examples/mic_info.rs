//! Says which microphone Windows gives Serene, and which filters are on it. Records nothing.
use windows::core::{Interface, GUID};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

const NAMES: [(u32, &str); 8] = [
    (0x6f64adbe, "echo cancellation"),
    (0x6f64adbf, "noise suppression"),
    (0x6f64adc0, "automatic gain"),
    (0x6f64adc1, "beamforming"),
    (0x6f64adc2, "tone removal"),
    (0x6f64adc3, "equalizer"),
    (0x6f64add0, "deep noise suppression"),
    (0x6f64adce, "far-field beamforming"),
];
fn name(g: &GUID) -> String {
    NAMES.iter().find(|n| n.0 == g.data1).map(|n| n.1.into()).unwrap_or(format!("{g:?}"))
}

fn main() -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        for (who, role) in [("normal", eConsole), ("calls", eCommunications)] {
            let mic = all.GetDefaultAudioEndpoint(eCapture, role)?;
            println!("{who}: {}", mic.GetId()?.to_string().unwrap_or_default());
        }
        let mic = all.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        for (what, category, options) in [
            ("as now", AudioCategory_Other, AUDCLNT_STREAMOPTIONS_NONE),
            ("speech", AudioCategory_Speech, AUDCLNT_STREAMOPTIONS_NONE),
            ("raw", AudioCategory_Other, AUDCLNT_STREAMOPTIONS_RAW),
        ] {
            let client: IAudioClient2 = mic.Activate(CLSCTX_ALL, None)?;
            let p = AudioClientProperties { cbSize: size_of::<AudioClientProperties>() as u32, eCategory: category, Options: options, ..Default::default() };
            if let Err(e) = client.SetClientProperties(&p) {
                println!("{what}: can't ({e})");
                continue;
            }
            let f = client.GetMixFormat()?;
            let (rate, channels) = ((*f).nSamplesPerSec, (*f).nChannels);
            if let Err(e) = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 5_000_000, 0, f, None) {
                println!("{what}: won't open ({e})");
                continue;
            }
            let effects = client.cast::<IAudioClient>()?.GetService::<IAudioEffectsManager>().and_then(|m| {
                let (mut list, mut n) = (std::ptr::null_mut(), 0);
                m.GetAudioEffects(&mut list, &mut n)?;
                Ok((0..n as usize).map(|i| { let e = &*list.add(i); format!("{} {}", name(&e.id), if e.state.0 == 1 { "on" } else { "off" }) }).collect::<Vec<_>>())
            });
            println!("{what}: {rate} Hz, {channels} channels, filters {effects:?}");
        }
    }
    Ok(())
}
