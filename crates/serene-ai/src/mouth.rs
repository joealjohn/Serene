//! Reads Malayalam and Hindi out loud on this PC, with the Indic Tiny TTS voices. Text
//! becomes letters, the letters a picture of the sound, and that the sound itself.
use crate::malayalam::{engine, Any, Tongue, ENGINE};
use ort::{session::Session, value::Tensor};
use rustfft::{num_complex::Complex, FftPlanner};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const RATE: u32 = 24_000;
pub const SOUND: &str = "voice-sound.onnx";
pub const MALAYALAM: [&str; 3] = ["voice-malayalam-text.onnx", "voice-malayalam-flow.onnx", "voice-malayalam.json"];
pub const HINDI: [&str; 3] = ["voice-hindi-text.onnx", "voice-hindi-flow.onnx", "voice-hindi.json"];

const BANDS: usize = 100;
const FFT: usize = 1024;
const HOP: usize = 256;
const BINS: usize = FFT / 2 + 1;
/// Longer sentences are cut at a comma or a space, so the first words come sooner.
const LONGEST: usize = 160;

pub fn folder() -> Option<PathBuf> {
    let [a, b, c] = MALAYALAM;
    let [d, e, f] = HINDI;
    crate::server::find(&[a, b, c, d, e, f, SOUND, ENGINE])
}

struct Voice {
    text: Session,
    flow: Session,
    letters: HashMap<char, i64>,
    language: i64,
    /// A woman's voice and a man's.
    speakers: [i64; 2],
    paces: [f32; 2],
    level: (f32, f32),
}

pub struct Mouth {
    malayalam: Voice,
    hindi: Voice,
    sound: Session,
    seed: u64,
}

fn open(folder: &Path, file: &str) -> Any<Session> {
    let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 6));
    let b = Session::builder(engine(folder)?)?.with_intra_threads(threads).map_err(|e| e.to_string())?;
    let mut b = b.with_intra_op_spinning(false).map_err(|e| e.to_string())?;
    Ok(b.commit_from_file(folder.join(file))?)
}

impl Voice {
    fn load(folder: &Path, tongue: Tongue) -> Any<Self> {
        let [text, flow, about] = if tongue == Tongue::Hindi { HINDI } else { MALAYALAM };
        let j: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join(about))?)?;
        let all = j["vocab"]["symbols"].as_array().ok_or("no letters")?;
        // “c:അ” is the letter അ, and its place in the list is its number.
        let letters = all.iter().enumerate().filter_map(|(i, s)| Some((s.as_str()?.strip_prefix("c:")?.chars().next()?, i as i64))).collect();
        let number = |v: &serde_json::Value| v.as_f64().map(|n| n as f32).ok_or("no number");
        let speaker = |who: &str| -> Any<(i64, f32)> {
            let name = j["voices"][who].as_str().ok_or("no voice")?;
            Ok((j["ids"]["speakers"][name].as_i64().ok_or("no speaker")?, number(&j["synthesis"]["length_scale"][name]).unwrap_or(1.0)))
        };
        let (woman, man) = (speaker("female")?, speaker("male").or(speaker("female"))?);
        Ok(Voice {
            text: open(folder, text)?,
            flow: open(folder, flow)?,
            letters,
            language: j["ids"]["language"].as_i64().ok_or("no language")?,
            speakers: [woman.0, man.0],
            paces: [woman.1, man.1],
            level: (number(&j["mel_stats"][0])?, number(&j["mel_stats"][1])?),
        })
    }

    fn numbers(&self, text: &str) -> Vec<i64> {
        // Between any two letters stands an empty one.
        let mut out = vec![0];
        for c in text.chars() {
            if let Some(n) = self.letters.get(&c) {
                out.extend([*n, 0]);
            }
        }
        out
    }
}

impl Mouth {
    pub fn load() -> Result<Self, String> {
        let folder = folder().ok_or("The voices are missing.")?;
        let load = || -> Any<Self> { Ok(Mouth { malayalam: Voice::load(&folder, Tongue::Malayalam)?, hindi: Voice::load(&folder, Tongue::Hindi)?, sound: open(&folder, SOUND)?, seed: 7 }) };
        load().map_err(|_| "I couldn’t start the voices.".into())
    }

    /// Sound for one of the pieces that `pieces` makes, in a woman's or a man's voice.
    pub fn say(&mut self, piece: &str, tongue: Tongue, man: bool) -> Result<Vec<i16>, String> {
        self.make(piece, tongue, man).map_err(|_| "I couldn’t read that out.".into())
    }

    fn make(&mut self, piece: &str, tongue: Tongue, man: bool) -> Any<Vec<i16>> {
        let v = if tongue == Tongue::Hindi { &mut self.hindi } else { &mut self.malayalam };
        let ids = v.numbers(piece);
        if ids.len() < 5 {
            return Ok(vec![]);
        }
        let n = ids.len();
        let one = |x: i64| Tensor::from_array(([1usize], vec![x]));
        let read = v.text.run(ort::inputs!["tokens" => Tensor::from_array(([1, n], ids))?, "token_lengths" => one(n as i64)?, "language" => one(v.language)?, "speaker" => one(v.speakers[man as usize])?, "style" => one(0)?])?;
        let (mean, long) = (read["mu_x"].try_extract_tensor::<f32>()?.1, read["logw"].try_extract_tensor::<f32>()?.1);
        let cond = read["cond"].try_extract_tensor::<f32>()?.1.to_vec();
        // How long each letter lasts, and which letter each moment belongs to.
        let mut ends = vec![];
        let mut sum = 0f64;
        for w in long {
            sum += (w.exp().ceil() * v.paces[man as usize]) as f64;
            ends.push(sum);
        }
        let real = (sum as usize).max(1);
        let moments = real.div_ceil(2) * 2;
        let (mut mu, mut mask) = (vec![0f32; BANDS * moments], vec![0f32; moments]);
        let mut at = 0;
        for m in 0..real {
            while at + 1 < n && ends[at] <= m as f64 {
                at += 1;
            }
            mask[m] = 1.0;
            for b in 0..BANDS {
                mu[b * moments + m] = mean[b * n + at];
            }
        }
        // It starts as noise and becomes speech in four steps.
        let mut x: Vec<f32> = (0..BANDS * moments).map(|_| noise(&mut self.seed) * 0.667).collect();
        for step in 0..4 {
            let go = v.flow.run(ort::inputs![
                "x" => Tensor::from_array(([1, BANDS, moments], x.clone()))?,
                "mask" => Tensor::from_array(([1, 1, moments], mask.clone()))?,
                "mu" => Tensor::from_array(([1, BANDS, moments], mu.clone()))?,
                "t" => Tensor::from_array(([1usize], vec![step as f32 * 0.25]))?,
                "cond" => Tensor::from_array(([1, cond.len()], cond.clone()))?,
            ])?;
            let go = go["v"].try_extract_tensor::<f32>()?.1;
            x.iter_mut().zip(go).for_each(|(x, v)| *x += 0.25 * v);
        }
        let mel: Vec<f32> = (0..BANDS).flat_map(|b| x[b * moments..b * moments + real].iter().map(|x| x * v.level.1 + v.level.0).collect::<Vec<_>>()).collect();
        let waves = self.sound.run(ort::inputs!["mel" => Tensor::from_array(([1, BANDS, real], mel))?])?;
        Ok(sound(waves["real"].try_extract_tensor::<f32>()?.1, waves["imag"].try_extract_tensor::<f32>()?.1, real))
    }
}

/// Even noise with a normal spread.
pub fn noise_pub(seed: &mut u64) -> f32 {
    noise(seed)
}

fn noise(seed: &mut u64) -> f32 {
    let mut next = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        ((*seed >> 11) as f64 / (1u64 << 53) as f64).max(1e-12)
    };
    let (a, b) = (next(), next());
    ((-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()) as f32
}

/// Puts the waves of all moments together, each fading into the next.
fn sound(real: &[f32], imag: &[f32], moments: usize) -> Vec<i16> {
    let back = FftPlanner::<f32>::new().plan_fft_inverse(FFT);
    let window: Vec<f32> = (0..FFT).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos()).collect();
    let total = FFT + HOP * (moments - 1);
    let (mut out, mut weight) = (vec![0f32; total], vec![0f32; total]);
    let mut buf = vec![Complex::new(0.0, 0.0); FFT];
    for m in 0..moments {
        for b in 0..BINS {
            let c = Complex::new(real[b * moments + m], if b == 0 || b == FFT / 2 { 0.0 } else { imag[b * moments + m] });
            buf[b] = c;
            if b > 0 && b < FFT / 2 {
                buf[FFT - b] = c.conj();
            }
        }
        back.process(&mut buf);
        for (i, w) in window.iter().enumerate() {
            out[m * HOP + i] += buf[i].re / FFT as f32 * w;
            weight[m * HOP + i] += w * w;
        }
    }
    let half = FFT / 2;
    (half..total.saturating_sub(half)).map(|i| ((out[i] / weight[i].max(1e-8)).clamp(-1.0, 1.0) * 32_000.0) as i16).collect()
}

/// How the letters of the alphabet are called, from A to Z.
const NAMES: [[&str; 26]; 2] = [
    ["എ", "ബി", "സി", "ഡി", "ഇ", "എഫ്", "ജി", "എച്ച്", "ഐ", "ജെ", "കെ", "എൽ", "എം", "എൻ", "ഒ", "പി", "ക്യൂ", "ആർ", "എസ്", "ടി", "യു", "വി", "ഡബ്ല്യു", "എക്സ്", "വൈ", "ഇസഡ്"],
    ["ए", "बी", "सी", "डी", "ई", "एफ", "जी", "एच", "आई", "जे", "के", "एल", "एम", "एन", "ओ", "पी", "क्यू", "आर", "एस", "टी", "यू", "वी", "डब्ल्यू", "एक्स", "वाई", "ज़ेड"],
];
const DIGITS: [[&str; 10]; 2] = [["പൂജ്യം", "ഒന്ന്", "രണ്ട്", "മൂന്ന്", "നാല്", "അഞ്ച്", "ആറ്", "ഏഴ്", "എട്ട്", "ഒമ്പത്"], ["शून्य", "एक", "दो", "तीन", "चार", "पांच", "छह", "सात", "आठ", "नौ"]];
/// Names that aren't spoken the way they're written.
const KNOWN: &[(&str, &str, &str)] = &[
    ("gmail", "ജീമെയിൽ", "जीमेल"), ("youtube", "യൂട്യൂബ്", "यूट्यूब"), ("google", "ഗൂഗിൾ", "गूगल"), ("whatsapp", "വാട്സാപ്പ്", "व्हाट्सऐप"), ("chrome", "ക്രോം", "क्रोम"), ("chatgpt", "ചാറ്റ് ജിപിടി", "चैट जीपीटी"), ("claude", "ക്ലോഡ്", "क्लॉड"),
    ("facebook", "ഫേസ്ബുക്ക്", "फेसबुक"), ("instagram", "ഇൻസ്റ്റഗ്രാം", "इंस्टाग्राम"), ("amazon", "ആമസോൺ", "अमेज़न"), ("jiomart", "ജിയോമാർട്ട്", "जियोमार्ट"), ("windows", "വിൻഡോസ്", "विंडोज"), ("microsoft", "മൈക്രോസോഫ്റ്റ്", "माइक्रोसॉफ्ट"), ("email", "ഇമെയിൽ", "ईमेल"),
    ("file", "ഫയൽ", "फाइल"), ("page", "പേജ്", "पेज"), ("video", "വീഡിയോ", "वीडियो"), ("tab", "ടാബ്", "टैब"), ("cart", "കാർട്ട്", "कार्ट"), ("notepad", "നോട്ട്പാഡ്", "नोटपैड"),
];

/// A Latin word in the letters of the language. Only for what the AI left in Latin.
fn in_letters(word: &str, hindi: bool) -> String {
    let h = hindi as usize;
    let low = word.to_lowercase();
    if let Some(k) = KNOWN.iter().find(|k| k.0 == low) {
        return if hindi { k.2 } else { k.1 }.into();
    }
    if word.len() <= 4 && word.chars().all(|c| c.is_ascii_uppercase()) {
        return word.bytes().map(|b| NAMES[h][(b - b'A') as usize]).collect::<Vec<_>>().join(" ");
    }
    // Consonants, two letters first.
    const SOUNDS: &[(&str, &str, &str)] = &[
        ("sh", "ഷ", "श"), ("ch", "ച", "च"), ("th", "ത", "थ"), ("ph", "ഫ", "फ"), ("ck", "ക", "क"), ("wh", "വ", "व"), ("gh", "ഗ", "ग"), ("b", "ബ", "ब"), ("c", "ക", "क"), ("d", "ഡ", "ड"), ("f", "ഫ", "फ"), ("g", "ഗ", "ग"), ("h", "ഹ", "ह"), ("j", "ജ", "ज"), ("k", "ക", "क"),
        ("l", "ല", "ल"), ("m", "മ", "म"), ("n", "ന", "न"), ("p", "പ", "प"), ("q", "ക", "क"), ("r", "ര", "र"), ("s", "സ", "स"), ("t", "ട", "ट"), ("v", "വ", "व"), ("w", "വ", "व"), ("x", "ക്സ", "क्स"), ("y", "യ", "य"), ("z", "സ", "ज़"),
    ];
    // Vowels at the start of a word, and behind a consonant.
    const VOWELS: &[(&str, [&str; 2], [&str; 2])] = &[
        ("ee", ["ഈ", "ീ"], ["ई", "ी"]), ("ea", ["ഈ", "ീ"], ["ई", "ी"]), ("oo", ["ഊ", "ൂ"], ["ऊ", "ू"]), ("ai", ["എയ്", "െയ്"], ["ए", "े"]), ("ay", ["എയ്", "െയ്"], ["ए", "े"]), ("ou", ["ഔ", "ൗ"], ["औ", "ौ"]), ("a", ["ആ", "ാ"], ["आ", "ा"]), ("e", ["എ", "െ"], ["ए", "े"]),
        ("i", ["ഇ", "ി"], ["इ", "ि"]), ("o", ["ഒ", "ൊ"], ["ओ", "ो"]), ("u", ["ഉ", "ു"], ["उ", "ु"]),
    ];
    // A final e isn't spoken.
    let low = if low.len() > 3 && low.ends_with('e') { &low[..low.len() - 1] } else { &low };
    let (mut out, mut rest, mut open) = (String::new(), low, false);
    while !rest.is_empty() {
        if let Some((l, ml, hi)) = SOUNDS.iter().find(|s| rest.starts_with(s.0)) {
            if open {
                out += if hindi { "्" } else { "്" };
            }
            out += if hindi { hi } else { ml };
            (rest, open) = (&rest[l.len()..], true);
            // Doubled letters are one sound.
            while l.len() == 1 && rest.starts_with(l) {
                rest = &rest[1..];
            }
        } else if let Some((l, ml, hi)) = VOWELS.iter().find(|v| rest.starts_with(v.0)) {
            out += if hindi { hi } else { ml }[open as usize];
            (rest, open) = (&rest[l.len()..], false);
        } else {
            let n = rest.chars().next().map_or(1, char::len_utf8);
            (rest, open) = (&rest[n..], false);
        }
    }
    if open && !hindi {
        out += "്";
    }
    out
}

/// Which voice reads this. `None` is the English one that Windows has.
pub fn tongue_of(text: &str) -> Option<Tongue> {
    match serene_core::spoken::language(text) {
        "Malayalam" => Some(Tongue::Malayalam),
        "Hindi" => Some(Tongue::Hindi),
        _ => None,
    }
}

/// Text to read, sentence by sentence, with only letters the voice knows.
pub fn pieces(text: &str, tongue: Tongue) -> Vec<String> {
    let hindi = tongue == Tongue::Hindi;
    // Older texts write a final letter as three signs.
    let mut text = text.replace("\u{200b}", "");
    for (old, new) in [("ന്\u{200d}", "ൻ"), ("ര്\u{200d}", "ർ"), ("ല്\u{200d}", "ൽ"), ("ള്\u{200d}", "ൾ"), ("ണ്\u{200d}", "ൺ"), ("₹", " "), ("%", if hindi { " प्रतिशत " } else { " ശതമാനം " }), ("&", if hindi { " और " } else { " ആൻഡ് " }), ("@", " at "), ("…", ". "), ("\n", ". ")] {
        text = text.replace(old, new);
    }
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            if out.chars().last().is_some_and(|c| c.is_alphabetic()) {
                out.push(' ');
            }
            *out += &in_letters(word, hindi);
            word.clear();
        }
    };
    let mut before = ' ';
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            if let Some(d) = c.to_digit(10) {
                out += &format!(" {} ", DIGITS[hindi as usize][d as usize]);
            } else if c == ',' && before.is_ascii_digit() {
                // 20,000 is one number.
            } else if !matches!(c, '\u{200c}' | '\u{200d}' | '*' | '_' | '#' | '`') {
                out.push(match c {
                    '।' if !hindi => '.',
                    '”' | '“' | '„' | '«' | '»' => '"',
                    '’' | '‘' => '\'',
                    ':' | ';' if hindi => ',',
                    '/' | '(' | ')' | '[' | ']' | '|' => ' ',
                    c => c,
                });
            }
        }
        before = c;
    }
    flush(&mut word, &mut out);
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut all = vec![];
    let mut now = String::new();
    for w in out.split(' ') {
        if !now.is_empty() {
            now.push(' ');
        }
        now += w;
        let long = now.chars().count();
        if w.ends_with(['.', '?', '!', '।']) && long > 2 || long > LONGEST || (long > LONGEST / 2 && w.ends_with(',')) {
            all.push(std::mem::take(&mut now));
        }
    }
    if !now.is_empty() {
        all.push(now);
    }
    all.retain(|p| p.chars().any(char::is_alphabetic));
    all
}

/// The sound as a WAV file.
pub fn wav(sound: &[i16]) -> Vec<u8> {
    wav_at(sound, RATE)
}

pub fn wav_at(sound: &[i16], rate: u32) -> Vec<u8> {
    let bytes = sound.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for (v, n) in [(16u32, 4), (1, 2), (1, 2), (rate, 4), (rate * 2, 4), (2, 2), (16, 2)] {
        out.extend(&v.to_le_bytes()[..n]);
    }
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    out.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_what_the_voice_can_read() {
        let ml = |t: &str| pieces(t, Tongue::Malayalam);
        assert_eq!(ml("Gmail തുറന്നു. 2 മെയിൽ വന്നു!"), ["ജീമെയിൽ തുറന്നു.", "രണ്ട് മെയിൽ വന്നു!"]);
        assert_eq!(pieces("Milma दूध मिला। कीमत 28 रुपये है।", Tongue::Hindi), ["मिल्मा दूध मिला।", "कीमत दो आठ रुपये है।"]);
        assert_eq!(ml("PDF-ൽ ഉണ്ട്"), ["പി ഡി എഫ്-ൽ ഉണ്ട്"]);
        assert!(ml("...").is_empty() && ml("").is_empty());
        assert!(ml(&"ഇത് ഒരു നീണ്ട വാചകം ആണ് ".repeat(20)).iter().all(|p| p.chars().count() < LONGEST + 30));
        assert_eq!((tongue_of("ശരി"), tongue_of("ठीक है"), tongue_of("Fine")), (Some(Tongue::Malayalam), Some(Tongue::Hindi), None));
        let w = wav(&[0, 1, -1]);
        assert_eq!((w.len(), &w[..4], &w[36..40]), (50, &b"RIFF"[..], &b"data"[..]));
    }

    /// Reads sentences out into files, and lets the listening models write them down.
    /// `SERENE_OUT=folder cargo test -p serene-ai --release says_what_it_should -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the voices and the speech files"]
    fn says_what_it_should() {
        use crate::malayalam::Malayalam;
        let began = std::time::Instant::now();
        let mut m = Mouth::load().unwrap();
        println!("loaded in {:?}", began.elapsed());
        let (mut ml, mut hi) = (Malayalam::load().unwrap(), Malayalam::hindi().unwrap());
        let folder = PathBuf::from(std::env::var("SERENE_OUT").expect("SERENE_OUT"));
        for (i, text) in [
            "രണ്ട് പാക്കറ്റ് മിൽമ പാൽ കാർട്ടിൽ ചേർത്തു. പ്രിംഗിൾസ് ഈ കടയിൽ ഇല്ല.", "നാളെ കൊച്ചിയിൽ മഴ പെയ്യാൻ സാധ്യതയുണ്ട്.", "Gmail-ൽ മൂന്ന് പുതിയ മെയിൽ ഉണ്ട്.",
            "दो पैकेट मिल्मा दूध कार्ट में डाल दिया। प्रिंगल्स इस दुकान में नहीं है।", "कल दिल्ली में बारिश हो सकती है।", "YouTube पर तीन वीडियो मिले।",
        ].iter().enumerate() {
            let tongue = tongue_of(text).unwrap();
            for (n, p) in pieces(text, tongue).iter().enumerate() {
                let t = std::time::Instant::now();
                let s = m.say(p, tongue, false).unwrap();
                let took = t.elapsed();
                std::fs::write(folder.join(format!("{i}-{n}.wav")), wav(&s)).unwrap();
                // The listening models want 16 000 a second, so every third pair becomes one.
                let slow: Vec<i16> = (0..s.len() * 2 / 3).map(|k| { let x = k as f32 * 1.5; let (a, f) = (x as usize, x.fract()); (s[a] as f32 * (1.0 - f) + *s.get(a + 1).unwrap_or(&0) as f32 * f) as i16 }).collect();
                let heard = if tongue == Tongue::Hindi { hi.judge(&slow) } else { ml.judge(&slow) }.unwrap();
                println!("{i}-{n} {:.1} s of sound in {} ms: {p}\n      heard: {heard:?}", s.len() as f32 / RATE as f32, took.as_millis());
            }
        }
    }
}
