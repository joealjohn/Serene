//! Knows the voice of the person who owns this PC, so Serene can leave out others:
//! a TV, a video, people in the room. WeSpeaker's ResNet34 model, trained on VoxCeleb,
//! turns a sentence into 256 numbers, and the same person always gets similar ones.
//! The voiceprint stays on this PC.
use crate::malayalam::{engine, Any, ENGINE};
use ort::{session::Session, value::Tensor};
use rustfft::{num_complex::Complex, FftPlanner};
use std::path::PathBuf;

pub const MODEL: &str = "voiceid.onnx";
/// How alike the closest of the owner's samples has to be. Somebody else is near 0.1 to
/// 0.35. The owner, through a laptop's microphone at different distances, comes to 0.3
/// to 0.9 against one average, so several samples are kept, and the closest one counts.
pub const SAME: f32 = 0.4;
/// Surely the owner: such a request becomes one more sample, so it learns their voice in
/// other rooms and at other distances.
pub const SURE: f32 = 0.55;
/// The most samples kept. The first ones, from learning the voice, always stay.
pub const MOST: usize = 24;
/// How many come from learning the voice: its three sentences and their average.
pub const LEARNED: usize = 4;
/// Shorter than this, such as “yes”, there's too little to tell.
const LEAST: f32 = 0.8;
/// Sentences to say while it learns the voice. Any words would do.
pub const LINES: [&str; 3] = [
    "Open my email and read the newest message.",
    "What will the weather be like tomorrow morning?",
    "Search YouTube for some quiet music to work to.",
];

/// Whether something as short as “open Chrome” is surely not the owner. Half a second tells
/// little: of the owner's, one in twenty is under 0.12, and most of other people's are
/// under 0.2. So it takes less when somebody else was just talking, such as a TV.
pub fn short_stranger(like: f32, voice: f32, others_talk: bool) -> bool {
    voice >= 0.45 && like < if others_talk { 0.22 } else { 0.13 }
}

pub fn folder() -> Option<PathBuf> {
    crate::server::find(&[MODEL, ENGINE])
}

fn print_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Serene").join("voiceprint.bin"))
}

/// The samples of the owner's voice, if it was learned. An older file has one.
pub fn prints() -> Option<Vec<Vec<f32>>> {
    let bytes = std::fs::read(print_file()?).ok()?;
    let all: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let bank: Vec<Vec<f32>> = all.chunks_exact(256).map(<[f32]>::to_vec).collect();
    (!bank.is_empty() && all.len() % 256 == 0).then_some(bank)
}

pub fn keep(bank: &[Vec<f32>]) -> std::io::Result<()> {
    let path = print_file().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let new = path.with_extension("new");
    std::fs::write(&new, bank.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
    std::fs::rename(new, path)
}

/// How alike this is to the closest of the owner's samples.
pub fn closest(bank: &[Vec<f32>], print: &[f32]) -> f32 {
    bank.iter().map(|b| alike(b, print)).fold(-1.0, f32::max)
}

/// One more sample of the owner's voice. When there are too many, the oldest learned in
/// use goes, never the ones from learning it.
pub fn add(bank: &mut Vec<Vec<f32>>, print: Vec<f32>) {
    if bank.len() >= MOST {
        bank.remove(LEARNED.min(bank.len() - 1));
    }
    bank.push(print);
}

pub fn forget() {
    if let Some(p) = print_file() {
        let _ = std::fs::remove_file(p);
    }
}

/// 80 bands for every hundredth of a second, the way Kaldi makes them.
#[allow(non_snake_case)]
fn bands(sound: &[i16]) -> (Vec<f32>, usize) {
    let (WIN, HOP, FFT, N) = (400usize, 160usize, 512usize, 80usize);
    if sound.len() < WIN {
        return (vec![], 0);
    }
    let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
    let (lo, hi) = (mel(20.0), mel(8000.0));
    let edge = |i: usize| lo + (hi - lo) * i as f32 / (N + 1) as f32;
    let bank: Vec<Vec<f32>> = (0..N)
        .map(|b| {
            let (a, m, z) = (edge(b), edge(b + 1), edge(b + 2));
            (0..FFT / 2).map(|i| { let f = mel(i as f32 * 16_000.0 / FFT as f32); ((f - a) / (m - a)).min((z - f) / (z - m)).max(0.0) }).collect()
        })
        .collect();
    let window: Vec<f32> = (0..WIN).map(|i| (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (WIN - 1) as f32).cos()).powf(0.85)).collect();
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT);
    let frames = 1 + (sound.len() - WIN) / HOP;
    let mut out = vec![0f32; frames * N];
    let mut buf = vec![Complex::new(0.0, 0.0); FFT];
    for t in 0..frames {
        let mut x: Vec<f32> = sound[t * HOP..t * HOP + WIN].iter().map(|s| *s as f32).collect();
        let mean = x.iter().sum::<f32>() / WIN as f32;
        x.iter_mut().for_each(|v| *v -= mean);
        for i in (1..WIN).rev() {
            x[i] -= 0.97 * x[i - 1];
        }
        x[0] *= 0.03;
        buf.fill(Complex::new(0.0, 0.0));
        for i in 0..WIN {
            buf[i].re = x[i] * window[i];
        }
        fft.process(&mut buf);
        for (b, w) in bank.iter().enumerate() {
            let e: f32 = w.iter().zip(&buf).map(|(w, c)| w * c.norm_sqr()).sum();
            out[t * N + b] = e.max(1.19e-7).ln();
        }
    }
    // Each band minus its mean, so the room and the microphone count less.
    for b in 0..N {
        let mean = (0..frames).map(|t| out[t * N + b]).sum::<f32>() / frames as f32;
        (0..frames).for_each(|t| out[t * N + b] -= mean);
    }
    (out, frames)
}

/// Seconds of real voice: the parts at least a sixth as loud as the loudest.
pub fn voiced(sound: &[i16]) -> f32 {
    let loud: Vec<f32> = sound.chunks(320).map(|c| (c.iter().map(|s| (*s as f32).powi(2)).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let most = loud.iter().copied().fold(0.0, f32::max);
    if most <= 0.0 { 0.0 } else { loud.iter().filter(|l| **l > 0.15 * most).count() as f32 * 0.02 }
}

pub struct Ears {
    model: Session,
}

impl Ears {
    pub fn load() -> Result<Self, String> {
        let f = folder().ok_or("The voice model is missing.")?;
        let open = || -> Any<Session> {
            let b = Session::builder(engine(&f)?)?.with_intra_threads(2).map_err(|e| e.to_string())?;
            let mut b = b.with_intra_op_spinning(false).map_err(|e| e.to_string())?;
            Ok(b.commit_from_file(f.join(MODEL))?)
        };
        open().map(|model| Ears { model }).map_err(|_| "I couldn’t start the voice model.".into())
    }

    /// 256 numbers for this voice, of length one. `None` if it's too short to tell.
    pub fn print_of(&mut self, sound: &[i16]) -> Option<Vec<f32>> {
        if voiced(sound) < LEAST { None } else { self.print_of_part(sound) }
    }

    /// The same for a piece of a sentence, which is less sure.
    pub fn print_of_part(&mut self, sound: &[i16]) -> Option<Vec<f32>> {
        let (b, frames) = bands(sound);
        if frames == 0 {
            return None;
        }
        let out = self.model.run(ort::inputs!["feats" => Tensor::from_array(([1, frames, 80], b)).ok()?]).ok()?;
        let v = out[0].try_extract_tensor::<f32>().ok()?.1.to_vec();
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
        Some(v.iter().map(|x| x / n).collect())
    }
}

/// How alike two voices are, from -1 to 1.
pub fn alike(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The voice of several sentences together.
pub fn average(all: &[Vec<f32>]) -> Vec<f32> {
    let mut sum = vec![0f32; 256];
    all.iter().for_each(|p| p.iter().enumerate().for_each(|(i, v)| sum[i] += v));
    let n = sum.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    sum.iter().map(|x| x / n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_word_needs_less_proof_in_a_quiet_room() {
        assert!(!short_stranger(0.18, 0.6, false) && short_stranger(0.18, 0.6, true));
        assert!(short_stranger(0.08, 0.6, false) && !short_stranger(0.3, 0.6, true));
        // “Yes” is too short to say anything about.
        assert!(!short_stranger(0.05, 0.3, true));
    }

    #[test]
    fn makes_bands_and_finds_the_voice() {
        let tone: Vec<i16> = (0..16_000).map(|i| ((i as f32 * 0.3).sin() * 8000.0) as i16).collect();
        let (b, frames) = bands(&tone);
        assert_eq!((frames, b.len()), (98, 98 * 80));
        assert!(b.iter().all(|v| v.is_finite()));
        let mut half = vec![0i16; 16_000];
        half[..8_000].copy_from_slice(&tone[..8_000]);
        assert!((voiced(&half) - 0.5).abs() < 0.05 && voiced(&[0; 3200]) == 0.0);
        let a = average(&[vec![1.0; 256], vec![1.0; 256]]);
        assert!((alike(&a, &a) - 1.0).abs() < 1e-4);
    }

    /// `SERENE_CLIPS=a.wav;b.wav cargo test -p serene-ai --release tells_voices_apart -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the voice model and recordings"]
    fn tells_voices_apart() {
        let mut e = Ears::load().unwrap();
        let all: Vec<(String, Vec<f32>)> = std::env::var("SERENE_CLIPS").unwrap().split(';').filter_map(|f| {
            let sound: Vec<i16> = std::fs::read(f).ok()?[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            Some((f.rsplit(['/', '\\']).next()?.to_string(), e.print_of(&sound)?))
        }).collect();
        for (a, p) in &all {
            println!("{a:24} {}", all.iter().map(|(_, q)| format!("{:5.2}", alike(p, q))).collect::<Vec<_>>().join(" "));
        }
    }
}
