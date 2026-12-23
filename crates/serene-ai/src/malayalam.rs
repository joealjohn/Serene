//! Malayalam and Hindi speech to text on this PC, with Adalat AI's Koyal models. They
//! write English words in the letters of their language, and the AI knows that.
use ort::{environment::Environment, session::Session, value::Tensor};
use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const EARS: &str = "koyal-encoder.onnx";
pub const WORDS: &str = "koyal-decoder.onnx";
pub const VOCAB: &str = "koyal-vocab.txt";
pub const ENGINE: &str = "onnx/onnxruntime.dll";

const FFT: usize = 512;
const WINDOW: usize = 400;
const HOP: usize = 160;
const BANDS: usize = 80;
const BINS: usize = FFT / 2 + 1;
/// More than this in one moment is the model going round in circles.
const MOST_AT_ONCE: usize = 10;

pub const HINDI: [&str; 3] = ["koyal-hi-encoder.onnx", "koyal-hi-decoder.onnx", "koyal-hi-vocab.txt"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tongue {
    Malayalam,
    Hindi,
}

impl Tongue {
    fn files(self) -> [&'static str; 3] {
        if self == Tongue::Hindi { HINDI } else { [EARS, WORDS, VOCAB] }
    }
}

/// Everything for both languages is here.
pub fn both() -> Option<PathBuf> {
    crate::server::find(&[EARS, WORDS, VOCAB, HINDI[0], HINDI[1], HINDI[2], ENGINE])
}

pub fn folder() -> Option<PathBuf> {
    crate::server::find(&[EARS, WORDS, VOCAB, ENGINE])
}

pub(crate) type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The engine can only be loaded once in a program.
pub(crate) fn engine(folder: &Path) -> Any<&'static Environment> {
    static ENGINE_: OnceLock<Result<Environment, String>> = OnceLock::new();
    let load = || ort::init_from(folder.join(ENGINE)).map_err(|e| e.to_string())?.with_telemetry(false).build().map_err(|e| e.to_string());
    ENGINE_.get_or_init(load).as_ref().map_err(|e| e.clone().into())
}

/// Turns sound into the 80 bands the model was trained on.
struct Bands {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    bank: Vec<Vec<f32>>,
}

impl Bands {
    fn new() -> Self {
        let mel = |f: f32| if f < 1000.0 { f * 3.0 / 200.0 } else { 15.0 + (f / 1000.0).ln() * 27.0 / 6.4f32.ln() };
        let hz = |m: f32| if m < 15.0 { m * 200.0 / 3.0 } else { 1000.0 * ((m - 15.0) * 6.4f32.ln() / 27.0).exp() };
        let at: Vec<f32> = (0..BANDS + 2).map(|i| hz(mel(8000.0) * i as f32 / (BANDS + 1) as f32)).collect();
        let weight = |b: usize, f: f32| ((f - at[b]) / (at[b + 1] - at[b])).min((at[b + 2] - f) / (at[b + 2] - at[b + 1])).max(0.0) * 2.0 / (at[b + 2] - at[b]);
        Bands {
            fft: FftPlanner::new().plan_fft_forward(FFT),
            window: (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (WINDOW - 1) as f32).cos()).collect(),
            bank: (0..BANDS).map(|b| (0..BINS).map(|i| weight(b, i as f32 * 16_000.0 / FFT as f32)).collect()).collect(),
        }
    }

    /// One row for each band, and how long the rows are.
    fn of(&self, sound: &[i16]) -> (Vec<f32>, usize) {
        let raw = |i: usize| sound[i] as f32 / 32_768.0;
        // High sounds are softer, so they're lifted first.
        let x: Vec<f32> = (0..sound.len()).map(|i| if i == 0 { raw(0) } else { raw(i) - 0.97 * raw(i - 1) }).collect();
        let long = sound.len() / HOP;
        let mut out = vec![0.0; BANDS * long];
        let mut buf = vec![Complex::new(0.0, 0.0); FFT];
        for t in 0..long {
            buf.fill(Complex::new(0.0, 0.0));
            for (i, w) in self.window.iter().enumerate() {
                let from = (t * HOP + i).checked_sub(WINDOW / 2);
                buf[(FFT - WINDOW) / 2 + i].re = from.and_then(|f| x.get(f)).map_or(0.0, |v| v * w);
            }
            self.fft.process(&mut buf);
            for (b, weights) in self.bank.iter().enumerate() {
                let sum: f32 = weights.iter().zip(&buf).map(|(w, v)| w * v.norm_sqr()).sum();
                out[b * long + t] = (sum + 2f32.powi(-24)).ln();
            }
        }
        for row in out.chunks_mut(long.max(1)) {
            let mean = row.iter().sum::<f32>() / long as f32;
            let spread = (row.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / (long as f32 - 1.0).max(1.0)).sqrt() + 1e-5;
            row.iter_mut().for_each(|v| *v = (*v - mean) / spread);
        }
        (out, long)
    }
}

pub struct Malayalam {
    ears: Session,
    words: Session,
    vocab: Vec<String>,
    bands: Bands,
    used: Instant,
}

impl Malayalam {
    /// About half a second.
    pub fn load() -> Result<Self, String> {
        let folder = folder().ok_or("The Malayalam speech files are missing. Pick Malayalam in the settings again.")?;
        Self::with(&folder, Tongue::Malayalam).map_err(|_| "I couldn’t start Malayalam speech.".to_string())
    }

    pub fn hindi() -> Result<Self, String> {
        let folder = both().ok_or("The Hindi speech files are missing. Pick All in the settings again.")?;
        Self::with(&folder, Tongue::Hindi).map_err(|_| "I couldn’t start Hindi speech.".to_string())
    }

    fn with(folder: &Path, tongue: Tongue) -> Any<Self> {
        let engine = engine(folder)?;
        let [ears, words, vocab] = tongue.files();
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 6));
        let open = |file: &str, threads: usize| -> Any<Session> {
            let b = Session::builder(engine)?.with_intra_threads(threads).map_err(|e| e.to_string())?;
            // Without this its threads keep the processor busy while they wait.
            let mut b = b.with_intra_op_spinning(false).map_err(|e| e.to_string())?;
            Ok(b.commit_from_file(folder.join(file))?)
        };
        let vocab = std::fs::read_to_string(folder.join(vocab))?.lines().map(|l| l.rsplit_once(' ').map_or(l, |p| p.0).to_string()).collect();
        Ok(Malayalam { ears: open(ears, threads)?, words: open(words, 1)?, vocab, bands: Bands::new(), used: Instant::now() })
    }

    /// Not used for a while, so its memory can go back.
    pub fn idle(&self) -> bool {
        self.used.elapsed() > Duration::from_secs(600)
    }

    /// `None` if there were no words in it.
    pub fn hear(&mut self, sound: &[i16]) -> Result<Option<String>, String> {
        Ok(self.judge(sound)?.map(|j| j.0))
    }

    /// The words, and how sure it is of them, from 0 to 1. Speech in another language
    /// still becomes words, but unsure ones.
    pub fn judge(&mut self, sound: &[i16]) -> Result<Option<(String, f32)>, String> {
        self.used = Instant::now();
        if sound.len() < 3200 {
            return Ok(None);
        }
        let sound = serene_core::listen::louder(sound);
        let (said, sure) = self.work_out(&sound).map_err(|_| "I couldn’t turn that into words. Try again.".to_string())?;
        Ok(real(&said).map(|t| (t, sure)))
    }

    fn work_out(&mut self, sound: &[i16]) -> Any<(String, f32)> {
        let (bands, long) = self.bands.of(sound);
        let heard = self.ears.run(ort::inputs!["audio_signal" => Tensor::from_array(([1, BANDS, long], bands))?, "length" => Tensor::from_array(([1usize], vec![long as i64]))?])?;
        let (shape, heard) = heard["outputs"].try_extract_tensor::<f32>()?;
        let (wide, moments) = (shape[1] as usize, shape[2] as usize);
        let blank = self.vocab.len().checked_sub(1).ok_or("no words")?;
        let (mut a, mut b) = (vec![0f32; 640], vec![0f32; 640]);
        let (mut last, mut t, mut here, mut said) = (blank, 0, 0, String::new());
        let (mut sum, mut pieces) = (0f32, 0);
        while t < moments {
            let moment: Vec<f32> = (0..wide).map(|i| heard[i * moments + t]).collect();
            let next = self.words.run(ort::inputs![
                "encoder_outputs" => Tensor::from_array(([1, wide, 1], moment))?,
                "targets" => Tensor::from_array(([1usize, 1], vec![last as i32]))?,
                "target_length" => Tensor::from_array(([1usize], vec![1i32]))?,
                "input_states_1" => Tensor::from_array(([1usize, 1, 640], a.clone()))?,
                "input_states_2" => Tensor::from_array(([1usize, 1, 640], b.clone()))?,
            ])?;
            let (_, scores) = next["outputs"].try_extract_tensor::<f32>()?;
            let best = |v: &[f32]| v.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).map_or(0, |m| m.0);
            // First which piece of a word it is, and then how long it lasts.
            let (piece, mut skip) = (best(&scores[..=blank]), best(&scores[blank + 1..]));
            if piece == blank {
                skip = skip.max(1);
            } else {
                // How likely this piece was among all others.
                let top = scores[piece];
                sum -= scores[..=blank].iter().map(|s| (s - top).exp()).sum::<f32>().ln();
                pieces += 1;
                said += &self.vocab[piece];
                last = piece;
                a = next["output_states_1"].try_extract_tensor::<f32>()?.1.to_vec();
                b = next["output_states_2"].try_extract_tensor::<f32>()?.1.to_vec();
            }
            here = if skip == 0 { here + 1 } else { 0 };
            if here >= MOST_AT_ONCE {
                (skip, here) = (1, 0);
            }
            t += skip;
        }
        Ok((said, if pieces == 0 { 0.0 } else { (sum / pieces as f32).exp() }))
    }
}

/// From noise it sometimes writes a polite word or two.
fn real(said: &str) -> Option<String> {
    let said = said.replace('\u{2581}', " ").replace("<unk>", "");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = said.trim_end_matches(['.', ',']).trim();
    let plain: String = said.chars().filter(|c| c.is_alphabetic()).collect();
    let made_up = ["താങ്ക് യു", "താങ്ക്യൂ", "താങ്ക്യു", "തേക്യൂ", "തേങ്ക്യൂ", "ഓ", "ആ", "ഉം", "അ", "थैंक यू", "थैंक्यू", "धन्यवाद", "एक", "हाँ", "हां", "ओ", "आ", "हम्म"].map(|m| m.chars().filter(|c| c.is_alphabetic()).collect::<String>());
    (plain.chars().count() > 1 && !made_up.contains(&plain)).then(|| said.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_real_words() {
        assert_eq!(real("▁പാട്ട്▁നിർത്തും.").as_deref(), Some("പാട്ട് നിർത്തും"));
        assert_eq!(real("▁എങ്ങനെയാണ്?").as_deref(), Some("എങ്ങനെയാണ്?"));
        for t in ["", "▁", "▁താങ്ക്▁യു", "▁തേക്യൂ.", "▁ഓ"] {
            assert_eq!(real(t), None, "{t}");
        }
    }

    #[test]
    fn every_band_ends_up_level() {
        let tone: Vec<i16> = (0..16_000).map(|i| ((i as f32 * 0.2).sin() * (i % 4000) as f32) as i16).collect();
        let (b, long) = Bands::new().of(&tone);
        assert_eq!((long, b.len()), (100, 8000));
        for row in b.chunks(long) {
            let mean = row.iter().sum::<f32>() / 100.0;
            assert!(mean.abs() < 1e-3 && row.iter().all(|v| v.is_finite()), "{mean}");
        }
    }

    /// `SERENE_CLIPS=a.wav;b.wav cargo test -p serene-ai --release hears_recordings -- --ignored --nocapture`
    /// What each model hears in each recording, and how much it sounds like English.
    #[test]
    #[ignore = "needs all speech files and recordings"]
    fn tells_languages_apart() {
        let ctl = serene_core::Control::default();
        ctl.begin();
        let (mut m, mut h, mut e) = (Malayalam::load().unwrap(), Malayalam::hindi().unwrap(), crate::whisper::Whisper::find().unwrap());
        e.ready(&ctl).unwrap();
        for f in std::env::var("SERENE_CLIPS").expect("SERENE_CLIPS").split(';') {
            let sound: Vec<i16> = std::fs::read(f).expect(f)[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let (a, b, began) = (m.judge(&sound).unwrap(), h.judge(&sound).unwrap(), Instant::now());
            let c = e.quick(&sound, &[], &ctl).unwrap().unwrap_or_default();
            let took = began.elapsed().as_millis();
            let part = |x: &Option<(String, f32)>| x.clone().unwrap_or_default();
            let ((a, sa), (b, sb)) = (part(&a), part(&b));
            println!("{} | ml {sa:.2} {:.2} {a} | hi {sb:.2} {:.2} {b} | en {took} ms {c}", f.rsplit('/').next().unwrap(), serene_core::spoken::same_sounds(&a, &c), serene_core::spoken::same_sounds(&b, &c));
        }
    }

    #[test]
    #[ignore = "needs the Malayalam files and recordings"]
    fn hears_recordings() {
        let began = Instant::now();
        let mut m = Malayalam::load().unwrap();
        println!("loaded in {:?}", began.elapsed());
        for f in std::env::var("SERENE_CLIPS").expect("SERENE_CLIPS").split(';') {
            let sound: Vec<i16> = std::fs::read(f).expect(f)[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let began = Instant::now();
            println!("{f} {:?} {:?}", m.judge(&sound).unwrap(), began.elapsed());
        }
    }
}
