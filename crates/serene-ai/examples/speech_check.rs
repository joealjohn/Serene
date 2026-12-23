//! Measures speech recognition on sound files. It never uses the microphone.
//! speech_check <folder with list.txt and 16 kHz mono wavs> <model> [more models]
use serene_ai::whisper::{folder, Whisper, CAREFUL, MODEL};
use serene_core::listen::{self, Ear, Listener, BLOCK};
use serene_core::{names_an_app, whole_command, Control};
use std::time::Instant;

fn words(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(String::from).collect()
}

fn samples(path: &str) -> Vec<i16> {
    let b = std::fs::read(path).unwrap();
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}

/// What the microphone code would hand over, with room hiss added: the sound
/// 120 and 500 ms into the last pause, and whether the end was noticed.
fn through_the_ear(clean: &[i16], hiss: f32) -> (Vec<i16>, Vec<i16>, bool) {
    let mut seed = 7u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as f32 / 32768.0 - 1.0
    };
    let pad = vec![0i16; 16_000];
    let all: Vec<i16> = pad.iter().chain(clean).chain(&pad).chain(&pad).map(|s| (*s as f32 * 0.5 + noise() * hiss) as i16).collect();
    let (mut l, mut early, mut later) = (Listener::default(), vec![], vec![]);
    for b in all.chunks_exact(BLOCK) {
        let now = l.push(b);
        if l.pause() == 6 {
            early = l.sound.clone();
        }
        if l.pause() == 25 {
            later = l.sound.clone();
        }
        if now == Ear::Finished {
            return (early, later, true);
        }
    }
    (early, l.sound, false)
}

/// Sounds with no words in them. None of these may turn into a request.
fn noises() -> Vec<(&'static str, Vec<i16>)> {
    let mut n = 1u32;
    let mut hiss = |loud: f32| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((n >> 16) as f32 / 32768.0 - 1.0) * loud
    };
    let mut make = |f: &mut dyn FnMut(f32, f32) -> f32| (0..32_000).map(|i| f(i as f32 / 16_000.0, hiss(1.0)) as i16).collect::<Vec<i16>>();
    let hum = |t: f32, f: f32| (t * f * std::f32::consts::TAU).sin();
    vec![
        ("silence", make(&mut |_, _| 0.0)),
        ("quiet hiss", make(&mut |_, h| h * 450.0)),
        ("loud hiss", make(&mut |_, h| h * 6000.0)),
        ("hum", make(&mut |t, _| hum(t, 120.0) * 5000.0)),
        ("claps", make(&mut |t, h| h * 20000.0 * (-(t % 0.5) * 40.0).exp())),
        ("typing", make(&mut |t, h| h * 8000.0 * (-(t % 0.14) * 150.0).exp())),
        ("beeps", make(&mut |t, _| if t % 0.6 < 0.2 { hum(t, 880.0) * 9000.0 } else { 0.0 })),
        ("tune", make(&mut |t, _| hum(t, [262.0, 330.0, 392.0, 523.0][(t * 4.0) as usize % 4]) * 8000.0)),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(format!("{}/list.txt", args[0])).unwrap();
    let ctl = Control::default();
    // “save:folder” only writes the clips, so another program can try them.
    if let Some(out) = args[1].strip_prefix("save:") {
        std::fs::create_dir_all(out).unwrap();
        let save = |name: String, s: &[i16]| std::fs::write(format!("{out}/{name}.wav"), listen::wav(&listen::louder(s))).unwrap();
        for (name, sound) in noises() {
            save(format!("noise-{}", name.replace(' ', "-")), &sound);
        }
        for hiss in [60.0, 900.0] {
            for i in 0..list.trim_start_matches('\u{feff}').lines().filter(|l| !l.is_empty()).count() {
                let (_, later, _) = through_the_ear(&samples(&format!("{}/{i}.wav", args[0])), hiss);
                save(format!("{hiss}-{i}"), &later);
            }
        }
        return;
    }
    for model in &args[1..] {
        // “both” is what the app does: commands from the quick one, the rest from the careful one.
        // “both:file” tries another careful one.
        let mut careful = model.strip_prefix("both").map(|m| Whisper::with(folder().expect("speech files"), if m.is_empty() { CAREFUL } else { &m[1..] }));
        if let Some(c) = &mut careful {
            c.ready(&ctl).unwrap();
        }
        let mut w = Whisper::with(folder().expect("speech files"), if careful.is_some() { MODEL } else { model });
        let t = Instant::now();
        w.ready(&ctl).unwrap();
        println!("\n{model}: loads in {} ms", t.elapsed().as_millis());
        for (name, sound) in noises() {
            let t = Instant::now();
            println!("  {name} alone -> {:?}, {} ms", w.hear(&sound, &ctl).unwrap(), t.elapsed().as_millis());
        }
        for hiss in [60.0, 900.0] {
            let (mut good, mut all, mut took) = (0, 0, vec![]);
            // From the last word until it runs, for whole commands and for the rest.
            let (mut whole, mut rest) = (vec![], vec![]);
            for (i, want) in list.trim_start_matches('\u{feff}').lines().filter(|l| !l.is_empty()).enumerate() {
                let (early, sound, ended) = through_the_ear(&samples(&format!("{}/{i}.wav", args[0])), hiss);
                let early = if early.is_empty() { sound.clone() } else { early };
                let t = Instant::now();
                let mut got = if careful.is_some() { w.quick(&early, &[], &ctl) } else { w.hear(&early, &ctl) }.unwrap();
                let mut ms = t.elapsed().as_millis();
                if let (Some(c), false) = (&mut careful, got.as_deref().is_some_and(|g| whole_command(g) || names_an_app(g))) {
                    let t = Instant::now();
                    got = c.plain(&sound, &[], &ctl).unwrap().or(got);
                    // It can't start before its piece of sound is there.
                    ms = ms.max(380) + t.elapsed().as_millis();
                }
                let got = got.unwrap_or_default();
                took.push(ms);
                if whole_command(&got) && careful.is_none() || ms < 1000 && whole_command(&got) {
                    whole.push((120 + ms).max(260));
                } else {
                    rest.push((120 + ms).max(900) + 600);
                }
                let same = words(&got) == words(want);
                good += same as usize;
                all += 1;
                if !same || !ended {
                    println!("  {want:?} -> {got:?}{}", if ended { "" } else { " (didn't notice the end)" });
                }
            }
            for (name, v) in [("whole commands", &mut whole), ("other requests", &mut rest)] {
                v.sort();
                if !v.is_empty() {
                    println!("  {name}: start {} ms after the last word, slowest {} ms ({})", v[v.len() / 2], v[v.len() - 1], v.len());
                }
            }
            took.sort();
            println!("  hiss {hiss}: {good} of {all} exact, middle {} ms, slowest {} ms", took[took.len() / 2], took[took.len() - 1]);
        }
    }
}
