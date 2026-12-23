//! English and Hindi read out loud with Supertone's Supertonic 3. It reads letters as
//! they're written, so it needs no dictionary of how words sound.
use crate::malayalam::{engine, Any, ENGINE};
use ort::{session::Session, value::Tensor};
use std::path::{Path, PathBuf};

pub const FILES: [&str; 6] = ["supertonic/duration_predictor.onnx", "supertonic/text_encoder.onnx", "supertonic/vector_estimator.onnx", "supertonic/vocoder.onnx", "supertonic/tts.json", "supertonic/unicode_indexer.json"];
/// Two women and two men. The first two come with the download, the others since.
pub const VOICES: [&str; 4] = ["supertonic/F1.json", "supertonic/M1.json", "supertonic/F2.json", "supertonic/M2.json"];
/// Their names in the settings, in the same order.
pub const NAMES: [&str; 4] = ["Supertonic woman 1", "Supertonic man 1", "Supertonic woman 2", "Supertonic man 2"];
/// Steps from noise to speech. More sound a little better and take longer.
const STEPS: usize = 5;
const PACE: f32 = 1.05;

pub fn folder() -> Option<PathBuf> {
    let mut all: Vec<&str> = FILES.to_vec();
    all.extend(&VOICES[..2]);
    all.push(ENGINE);
    crate::server::find(&all)
}

pub struct Tonic {
    length: Session,
    text: Session,
    steps: Session,
    sound: Session,
    letters: Vec<i64>,
    /// How each voice sounds: two arrays for each. Missing ones are left out.
    styles: Vec<Option<(Vec<f32>, Vec<usize>, Vec<f32>, Vec<usize>)>>,
    pub rate: u32,
    chunk: usize,
    depth: usize,
    seed: u64,
}

fn style(folder: &Path, file: &str) -> Any<(Vec<f32>, Vec<usize>, Vec<f32>, Vec<usize>)> {
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join(file))?)?;
    let take = |k: &str| -> Any<(Vec<f32>, Vec<usize>)> {
        let dims: Vec<usize> = j[k]["dims"].as_array().ok_or("no dims")?.iter().filter_map(|d| d.as_u64().map(|d| d as usize)).collect();
        let mut flat = vec![];
        fn walk(v: &serde_json::Value, out: &mut Vec<f32>) {
            match v {
                serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                serde_json::Value::Number(n) => out.push(n.as_f64().unwrap_or(0.0) as f32),
                _ => {}
            }
        }
        walk(&j[k]["data"], &mut flat);
        Ok((flat, dims))
    };
    let ((a, b), (c, d)) = (take("style_ttl")?, take("style_dp")?);
    Ok((a, b, c, d))
}

impl Tonic {
    pub fn load() -> Result<Self, String> {
        let folder = folder().ok_or("The voice is missing.")?;
        Self::with(&folder).map_err(|e| format!("I couldn’t start the voice: {e}"))
    }

    fn with(folder: &Path) -> Any<Self> {
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 6));
        let open = |file: &str| -> Any<Session> {
            let b = Session::builder(engine(folder)?)?.with_intra_threads(threads).map_err(|e| e.to_string())?;
            let mut b = b.with_intra_op_spinning(false).map_err(|e| e.to_string())?;
            Ok(b.commit_from_file(folder.join(file))?)
        };
        let about: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join(FILES[4]))?)?;
        let letters = serde_json::from_slice::<Vec<i64>>(&std::fs::read(folder.join(FILES[5]))?)?;
        let n = |v: &serde_json::Value| v.as_u64().map(|v| v as usize).ok_or("no number");
        let compress = n(&about["ttl"]["chunk_compress_factor"])?;
        Ok(Tonic {
            length: open(FILES[0])?,
            text: open(FILES[1])?,
            steps: open(FILES[2])?,
            sound: open(FILES[3])?,
            letters,
            styles: VOICES.iter().map(|v| style(folder, v).ok()).collect(),
            rate: n(&about["ae"]["sample_rate"])? as u32,
            chunk: n(&about["ae"]["base_chunk_size"])? * compress,
            depth: n(&about["ttl"]["latent_dim"])? * compress,
            seed: 11,
        })
    }

    /// Whether this one of [`VOICES`] is here.
    pub fn has(&self, voice: usize) -> bool {
        self.styles.get(voice).is_some_and(Option::is_some)
    }

    /// Sound for one sentence, in one of [`VOICES`]. `hindi` reads it as Hindi, and otherwise
    /// as English.
    pub fn say(&mut self, text: &str, hindi: bool, voice: usize) -> Result<Vec<i16>, String> {
        self.make(text, hindi, voice).map_err(|e| format!("I couldn’t read that out: {e}"))
    }

    fn make(&mut self, text: &str, hindi: bool, voice: usize) -> Any<Vec<i16>> {
        let lang = if hindi { "hi" } else { "en" };
        let mut t: String = text.chars().filter(|c| !matches!(c, '*' | '#' | '_' | '`' | '[' | ']' | '|' | '/')).collect();
        t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.ends_with(['.', '!', '?', '।', ',', ';', ':', '"', '\'', ')']) {
            t.push('.');
        }
        let whole = format!("<{lang}>{t}</{lang}>");
        let ids: Vec<i64> = whole.chars().map(|c| self.letters.get(c as usize).copied().unwrap_or(-1)).filter(|i| *i >= 0).collect();
        let n = ids.len();
        if n < 12 {
            return Ok(vec![]);
        }
        let (ttl, ttl_dims, dp, dp_dims) = self.styles.get(voice).and_then(Option::as_ref).or(self.styles[0].as_ref()).ok_or("no voice")?;
        let ids_t = || Tensor::from_array(([1, n], ids.clone()));
        let mask_t = || Tensor::from_array(([1, 1, n], vec![1f32; n]));
        let dp_t = Tensor::from_array((dp_dims.clone(), dp.clone()))?;
        let ttl_t = || Tensor::from_array((ttl_dims.clone(), ttl.clone()));
        let long = self.length.run(ort::inputs!["text_ids" => ids_t()?, "style_dp" => dp_t, "text_mask" => mask_t()?])?;
        let seconds = long[0].try_extract_tensor::<f32>()?.1[0] / PACE;
        let emb = self.text.run(ort::inputs!["text_ids" => ids_t()?, "style_ttl" => ttl_t()?, "text_mask" => mask_t()?])?;
        let (shape, emb) = emb[0].try_extract_tensor::<f32>()?;
        let emb_dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
        let emb = emb.to_vec();
        let samples = (seconds.max(0.2) * self.rate as f32) as usize;
        let parts = samples.div_ceil(self.chunk);
        let size = self.depth * parts;
        let mut x: Vec<f32> = (0..size).map(|_| crate::mouth::noise_pub(&mut self.seed)).collect();
        for step in 0..STEPS {
            let out = self.steps.run(ort::inputs![
                "noisy_latent" => Tensor::from_array(([1, self.depth, parts], x.clone()))?,
                "text_emb" => Tensor::from_array((emb_dims.clone(), emb.clone()))?,
                "style_ttl" => ttl_t()?,
                "text_mask" => mask_t()?,
                "latent_mask" => Tensor::from_array(([1, 1, parts], vec![1f32; parts]))?,
                "current_step" => Tensor::from_array(([1usize], vec![step as f32]))?,
                "total_step" => Tensor::from_array(([1usize], vec![STEPS as f32]))?,
            ])?;
            x = out[0].try_extract_tensor::<f32>()?.1.to_vec();
        }
        let wav = self.sound.run(ort::inputs!["latent" => Tensor::from_array(([1, self.depth, parts], x))?])?;
        let wav = wav[0].try_extract_tensor::<f32>()?.1;
        Ok(wav.iter().take(samples).map(|v| (v.clamp(-1.0, 1.0) * 32_000.0) as i16).collect())
    }
}

/// Sentence by sentence, so the first one can play while the next is made.
pub fn pieces(text: &str) -> Vec<String> {
    let mut all = vec![];
    let mut now = String::new();
    for w in text.split_whitespace() {
        if !now.is_empty() {
            now.push(' ');
        }
        now += w;
        let long = now.chars().count();
        if w.ends_with(['.', '?', '!', '।']) && long > 3 || long > 220 || (long > 120 && w.ends_with(',')) {
            all.push(std::mem::take(&mut now));
        }
    }
    if !now.trim().is_empty() {
        all.push(now);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SERENE_OUT=folder cargo test -p serene-ai --release reads_english_and_hindi -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the voice and the speech files"]
    fn reads_english_and_hindi() {
        let began = std::time::Instant::now();
        let mut t = Tonic::load().unwrap();
        println!("loaded in {:?}", began.elapsed());
        let mut hi = crate::malayalam::Malayalam::hindi().unwrap();
        let folder = PathBuf::from(std::env::var("SERENE_OUT").expect("SERENE_OUT"));
        for (i, (text, hindi, man)) in [
            ("Two packets of Milma milk are in your cart. Pringles aren't sold in this shop.", false, false), ("Tomorrow it will be sunny in Kochi, with thirty one degrees.", false, true),
            ("दो पैकेट मिल्मा दूध कार्ट में डाल दिया।", true, false), ("कल दिल्ली में बारिश हो सकती है।", true, true),
        ].iter().enumerate() {
            let s = Instant::now();
            let sound = t.say(text, *hindi, *man as usize).unwrap();
            let took = s.elapsed();
            std::fs::write(folder.join(format!("tonic-{i}.wav")), crate::mouth::wav_at(&sound, t.rate)).unwrap();
            // 16 000 a second for the listening model.
            let step = t.rate as f32 / 16_000.0;
            let slow: Vec<i16> = (0..(sound.len() as f32 / step) as usize).map(|k| sound[((k as f32 * step) as usize).min(sound.len() - 1)]).collect();
            let heard = if *hindi { hi.judge(&slow).unwrap().map(|h| h.0) } else { None };
            println!("{i} {:.1} s of sound in {} ms: {text}\n   heard: {heard:?}", sound.len() as f32 / t.rate as f32, took.as_millis());
        }
    }
    use std::time::Instant;
}
