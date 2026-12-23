//! Windows' own English voice, and playing sound.
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR};
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// The text as a WAV file. `indian` prefers the voice for English in India, which says
/// names from there better, if this PC has it.
/// The English voices Windows has, by name: “Heera”, “David”.
pub fn english_voices() -> Vec<String> {
    let all = || -> windows::core::Result<Vec<String>> {
        let mut names = vec![];
        for v in SpeechSynthesizer::AllVoices()? {
            if String::from_utf16_lossy(&v.Language()?).starts_with("en") {
                let name = String::from_utf16_lossy(&v.DisplayName()?);
                // “Microsoft Heera” is Heera.
                names.push(name.trim_start_matches("Microsoft ").split(' ').next().unwrap_or(&name).to_string());
            }
        }
        Ok(names)
    };
    all().unwrap_or_default()
}

/// Read by the Windows voice with this name, if it has one.
pub fn english_as(text: &str, indian: bool, name: &str) -> Option<Vec<u8>> {
    let make = || -> windows::core::Result<Vec<u8>> {
        let voice = SpeechSynthesizer::new()?;
        let all: Vec<_> = SpeechSynthesizer::AllVoices()?.into_iter().collect();
        let named = all.iter().find(|v| v.DisplayName().is_ok_and(|n| String::from_utf16_lossy(&n).contains(name))).cloned();
        let speaks = |l: &str| all.iter().find(|v| v.Language().is_ok_and(|x| String::from_utf16_lossy(&x).starts_with(l))).cloned();
        if let Some(v) = named.filter(|_| !name.is_empty()).or_else(|| indian.then(|| speaks("en-IN")).flatten()).or_else(|| speaks("en")) {
            voice.SetVoice(&v)?;
        }
        let sound = voice.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
        let size = sound.Size()? as u32;
        let from = DataReader::CreateDataReader(&sound.GetInputStreamAt(0)?)?;
        from.LoadAsync(size)?.join()?;
        let mut out = vec![0u8; size as usize];
        from.ReadBytes(&mut out)?;
        Ok(out)
    };
    make().ok().filter(|w| w.len() > 44)
}

pub fn english(text: &str, indian: bool) -> Option<Vec<u8>> {
    english_as(text, indian, "")
}

/// Windows reads from here while it plays.
static NOW: Mutex<Vec<u8>> = Mutex::new(vec![]);

/// Starts playing a WAV file, and says how long it takes. What played before stops.
pub fn play(wav: Vec<u8>) -> Duration {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, Default::default());
    }
    *now = wav;
    let a_second = now.get(28..32).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    if a_second == 0 {
        return Duration::ZERO;
    }
    let ok = unsafe { PlaySoundW(PCWSTR(now.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) }.as_bool();
    if ok { Duration::from_secs_f64(now.len().saturating_sub(44) as f64 / a_second as f64) } else { Duration::ZERO }
}

pub fn quiet() {
    let _now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, Default::default());
    }
}

#[cfg(test)]
mod tests {
    /// `SERENE_OUT=folder cargo test -p serene-windows speaks -- --ignored`
    #[test]
    #[ignore = "needs a Windows voice"]
    fn speaks_english() {
        let wav = super::english("Milma milk is in your cart. Pringles aren't sold in this shop.", true).unwrap();
        std::fs::write(std::path::Path::new(&std::env::var("SERENE_OUT").expect("SERENE_OUT")).join("english.wav"), &wav).unwrap();
        println!("{} bytes, {:?} a second", wav.len(), &wav[24..32]);
    }
}
