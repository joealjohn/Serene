//! Gets the local AI once, with one click. Every file is checked against a
//! fixed fingerprint before it's used, and a stopped download carries on later.
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct Part {
    pub name: &'static str,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub opens: Option<Zip>,
}

/// Where a zip goes, the program that must be in it, and how to open it.
pub struct Zip {
    folder: &'static str,
    program: &'static str,
    how: &'static [&'static str],
}

const QWEN: &str = "https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF/resolve/52d6c8ffea26cc873ac5ad116f8631268d7eb503/";
/// Asked for in pieces, so one that stalls is given up and asked for again.
const PIECE: u64 = 32 << 20;
const TRIES: u32 = 5;

pub fn files() -> Vec<Part> {
    let part = |name: &'static str, url: String, size, sha: &str, opens| Part { name, url, size, sha256: sha.into(), opens };
    let engine = Zip { folder: "engine", program: "llama-server.exe", how: &[] };
    let speech = Zip {
        folder: "speech",
        program: "whisper-server.exe",
        how: &["--strip-components=1", "Release/whisper-server.exe", "Release/whisper.dll", "Release/ggml*"],
    };
    vec![
        part(
            "engine.zip",
            "https://github.com/ggml-org/llama.cpp/releases/download/b13435/llama-b13435-bin-win-vulkan-x64.zip".into(),
            30_929_806,
            "3944d9c22ea564b768eff65086dd701686912b9d4c4f88306dff6fe9c35fffc4",
            Some(engine),
        ),
        part(
            "speech.zip",
            "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip".into(),
            9_168_428,
            "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
            Some(speech),
        ),
        part(
            crate::whisper::MODEL,
            format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{}", crate::whisper::MODEL),
            59_707_625,
            "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
            None,
        ),
        part(
            crate::whisper::CAREFUL,
            format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{}", crate::whisper::CAREFUL),
            190_085_487,
            "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
            None,
        ),
        part(crate::server::EYES, format!("{QWEN}{}", crate::server::EYES), 819_394_848, "c3d5afbef5287953acd57b4043d2269456e5761a4eaccb3b71b062996970aea5", None),
        part(crate::server::MODEL, format!("{QWEN}{}", crate::server::MODEL), 1_107_409_952, "089d75c52f4b7ffc56ba998ffc50aae89fcafc755f9e7208aacca281dca6c2ae", None),
    ]
}

/// Malayalam speech, only for somebody who picks it.
pub fn malayalam() -> Vec<Part> {
    use crate::malayalam::{EARS, VOCAB, WORDS};
    let part = |name: &'static str, file: &str, size, sha: &str| Part {
        name,
        url: format!("https://huggingface.co/adalat-ai/koyal-ml-120m-1.0-onnx/resolve/ed18dec018d95dd099ce22dbd6e951dd1e28bf55/{file}"),
        size,
        sha256: sha.into(),
        opens: None,
    };
    vec![
        part(VOCAB, "vocab.txt", 6_378, "c2db7814441179ee8eb587120d9449fc398971b3197aa53136e0f104625ebfa4"),
        part(WORDS, "decoder_joint-model.int8.onnx", 15_525_158, "354d3daef927028d60be6276b1e13a0161e26540936de3270bddb547369ef488"),
        part(EARS, "encoder-model.int8.onnx", 185_341_627, "ad348c42d49b500fd6b46b2bc895827adb596d484af7939964ec2ece46cab431"),
        Part {
            name: "onnx.zip",
            url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip".into(),
            size: 96_945_131,
            sha256: "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127".into(),
            opens: Some(Zip { folder: "onnx", program: "onnxruntime.dll", how: &["--strip-components=2", "*/lib/onnxruntime.dll", "*/lib/onnxruntime_providers_shared.dll"] }),
        },
    ]
}

/// Hindi speech. It needs Malayalam's engine, so both come together.
pub fn hindi() -> Vec<Part> {
    let [ears, words, vocab] = crate::malayalam::HINDI;
    let part = |name: &'static str, file: &str, size, sha: &str| Part {
        name,
        url: format!("https://huggingface.co/adalat-ai/koyal-hi-120m-1.0-onnx/resolve/7430294230d0eb468efaba028bf410226a8c5ca4/{file}"),
        size,
        sha256: sha.into(),
        opens: None,
    };
    vec![
        part(vocab, "vocab.txt", 6_038, "2b079c26dfcb4e9246f9703f1f16aff11b1abd2950d28ca1d9af5a1cd79d6e54"),
        part(words, "decoder_joint-model.int8.onnx", 15_525_158, "968a68c582b2fe6b396ea3ecba2cb1be7dbf009283c2d284cac3ca6928942cbe"),
        part(ears, "encoder-model.int8.onnx", 185_341_627, "105864927eba071e4974397d7034921f053ee96083a6a56a6a06160ef99612c2"),
    ]
}

/// Voices for Malayalam and Hindi. Without speech in those languages, their engine has
/// to come as well.
pub fn voices() -> Vec<Part> {
    use crate::mouth::{HINDI, MALAYALAM, SOUND};
    let part = |name: &'static str, from: &str, file: &str, size, sha: &str| Part { name, url: format!("https://huggingface.co/sulabhkatiyar/indic-tiny-tts-{from}/resolve/{}/{file}", if from == "hindi" { "0ec944736087f6815201c3efc6403e58b24ae091" } else { "4a95a196354826c52729065d46da2fa3d4d1dd31" }), size, sha256: sha.into(), opens: None };
    let mut all = vec![
        part(MALAYALAM[2], "malayalam", "config.json", 3_339, "ed92c6bab592ca156d18914bc1610aceee42c17eae4a0feb9a3d1cc4aeacc91a"),
        part(MALAYALAM[0], "malayalam", "onnx/text_encoder.onnx", 17_697_886, "0effe5e255503c531b4fdc53d7f77ce1e8d03055f5d99e1b8db9d98a335b2c75"),
        part(MALAYALAM[1], "malayalam", "onnx/flow_decoder.onnx", 19_169_253, "b8bed09b9c34d9dc8495e05a3b85ca1f8ad1fa0c8828cd8d6c0269a4d4b86ae8"),
        part(HINDI[2], "hindi", "config.json", 3_443, "7c0710fd9fa97e61c89459616dc3d7168fc051e3ba766497b201ac1a109e077f"),
        part(HINDI[0], "hindi", "onnx/text_encoder.onnx", 17_695_838, "38df505ea822800d91a13bdc4a670f81ee964e9e0fe24a705590859fe7cfd08f"),
        part(HINDI[1], "hindi", "onnx/flow_decoder.onnx", 19_169_253, "923a0472ec4d4c05c43bfc8ea512f8f762cf447b9f6ce1f01043144e1f6d1252"),
        part(SOUND, "malayalam", "onnx/vocoder.onnx", 54_150_036, "44d36238a761750447038895ab194e2378f6f4ba2c2d089a4766fa52810ef353"),
    ];
    if crate::malayalam::folder().is_none() {
        all.extend(malayalam().into_iter().filter(|p| p.opens.is_some()));
    }
    all
}

/// A better voice for English and Hindi: Supertone's Supertonic 3, about 400 MB.
pub fn english_voice() -> Vec<Part> {
    let part = |name: &'static str, file: &str, size, sha: &str| Part { name, url: format!("https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/{file}"), size, sha256: sha.into(), opens: None };
    let f = crate::tonic::FILES;
    let mut all = vec![
        part(f[4], "onnx/tts.json", 8_253, "42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09"),
        part(f[5], "onnx/unicode_indexer.json", 277_676, "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f"),
        part(crate::tonic::VOICES[0], "voice_styles/F1.json", 292_046, "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2"),
        part(crate::tonic::VOICES[1], "voice_styles/M1.json", 291_748, "e35604687f5d23694b8e91593a93eec0e4eca6c0b02bb8ed69139ab2ea6b0a5b"),
        part(crate::tonic::VOICES[2], "voice_styles/F2.json", 292_423, "7c722c6a72707b1a77f035d67f0d1351ba187738e06f7683e8c72b1df3477fc6"),
        part(crate::tonic::VOICES[3], "voice_styles/M2.json", 292_055, "b76cbf62bac707c710cf0ae5aba5e31eea1a6339a9734bfae33ab98499534a50"),
        part(f[0], "onnx/duration_predictor.onnx", 3_700_147, "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db"),
        part(f[1], "onnx/text_encoder.onnx", 36_416_150, "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff"),
        part(f[3], "onnx/vocoder.onnx", 101_424_195, "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba"),
        part(f[2], "onnx/vector_estimator.onnx", 256_534_781, "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c"),
    ];
    if crate::malayalam::folder().is_none() {
        all.extend(malayalam().into_iter().filter(|p| p.opens.is_some()));
    }
    all
}

/// Knows the owner's voice: WeSpeaker's ResNet34, 26.5 MB.
pub fn voice_id() -> Vec<Part> {
    let mut all = vec![Part {
        name: crate::voiceid::MODEL,
        url: "https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM/resolve/f0c48c298fd835726c27956a5d617bad7115627e/voxceleb_resnet34_LM.onnx".into(),
        size: 26_530_309,
        sha256: "7bb2f06e9df17cdf1ef14ee8a15ab08ed28e8d0ef5054ee135741560df2ec068".into(),
        opens: None,
    }];
    if crate::malayalam::folder().is_none() {
        all.extend(malayalam().into_iter().filter(|p| p.opens.is_some()));
    }
    all
}

/// Where a new download goes.
pub fn home() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Serene").join("local-ai"))
}

pub fn total(files: &[Part]) -> u64 {
    files.iter().map(|f| f.size).sum()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    Stopped,
    Failed(String),
}

fn failed(t: &str) -> Trouble {
    Trouble::Failed(t.into())
}

fn size_of(p: &Path) -> u64 {
    fs::metadata(p).map_or(0, |m| m.len())
}

fn part_name(folder: &Path, f: &Part) -> PathBuf {
    folder.join(format!("{}.part", f.name))
}

/// Why this PC can't have it, in plain words.
pub fn check_pc(folder: &Path, files: &[Part]) -> Result<(), String> {
    let have: u64 = files.iter().map(|f| size_of(&folder.join(f.name)).max(size_of(&part_name(folder, f)))).sum();
    // Room to unpack, and some to spare.
    let need = total(files).saturating_sub(have) + (500 << 20);
    match serene_windows::free_space(folder) {
        Some(free) if free < need => return Err(format!("That needs {:.1} GB of free space. This drive has {:.1} GB.", need as f64 / 1e9, free as f64 / 1e9)),
        _ => {}
    }
    if !serene_windows::has_runtime() {
        return Err("This needs Microsoft’s free Visual C++ runtime first. Get it at aka.ms/vs/17/release/vc_redist.x64.exe, then try again.".into());
    }
    match serene_windows::memory() {
        // Speech alone is small.
        Some(m) if m < 7 << 30 && total(files) > 1 << 30 => Err("Local AI needs at least 8 GB of memory, and this PC has less.".into()),
        _ => Ok(()),
    }
}

/// Downloads whatever is missing. `tell` hears how many bytes are here so far.
pub fn get(files: &[Part], folder: &Path, stop: &AtomicBool, tell: &mut dyn FnMut(u64)) -> Result<(), Trouble> {
    fs::create_dir_all(folder).map_err(|_| failed("I couldn’t make a folder for the local AI."))?;
    let mut before = 0;
    for f in files {
        let here = folder.join(f.name);
        let unpacked = f.opens.as_ref().is_some_and(|z| folder.join(z.folder).join(z.program).is_file());
        // A file only gets its real name after it was checked.
        if !unpacked && size_of(&here) != f.size {
            one(f, folder, stop, &mut |n| tell(before + n))?;
        }
        if let (Some(z), false) = (&f.opens, unpacked) {
            unpack(folder, &here, z)?;
        }
        before += f.size;
        tell(before);
    }
    Ok(())
}

fn one(f: &Part, folder: &Path, stop: &AtomicBool, tell: &mut dyn FnMut(u64)) -> Result<(), Trouble> {
    let part = part_name(folder, f);
    let disk = |_| failed("I couldn’t save the download. Check that the drive isn’t full.");
    let stopped = || stop.load(Ordering::Relaxed);
    if size_of(&part) > f.size {
        let _ = fs::remove_file(&part);
    }
    let mut hash = Sha256::new();
    let (mut done, mut buf) = (0u64, vec![0u8; 256 << 10]);
    // What's left from last time counts towards the fingerprint too.
    if let Ok(mut old) = File::open(&part) {
        loop {
            if stopped() {
                return Err(Trouble::Stopped);
            }
            let n = old.read(&mut buf).map_err(disk)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            done += n as u64;
            tell(done);
        }
    }
    let mut out = OpenOptions::new().create(true).write(true).truncate(false).open(&part).map_err(disk)?;
    out.seek(std::io::SeekFrom::Start(done)).map_err(disk)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(f.url.starts_with("https://"))
        .http_status_as_error(false)
        .user_agent("Serene")
        .timeout_resolve(Some(Duration::from_secs(15)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .build()
        .into();
    let mut tries = 0;
    while done < f.size {
        if stopped() {
            return Err(Trouble::Stopped);
        }
        let from = done;
        let last = (done + PIECE).min(f.size) - 1;
        if let Ok(mut res) = agent.get(&f.url).header("Range", format!("bytes={done}-{last}")).call() {
            match res.status().as_u16() {
                206 if res.headers().get("content-range").and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with(&format!("bytes {done}-"))) => {}
                // This server sends the whole file every time, so start over.
                200 => {
                    out.set_len(0).map_err(disk)?;
                    out.rewind().map_err(disk)?;
                    (hash, done) = (Sha256::new(), 0);
                }
                404 | 410 => return Err(failed("That download isn’t there any more. Look for a newer Serene.")),
                _ => {
                    tries += 1;
                    if tries >= TRIES {
                        return Err(failed("The download site isn’t answering. Try again later."));
                    }
                    rest(tries, stop)?;
                    continue;
                }
            }
            let mut body = res.body_mut().as_reader();
            loop {
                if stopped() {
                    return Err(Trouble::Stopped);
                }
                let Ok(n) = body.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                if done + n as u64 > f.size {
                    let _ = fs::remove_file(&part);
                    return Err(failed("The download was the wrong size, so I threw it away. Try again."));
                }
                out.write_all(&buf[..n]).map_err(disk)?;
                hash.update(&buf[..n]);
                done += n as u64;
                tell(done);
            }
        }
        if done > from {
            tries = 0;
        } else {
            tries += 1;
            if tries >= TRIES {
                return Err(failed("The internet connection dropped. What you have is saved, so you can carry on later."));
            }
            rest(tries, stop)?;
        }
    }
    out.sync_all().map_err(disk)?;
    drop(out);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != f.sha256 {
        let _ = fs::remove_file(&part);
        return Err(failed("The download was damaged, so I threw it away. Try again."));
    }
    fs::rename(&part, folder.join(f.name)).map_err(disk)
}

/// A little longer after each miss. Stop still works.
fn rest(tries: u32, stop: &AtomicBool) -> Result<(), Trouble> {
    for _ in 0..tries * if cfg!(test) { 1 } else { 20 } {
        if stop.load(Ordering::Relaxed) {
            return Err(Trouble::Stopped);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Windows comes with a program that opens zip files.
fn unpack(folder: &Path, zip: &Path, z: &Zip) -> Result<(), Trouble> {
    use std::os::windows::process::CommandExt;
    let (new, engine) = (folder.join(format!("{}.new", z.folder)), folder.join(z.folder));
    let bad = |_| failed("I couldn’t unpack the AI engine.");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new).map_err(bad)?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join("tar.exe");
    let ok = std::process::Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(&new).args(z.how).creation_flags(0x0800_0000).status().is_ok_and(|s| s.success());
    if !ok || !new.join(z.program).is_file() {
        let _ = fs::remove_dir_all(&new);
        return Err(failed("I couldn’t unpack the AI engine."));
    }
    if engine.exists() {
        fs::remove_dir_all(&engine).map_err(bad)?;
    }
    fs::rename(&new, &engine).map_err(bad)?;
    let _ = fs::remove_file(zip);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// A tiny web server. `plan` says how it behaves on each request.
    fn serve(data: Vec<u8>, plan: &'static [&'static str]) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (n, s) in l.incoming().enumerate() {
                let mut s = s.unwrap();
                let mut head = vec![];
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
                    head.push(b[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let range = head.lines().find_map(|l| l.strip_prefix("range: bytes=")).unwrap_or("").to_string();
                log.lock().unwrap().push(range.clone());
                let from: usize = range.split('-').next().unwrap().parse().unwrap_or(0);
                let how = plan.get(n).or(plan.last()).unwrap();
                let piece = &data[from.min(data.len())..];
                let _ = match *how {
                    "busy" => s.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    "gone" => s.write_all(b"HTTP/1.1 404 Gone\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    "whole" => s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()).as_bytes()).and_then(|_| s.write_all(&data)),
                    how => {
                        let send = if how == "drop" { &piece[..piece.len() / 2] } else { piece };
                        let h = format!("HTTP/1.1 206 Part\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len() - 1, data.len(), piece.len());
                        s.write_all(h.as_bytes()).and_then(|_| s.write_all(send))
                    }
                };
            }
        });
        (url, seen)
    }

    fn setup(name: &str, plan: &'static [&'static str]) -> (Vec<Part>, PathBuf, Vec<u8>, Arc<Mutex<Vec<String>>>) {
        let data: Vec<u8> = (0..900_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (url, seen) = serve(data.clone(), plan);
        let folder = std::env::temp_dir().join(format!("serene-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let sha256 = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        (vec![Part { name: "file.bin", url, size: data.len() as u64, sha256, opens: None }], folder, data, seen)
    }

    #[test]
    fn survives_dropped_and_busy_connections() {
        let (files, folder, data, seen) = setup("drop", &["busy", "drop", "fine"]);
        let mut last = 0;
        assert_eq!(get(&files, &folder, &AtomicBool::new(false), &mut |n| last = n), Ok(()));
        assert!(fs::read(folder.join("file.bin")).unwrap() == data && last == data.len() as u64);
        assert!(!folder.join("file.bin.part").exists());
        assert!(seen.lock().unwrap()[2].starts_with("450000-"), "asks only for the rest: {seen:?}");
        // Nothing is downloaded twice.
        let n = seen.lock().unwrap().len();
        assert_eq!(get(&files, &folder, &AtomicBool::new(false), &mut |_| {}), Ok(()));
        assert_eq!(seen.lock().unwrap().len(), n);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn stops_and_carries_on_later() {
        let (files, folder, data, seen) = setup("stop", &["fine"]);
        let stop = AtomicBool::new(false);
        assert_eq!(get(&files, &folder, &stop, &mut |_| stop.store(true, Ordering::Relaxed)), Err(Trouble::Stopped));
        let kept = size_of(&folder.join("file.bin.part"));
        assert!(kept > 0 && kept < data.len() as u64);
        assert_eq!(get(&files, &folder, &AtomicBool::new(false), &mut |_| {}), Ok(()));
        assert!(fs::read(folder.join("file.bin")).unwrap() == data);
        assert!(seen.lock().unwrap()[1].starts_with(&format!("{kept}-")), "{seen:?}");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn never_keeps_a_damaged_file() {
        let (mut files, folder, data, _) = setup("bad", &["whole"]);
        fs::create_dir_all(&folder).unwrap();
        // Leftovers that don't fit, and a server that can't carry on from the middle.
        fs::write(folder.join("file.bin.part"), [9; 1000]).unwrap();
        assert_eq!(get(&files, &folder, &AtomicBool::new(false), &mut |_| {}), Ok(()));
        assert!(fs::read(folder.join("file.bin")).unwrap() == data);
        fs::remove_file(folder.join("file.bin")).unwrap();
        files[0].sha256 = "0".repeat(64);
        assert!(matches!(get(&files, &folder, &AtomicBool::new(false), &mut |_| {}), Err(Trouble::Failed(w)) if w.contains("damaged")));
        assert!(!folder.join("file.bin").exists() && !folder.join("file.bin.part").exists());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn gives_up_politely() {
        let (files, folder, ..) = setup("gone", &["gone"]);
        assert!(matches!(get(&files, &folder, &AtomicBool::new(false), &mut |_| {}), Err(Trouble::Failed(_))));
        let (files, folder2, ..) = setup("busy", &["busy"]);
        assert!(matches!(get(&files, &folder2, &AtomicBool::new(false), &mut |_| {}), Err(Trouble::Failed(_))));
        let _ = (fs::remove_dir_all(&folder), fs::remove_dir_all(&folder2));
    }

    #[test]
    fn the_real_files_are_pinned() {
        for f in files() {
            assert!(f.url.starts_with("https://") && f.sha256.len() == 64 && f.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "{}", f.name);
        }
        assert_eq!(total(&files()), 2_216_696_146);
    }

    /// Uses the internet, so only on request: cargo test -p serene-ai -- --ignored
    #[test]
    #[ignore]
    fn the_real_links_work() {
        let folder = std::env::temp_dir().join(format!("serene-test-{}-real", std::process::id()));
        let all = files();
        assert_eq!(get(&all[..3], &folder, &AtomicBool::new(false), &mut |_| {}), Ok(()));
        assert!(folder.join("engine/llama-server.exe").is_file() && folder.join(crate::whisper::ENGINE).is_file());
        // The big ones only need to start.
        for f in &all[3..] {
            let stop = AtomicBool::new(false);
            let r = get(std::slice::from_ref(f), &folder, &stop, &mut |n| stop.store(n > 1 << 20, Ordering::Relaxed));
            assert_eq!(r, Err(Trouble::Stopped), "{}", f.name);
        }
        let _ = fs::remove_dir_all(&folder);
    }

    /// Unpacks the real engines, if this PC has the zips.
    #[test]
    fn unpacks_the_engines() {
        let folder = std::env::temp_dir().join(format!("serene-test-{}-engine", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for f in files() {
            let zip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local-ai").join(f.name);
            let Some(z) = f.opens.as_ref().filter(|_| zip.is_file()) else { continue };
            let copy = folder.join(f.name);
            fs::copy(&zip, &copy).unwrap();
            let got: String = Sha256::digest(fs::read(&copy).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(got, f.sha256);
            assert_eq!(unpack(&folder, &copy, z), Ok(()));
            assert!(folder.join(z.folder).join(z.program).is_file() && !copy.exists());
        }
        // Only what speech needs, not the games and test programs beside it.
        assert!(!folder.join("speech/SDL2.dll").exists());
        let _ = fs::remove_dir_all(&folder);
    }
}
