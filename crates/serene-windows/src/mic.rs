//! Records from the microphone, only while Serene is listening.
use serene_core::listen::{loudness, Ear, Listener, BLOCK, RATE};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::Interface;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    GoOn,
    /// Use what was said so far.
    Finish,
    Cancel,
}

/// What Windows may do to the sound before Serene gets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Whatever the PC does to every app. Often noise and echo removal.
    Usual,
    /// Windows' own mode for speech recognition.
    Speech,
    /// As it comes from the microphone.
    Raw,
}

/// Nobody talks this softly. The same as the least that counts as talking.
const QUIET: f32 = 130.0;

type Every<'a> = &'a mut dyn FnMut(f32, &Listener);
type Sound = Result<Option<Vec<i16>>, String>;

fn why(e: windows::core::Error) -> String {
    match e.code().0 as u32 {
        0x8007_0005 => "Windows is blocking the microphone. Turn on microphone access for desktop apps in Settings, under Privacy & security.",
        0x8007_0490 => "I can’t find a microphone. Plug one in, then try again.",
        // Another app has it to itself.
        0x8889_000A => "Another app is using the microphone. Close it, then try again.",
        _ => "The microphone stopped working. Check it in Windows Settings, then try again.",
    }
    .into()
}

/// `None` means cancelled. `ask` is checked about 100 times a second. `every`
/// gets how loud it is, from 0 to 1, and what was heard so far, every 20 ms.
pub fn record(ask: &dyn Fn() -> Ask, every: Every) -> Sound {
    open(Mode::Usual, |input| hear(input, ask, every))
}

/// Keeps one microphone open and passes on every 20 ms of sound, until `on`
/// says no. Asked about 100 times a second, and 30 in a quiet room.
pub fn stream(on: &dyn Fn() -> bool, block: &mut dyn FnMut(&[i16])) -> Result<(), String> {
    open(Mode::Usual, |input| {
        let (mut rest, mut heard) = (Vec::<i16>::new(), Instant::now());
        let mut sound = Instant::now();
        while on() {
            let before = rest.len();
            take(input, &mut rest)?;
            if rest.len() > before {
                heard = Instant::now();
            } else if heard.elapsed() > Duration::from_secs(5) {
                return Err("The microphone stopped working. Check it in Windows Settings, then try again.".into());
            }
            let whole = rest.len() / BLOCK * BLOCK;
            if rest[..whole].chunks(BLOCK).any(|b| loudness(b) > QUIET) {
                sound = Instant::now();
            }
            rest[..whole].chunks(BLOCK).for_each(&mut *block);
            rest.drain(..whole);
            // Nothing is lost by looking less often: Windows keeps half a second.
            let calm = sound.elapsed() > Duration::from_millis(1500);
            std::thread::sleep(Duration::from_millis(if calm { 30 } else { 10 }));
        }
        Ok(())
    })
}

/// Everything the microphone gives until `stop`, for comparing modes on the
/// same words.
pub fn all_of_it(mode: Mode, stop: &dyn Fn() -> bool) -> Result<Vec<i16>, String> {
    open(mode, |input| {
        let mut sound = Vec::new();
        while !stop() {
            take(input, &mut sound)?;
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(sound)
    })
}

fn open<T>(mode: Mode, go: impl FnOnce(&IAudioCaptureClient) -> Result<T, String>) -> Result<T, String> {
    unsafe {
        let ready = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = listen(mode, go);
        if ready {
            CoUninitialize();
        }
        r
    }
}

fn listen<T>(mode: Mode, go: impl FnOnce(&IAudioCaptureClient) -> Result<T, String>) -> Result<T, String> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(why)?;
        let mic = all.GetDefaultAudioEndpoint(eCapture, eConsole).map_err(why)?;
        let client: IAudioClient = mic.Activate(CLSCTX_ALL, None).map_err(why)?;
        if mode != Mode::Usual {
            let wish = AudioClientProperties {
                cbSize: size_of::<AudioClientProperties>() as u32,
                eCategory: if mode == Mode::Speech { AudioCategory_Speech } else { AudioCategory_Other },
                Options: if mode == Mode::Raw { AUDCLNT_STREAMOPTIONS_RAW } else { AUDCLNT_STREAMOPTIONS_NONE },
                ..Default::default()
            };
            client.cast::<IAudioClient2>().and_then(|c| c.SetClientProperties(&wish)).map_err(why)?;
        }
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // Windows converts from whatever the microphone gives.
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 5_000_000, 0, &format, None).map_err(why)?;
        let input: IAudioCaptureClient = client.GetService().map_err(why)?;
        client.Start().map_err(why)?;
        let r = go(&input);
        let _ = client.Stop();
        r
    }
}

fn nothing(ear: &Listener) -> Sound {
    Err(if ear.silent() { "The microphone is muted or turned off." } else { "I didn’t hear anything. Try again a little louder." }.into())
}

/// Adds what the microphone has ready.
fn take(input: &IAudioCaptureClient, sound: &mut Vec<i16>) -> Result<(), String> {
    unsafe {
        while input.GetNextPacketSize().map_err(why)? > 0 {
            let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            input.GetBuffer(&mut data, &mut n, &mut flags, None, None).map_err(why)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                sound.resize(sound.len() + n as usize, 0);
            } else {
                sound.extend_from_slice(std::slice::from_raw_parts(data as *const i16, n as usize));
            }
            input.ReleaseBuffer(n).map_err(why)?;
        }
    }
    Ok(())
}

fn hear(input: &IAudioCaptureClient, ask: &dyn Fn() -> Ask, every: Every) -> Sound {
    let (mut ear, mut rest) = (Listener::default(), Vec::<i16>::new());
    // A microphone that sends nothing at all must not keep this waiting.
    let until = Instant::now() + Duration::from_secs(40);
    loop {
        match ask() {
            Ask::Cancel => return Ok(None),
            Ask::Finish if ear.spoke() => return Ok(Some(ear.sound)),
            Ask::Finish => return nothing(&ear),
            Ask::GoOn => {}
        }
        if Instant::now() > until {
            return nothing(&ear);
        }
        take(input, &mut rest)?;
        while rest.len() >= BLOCK {
            let block: Vec<i16> = rest.drain(..BLOCK).collect();
            let now = ear.push(&block);
            every((loudness(&block) / 5000.0).sqrt().min(1.0), &ear);
            match now {
                Ear::Finished => return Ok(Some(ear.sound)),
                Ear::Nothing => return nothing(&ear),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
