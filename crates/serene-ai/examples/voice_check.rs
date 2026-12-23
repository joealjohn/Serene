//! Records you reading a few searches, then shows what each speech model hears.
//! Everything stays on this PC, in local-ai/voice-test/filters. The same words are
//! recorded three ways: as the PC filters them, in Windows' speech mode and raw.
//! voice_check --again <folder> scores saved recordings and uses no microphone.
use serene_ai::whisper::{folder, Whisper};
use serene_core::{listen, Control};
use serene_windows::mic::{all_of_it, record, Ask, Mode};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

const LINES: [&str; 12] = [
    "Search for hotels near the beach",
    "Search for the weather in Mumbai tomorrow",
    "Search best phones under twenty thousand rupees",
    "Google how to fix a leaking tap",
    "Search for chicken biryani recipe",
    "Search YouTube for guitar lessons",
    "Look up the train times to Chennai",
    "Search for used cars in Kerala",
    "Search for Virat Kohli",
    "Search cheap running shoes on Amazon",
    "Find me a good dentist nearby",
    "Search for jobs in Dubai",
];
const WAYS: [(&str, &str); 3] = [("as now", ""), ("speech mode", "-speech"), ("raw", "-raw")];
const PARAKEET: &str = "ggml-parakeet-tdt-0.6b-v3-q8_0.bin";

/// Case and punctuation don't matter, and neither does “20,000”.
fn words(t: &str) -> Vec<String> {
    let t = t.to_lowercase().replace("20,000", "twenty thousand");
    t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// How many words are wrong, missing or extra.
fn wrong(want: &[String], got: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=got.len()).collect();
    for (i, w) in want.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, g) in got.iter().enumerate() {
            let best = (corner + (w != g) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], best);
        }
    }
    row[got.len()]
}

fn samples(path: &Path) -> Option<Vec<i16>> {
    let b = std::fs::read(path).ok()?;
    let at = b.windows(4).position(|w| w == b"data")? + 8;
    Some(b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

/// What Serene would have kept of it.
fn heard(all: &[i16]) -> Vec<i16> {
    let mut ear = listen::Listener::default();
    for b in all.chunks_exact(listen::BLOCK) {
        if matches!(ear.push(b), listen::Ear::Finished) {
            break;
        }
    }
    if ear.spoke() { ear.sound } else { all.to_vec() }
}

fn parakeet(dir: &Path, sound: &[i16], temp: &Path) -> String {
    std::fs::write(temp, listen::wav(&listen::louder(sound))).unwrap();
    let out = std::process::Command::new(dir.join("speech/parakeet-cli.exe")).args(["-t", "6", "-np", "-m"]).arg(dir.join(PARAKEET)).arg(temp).output();
    let _ = std::fs::remove_file(temp);
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn main() {
    let dir = folder().expect("The speech files are missing.");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let again = args.first().is_some_and(|a| a == "--again");
    let out = if again { args[1].clone().into() } else { dir.join("voice-test").join("filters") };
    std::fs::create_dir_all(&out).unwrap();
    if !again {
        println!("\nRead each line out loud after it says NOW, in your normal voice.\nIt goes on by itself when you stop talking.\n");
        for (i, line) in LINES.iter().enumerate() {
            println!("  {} of {}. \"{line}\"", i + 1, LINES.len());
            for attempt in 0..2 {
                let (mut told, up, stop) = (false, AtomicUsize::new(0), AtomicBool::new(false));
                let (up, stop) = (&up, &stop);
                let got = std::thread::scope(|s| {
                    let side = [(Mode::Speech, "-speech"), (Mode::Raw, "-raw")].map(|(mode, name)| {
                        (name, s.spawn(move || {
                            let first = AtomicBool::new(true);
                            let r = all_of_it(mode, &|| {
                                if first.swap(false, SeqCst) {
                                    up.fetch_add(1, SeqCst);
                                }
                                stop.load(SeqCst)
                            });
                            if first.load(SeqCst) {
                                up.fetch_add(1, SeqCst);
                            }
                            r
                        }))
                    });
                    let got = record(&|| Ask::GoOn, &mut |_, _| {
                        if !told && up.load(SeqCst) == 2 {
                            told = true;
                            println!("     NOW");
                            let _ = std::io::stdout().flush();
                        }
                    });
                    stop.store(true, SeqCst);
                    for (name, t) in side {
                        match t.join().unwrap() {
                            Ok(all) if got.is_ok() => std::fs::write(out.join(format!("{i}{name}.wav")), listen::wav(&heard(&all))).unwrap(),
                            Ok(_) => {}
                            Err(e) => println!("     {name}: {e}"),
                        }
                    }
                    got
                });
                match got {
                    Ok(Some(s)) => {
                        std::fs::write(out.join(format!("{i}.wav")), listen::wav(&s)).unwrap();
                        break;
                    }
                    Ok(None) => break,
                    Err(e) => println!("     {e}{}", if attempt == 0 { " Once more:" } else { " Skipping it." }),
                }
            }
        }
    }
    println!("\nWorking it out. This takes about two minutes.\n");
    let ctl = Control::default();
    let mut small = Whisper::with(dir.clone(), "ggml-base-q5_1.bin");
    let mut big = Whisper::with(dir.clone(), "ggml-small-q5_1.bin");
    small.ready(&ctl).unwrap();
    big.ready(&ctl).unwrap();
    let temp = out.join("trying.wav");
    let mut report = String::new();
    let mut totals = String::new();
    for (way, tail) in WAYS {
    report += &format!("=== {way}\n");
    // Name, exact lines, wrong words, time.
    let mut score = [("small Whisper", 0, 0, 0), ("bigger Whisper", 0, 0, 0), ("Parakeet", 0, 0, 0)];
    let (mut clips, mut all) = (0, 0);
    for (i, line) in LINES.iter().enumerate() {
        let Some(sound) = samples(&out.join(format!("{i}{tail}.wav"))) else { continue };
        let want = words(line);
        clips += 1;
        all += want.len();
        let peak = sound.iter().map(|x| (*x as i32).abs()).max().unwrap_or(0);
        report += &format!("{line}   ({:.1} s, peak {peak})\n", sound.len() as f32 / listen::RATE as f32);
        for (n, s) in score.iter_mut().enumerate() {
            let t = Instant::now();
            let got = match n {
                0 => small.hear(&sound, &ctl).ok().flatten().unwrap_or_default(),
                1 => big.plain(&sound, &[], &ctl).ok().flatten().unwrap_or_default(),
                _ => parakeet(&dir, &sound, &temp),
            };
            let ms = t.elapsed().as_millis() as usize;
            let bad = wrong(&want, &words(&got));
            s.1 += (bad == 0) as usize;
            s.2 += bad;
            s.3 += ms;
            report += &format!("  {} {:<15} {got}  ({ms} ms)\n", if bad == 0 { "ok  " } else { "MISS" }, s.0);
        }
    }
    for (name, good, bad, ms) in score {
        totals += &format!("{way}, {name}: {good} of {clips} exact, {bad} of {all} words wrong, {} ms each\n", ms / clips.max(1));
    }
    }
    report += &format!("\n{totals}");
    std::fs::write(out.join("report.txt"), &report).unwrap();
    println!("{report}\nDone. Tell Claude it's finished.");
}
