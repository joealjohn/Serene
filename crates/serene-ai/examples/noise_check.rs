//! Does removing noise help Serene hear? Plays recordings with made-up noise
//! through the same steps as the app. It never uses the microphone.
//! noise_check <folder>[:end of the file names] [more folders]
//! Each folder has 0.wav, 1.wav… and the words in list.txt.
//! ONLY=fan,typing tries only those noises, and WAYS=0,2 only those ways.
use serene_ai::whisper::{folder, Whisper, CAREFUL};
use serene_core::listen::{Ear, Listener, BLOCK, PAUSE};
use serene_core::{names_an_app, whole_command, Control};
use nnnoiseless::DenoiseState;
use std::time::Instant;

fn words(t: &str) -> Vec<String> {
    let t = t.to_lowercase().replace("20,000", "twenty thousand").replace("20000", "twenty thousand");
    t.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// How many words are wrong, missing or extra.
fn wrong(want: &[String], got: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=got.len()).collect();
    for (i, w) in want.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, g) in got.iter().enumerate() {
            let best = (diagonal + (w != g) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = best;
        }
    }
    row[got.len()]
}

fn samples(path: &str) -> Vec<f32> {
    let b = std::fs::read(path).unwrap_or_else(|_| panic!("{path} is missing"));
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32).collect()
}

fn power(s: &[f32]) -> f32 {
    (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

/// As loud as the talking itself, without the pauses around it.
fn talking(s: &[f32]) -> f32 {
    let mut all: Vec<f32> = s.chunks(BLOCK).map(power).collect();
    all.sort_by(f32::total_cmp);
    power(&all[all.len() * 6 / 10..])
}

/// RNNoise works at 48,000 samples a second, and Serene at 16,000.
fn filter() -> Vec<f32> {
    (-36..=36)
        .map(|i| {
            let x = i as f32 / 3.0 * std::f32::consts::PI;
            let sinc = if i == 0 { 1.0 } else { x.sin() / x };
            sinc * (0.5 + 0.5 * (i as f32 / 37.0 * std::f32::consts::PI).cos())
        })
        .collect()
}

fn denoise(s: &[f32]) -> Vec<f32> {
    let f = filter();
    let mut up = vec![0.0; s.len() * 3 + 2 * 480];
    for (i, x) in s.iter().enumerate() {
        for (k, w) in f.iter().enumerate() {
            if let Some(u) = (i * 3 + k).checked_sub(36).and_then(|at| up.get_mut(at)) {
                *u += x * w;
            }
        }
    }
    let mut state = DenoiseState::new();
    let mut out = vec![0.0; up.len() / 480 * 480];
    for (from, to) in up.chunks_exact(480).zip(out.chunks_exact_mut(480)) {
        state.process_frame(to, from);
    }
    // Its answer is one frame late.
    let out = &out[480..];
    (0..s.len()).map(|i| f.iter().enumerate().filter_map(|(k, w)| Some(out.get((i * 3 + k).checked_sub(36)?)? * w)).sum::<f32>() / 3.0).collect()
}

fn whole(s: &[f32]) -> Vec<i16> {
    s.iter().map(|x| x.clamp(-32_000.0, 32_000.0) as i16).collect()
}

/// Where the app would find a request when it listens to this: from, to, and
/// whether it noticed the end.
fn requests(s: &[i16]) -> Vec<(usize, usize, bool)> {
    let (mut l, mut out) = (Listener::default(), vec![]);
    let mut at = 0;
    for b in s.chunks_exact(BLOCK) {
        let now = l.push(b);
        at += BLOCK;
        if l.spoke() && (now == Ear::Finished || l.pause() >= PAUSE) {
            out.push((at - l.sound.len(), at, true));
            l.next();
        }
    }
    if l.spoke() {
        out.push((at - l.sound.len(), at, false));
    }
    out
}

struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) as f32 / 32768.0 - 1.0
    }
}

fn main() {
    let mut clips: Vec<(Vec<f32>, String)> = vec![];
    for arg in std::env::args().skip(1) {
        // “C:/…” has a colon of its own.
        let (dir, end) = arg.rsplit_once(':').filter(|(d, _)| d.len() > 1).unwrap_or((&arg, ""));
        let list = std::fs::read_to_string(format!("{dir}/list.txt")).expect("list.txt");
        for (i, want) in list.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty()).enumerate() {
            clips.push((samples(&format!("{dir}/{i}{end}.wav")), want.trim().into()));
        }
    }
    let ctl = Control::default();
    ctl.begin();
    let mut w = Whisper::with(folder().expect("speech files"), CAREFUL);
    println!("{} recordings, on the graphics card: {}", clips.len(), w.settle(&ctl).unwrap());

    let since = Instant::now();
    let secs: f32 = clips.iter().map(|c| c.0.len() as f32 / 16_000.0).sum();
    clips.iter().for_each(|c| drop(denoise(&c.0)));
    println!("removing noise takes {:.1} ms for each second of sound", since.elapsed().as_secs_f32() * 1000.0 / secs);

    const WAYS: [&str; 4] = ["as now", "finds speech without noise, hears it as it is", "half the noise removed", "all noise removed"];
    let mut total = [(0, 0, 0, 0); 4];
    let only = std::env::var("ONLY").unwrap_or_default();
    let ways = std::env::var("WAYS").unwrap_or("0,1,2,3".into());
    let tried = |w: usize| ways.split(',').any(|t| t == w.to_string());
    for (noise, louder) in [("as recorded", 0.0), ("fan", 10.0), ("loud fan", 3.0), ("others talking", 10.0), ("typing", 5.0)] {
        if !only.is_empty() && !only.split(',').any(|o| o == noise) {
            continue;
        }
        let mut score = [(0, 0, 0, 0); 4];
        for (i, (clip, want)) in clips.iter().enumerate() {
            let mut dice = Dice(i as u32 + 1);
            let n = clip.len() + 40_000;
            let mut low = 0.0;
            let mut add: Vec<f32> = (0..n)
                .map(|k| {
                    let t = k as f32 / 16_000.0;
                    match noise {
                        "fan" | "loud fan" => {
                            low += (dice.roll() - low) * 0.12;
                            low + 0.08 * (t * 120.0 * std::f32::consts::TAU).sin()
                        }
                        "typing" => dice.roll() * (-(t % 0.17) * 120.0).exp(),
                        "others talking" => [3, 7, 11].iter().map(|o| clips[(i + o) % clips.len()].0.iter().cycle().nth(k + o * 2000).unwrap() / 8000.0).sum(),
                        _ => 0.0,
                    }
                })
                .collect();
            let size = power(&add);
            if size > 0.0 {
                let want = talking(clip) / 10f32.powf(louder / 20.0);
                add.iter_mut().for_each(|x| *x *= want / size);
            }
            // A second of the room first, and one and a half after.
            let mut all = add;
            for (a, c) in all[16_000..].iter_mut().zip(clip) {
                *a += c;
            }
            let clean = denoise(&all);
            let half: Vec<f32> = all.iter().zip(&clean).map(|(a, c)| (a + c) / 2.0).collect();
            let (all, clean, half) = (whole(&all), whole(&clean), whole(&half));
            let want = words(want);
            for (way, (find, hear)) in [(&all, &all), (&clean, &all), (&clean, &half), (&clean, &clean)].into_iter().enumerate().filter(|(w, _)| tried(*w)) {
                let found = requests(find);
                let mut got = String::new();
                for (from, to, _) in &found {
                    let sound = &hear[*from..*to];
                    let mut text = w.quick(sound, &[], &ctl).unwrap();
                    if !text.as_deref().is_some_and(|t| whole_command(t) || names_an_app(t)) {
                        text = w.plain(sound, &[], &ctl).unwrap().or(text);
                    }
                    got = format!("{got} {}", text.unwrap_or_default());
                }
                let bad = wrong(&want, &words(&got));
                let s = &mut score[way];
                s.0 += (bad == 0) as usize;
                s.1 += bad;
                s.2 += found.iter().any(|f| !f.2) as usize;
                s.3 += (found.len() != 1) as usize;
            }
        }
        println!("\n{noise}");
        for (way, s) in score.iter().enumerate().filter(|(w, _)| tried(*w)) {
            println!("  {:<46} {:>2} of {} exact, {:>3} words wrong, {:>2} never ended, {:>2} not one piece", WAYS[way], s.0, clips.len(), s.1, s.2, s.3);
            let t = &mut total[way];
            *t = (t.0 + s.0, t.1 + s.1, t.2 + s.2, t.3 + s.3);
        }
    }
    println!("\nall together");
    for (way, s) in total.iter().enumerate() {
        println!("  {:<46} {:>3} of {} exact, {:>3} words wrong, {:>2} never ended, {:>2} not one piece", WAYS[way], s.0, clips.len() * 5, s.1, s.2, s.3);
    }
}
