//! Turns speech into text on this PC, with Whisper.
use crate::server::{free_port, secret, send, Running, CREATE_NO_WINDOW};
use serene_core::{heard, listen, names_an_app, no_names, whole_command, Control, Halt};
use serde_json::Value;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ENGINE: &str = "speech/whisper-server.exe";
/// The same program, with the parts for the graphics card.
const CARD_ENGINE: &str = "speech-card/whisper-server.exe";
pub const MODEL: &str = "ggml-base-q5_1.bin";
/// Slower, and better at searches and sentences.
pub const CAREFUL: &str = "ggml-small-q5_1.bin";

pub fn folder() -> Option<PathBuf> {
    crate::server::find(&[MODEL, ENGINE])
}

/// Names it would otherwise mishear. Only used once real words were heard:
/// from noise, Whisper sometimes writes the hint itself.
const NAMES: &str = "Open Chrome. Open Notepad. Open Spotify. Open WhatsApp. Open ChatGPT. Search YouTube. Click Save. Open a new tab.";

/// The careful model hears searches in an accent better when it has seen what
/// they look like. Tried on 36 recordings: 23 exact, against 18.
const SEARCHES: &str = "Search for cheap flights. Look up the opening hours. Google how to boil an egg. Find me a plumber. Open ChatGPT and ask for ideas. Type see you soon.";

/// What's known about the graphics card: nothing yet, it works, or it doesn't.
static CARD: AtomicU8 = AtomicU8::new(0);
const WORKS: u8 = 1;
const BROKEN: u8 = 2;
/// Slower than this, the processor is the better choice.
const SLOW: Duration = Duration::from_millis(450);

/// Is speech worked out on the graphics card? That's about five times faster.
pub fn on_card() -> bool {
    CARD.load(Relaxed) == WORKS
}

/// Stays on the processor, for comparing.
pub fn no_card() {
    CARD.store(BROKEN, Relaxed);
}

/// The speech program next to the local AI's graphics card part. Both were
/// downloaded already, and links to them take no room. Their own shared parts
/// come from different versions, so it needs one whole set from the local AI.
fn card_folder(folder: &Path) -> Option<PathBuf> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let (done, making) = (folder.join("speech-card"), folder.join("speech-card.part"));
    if done.join("whisper-server.exe").is_file() {
        return Some(done);
    }
    if !folder.join("engine/ggml-vulkan.dll").is_file() {
        return None;
    }
    let _ = std::fs::remove_dir_all(&making);
    std::fs::create_dir_all(&making).ok()?;
    let link = |from: PathBuf| {
        let to = making.join(from.file_name()?);
        std::fs::hard_link(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ())).ok()
    };
    for f in std::fs::read_dir(folder.join("engine")).ok()?.flatten() {
        let name = f.file_name().to_string_lossy().to_lowercase();
        // One of them talks to other computers. Nothing here needs that.
        if name.ends_with(".dll") && !name.contains("rpc") && ["ggml", "libomp"].iter().any(|p| name.starts_with(p)) {
            link(f.path())?;
        }
    }
    link(folder.join("speech/whisper.dll"))?;
    link(folder.join(ENGINE))?;
    std::fs::rename(&making, &done).ok()?;
    Some(done)
}

fn launch(folder: &Path, program: &str, model: &str, beam: bool, ctl: &Control) -> Result<Running, Halt> {
    let start = || failed("I couldn’t start speech recognition.");
    let (port, password) = (free_port().ok_or_else(start)?, secret());
    let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8));
    let child = Command::new(folder.join(program))
        .current_dir(folder)
        // Web pages can reach local ports, so the address itself is a secret.
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "--request-path", &format!("/{password}")])
        .args(["--model", model, "--language", "auto", "--threads", &threads.to_string()])
        // Weighing more than one guess helps the careful model, for about 0.1 seconds.
        .args(if beam { &["--beam-size", "5"][..] } else { &[] })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| start())?;
    serene_windows::end_with_us(&child);
    let mut r = Running { child, port, password };
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        ctl.wait(Duration::from_millis(40))?;
        if !matches!(r.child.try_wait(), Ok(None)) || Instant::now() > until {
            return Err(start());
        }
        let health = format!("/{}/health", r.password);
        if matches!(send(&r, "GET", &health, "text/plain", b"", ctl, until), Ok((200, _))) {
            return Ok(r);
        }
    }
}

/// Works out quiet a few times. That prepares the graphics card, finds one that
/// doesn't work, and shows whether it's any faster. There the better model is
/// quick enough for everything: 19 of 22 commands right, against 16.
fn on_the_card(folder: &Path, beam: bool) -> Option<Running> {
    card_folder(folder)?;
    let ctl = Control::default();
    ctl.begin();
    let model = if folder.join(CAREFUL).is_file() { CAREFUL } else { MODEL };
    let r = launch(folder, CARD_ENGINE, model, beam, &ctl).ok()?;
    let quiet = vec![0; 2 * listen::RATE as usize];
    // Another model may be getting ready at the same moment, so one slow answer isn't proof.
    for _ in 0..6 {
        let since = Instant::now();
        let (code, _) = post(&r, &quiet, &[("audio_ctx", "768"), ("temperature_inc", "0.0"), ("language", "en")], &ctl).ok()?;
        if code == 200 && since.elapsed() < SLOW {
            return Some(r);
        }
    }
    None
}

fn post(r: &Running, sound: &[i16], options: &[(&str, &str)], ctl: &Control) -> Result<(u16, String), Halt> {
    let border = secret();
    let until = Instant::now() + Duration::from_secs(60);
    let kind = format!("multipart/form-data; boundary={border}");
    send(r, "POST", &format!("/{}/inference", r.password), &kind, &form(sound, &border, options), ctl, until)
}

pub struct Whisper {
    /// The graphics card version, when it's ready. `None` if it doesn't work here.
    coming: Option<Receiver<Option<Running>>>,
    card: bool,
    folder: PathBuf,
    model: String,
    running: Option<Running>,
    used: Instant,
    english: bool,
}

fn failed(t: &str) -> Halt {
    Halt::Failed(t.into())
}

/// Adds names that are on the screen to a hint. They stay on this PC.
fn with_names(hint: &str, names: &[&str]) -> String {
    if names.is_empty() {
        return hint.into();
    }
    format!("{hint} Names: {}.", names.iter().map(|n| n.trim()).collect::<Vec<_>>().join(", "))
}

/// One form with a sound file in it.
fn form(sound: &[i16], border: &str, options: &[(&str, &str)]) -> Vec<u8> {
    let mut b = vec![];
    let fixed = [("response_format", "verbose_json"), ("temperature", "0.0"), ("no_language_probabilities", "true")];
    for (name, value) in fixed.into_iter().chain(options.iter().copied()) {
        b.extend(format!("--{border}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
    }
    b.extend(format!("--{border}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\n").bytes());
    b.extend(listen::wav(sound));
    b.extend(format!("\r\n--{border}--\r\n").bytes());
    b
}

impl Whisper {
    pub fn find() -> Option<Self> {
        Some(Self::with(folder()?, MODEL))
    }

    /// `None` if only the quick model was downloaded.
    pub fn careful() -> Option<Self> {
        Some(Self::with(crate::server::find(&[CAREFUL, ENGINE])?, CAREFUL))
    }

    pub fn with(folder: PathBuf, model: &str) -> Self {
        Whisper { coming: None, card: false, folder, model: model.into(), running: None, used: Instant::now(), english: serene_windows::speaks_english() }
    }

    /// Nobody has spoken for a while, so it can give its memory back.
    pub fn idle(&self) -> bool {
        self.used.elapsed() > Duration::from_secs(600)
    }

    /// The processor answers from the first second. The graphics card needs a few
    /// to get ready, and takes over after that.
    pub fn ready(&mut self, ctl: &Control) -> Result<(), Halt> {
        self.used = Instant::now();
        if let Some(Ok(new)) = self.coming.as_ref().map(|c| c.try_recv()) {
            self.take_card(new);
        }
        if self.running.as_mut().is_some_and(|r| matches!(r.child.try_wait(), Ok(None))) {
            return Ok(());
        }
        (self.running, self.card) = (None, false);
        self.running = Some(launch(&self.folder, ENGINE, &self.model, self.model != MODEL, ctl)?);
        if self.coming.is_none() && CARD.load(Relaxed) != BROKEN {
            let (tx, rx) = channel();
            let (folder, beam) = (self.folder.clone(), self.model != MODEL);
            std::thread::spawn(move || {
                // If nobody wants it any more, sending fails and the program ends.
                let _ = tx.send(on_the_card(&folder, beam));
            });
            self.coming = Some(rx);
        }
        Ok(())
    }

    fn take_card(&mut self, new: Option<Running>) {
        self.coming = None;
        match new {
            Some(r) => {
                (self.running, self.card) = (Some(r), true);
                CARD.store(WORKS, Relaxed);
            }
            None => CARD.store(BROKEN, Relaxed),
        }
    }

    /// Waits for the graphics card, for measuring.
    pub fn settle(&mut self, ctl: &Control) -> Result<bool, Halt> {
        self.ready(ctl)?;
        if let Some(c) = self.coming.take() {
            self.take_card(c.recv().ok().flatten());
        }
        Ok(self.card)
    }

    /// Commands get a second pass that knows app names. Anything else comes
    /// back as first heard, for the careful model to do better.
    /// `screen` has the names in view.
    pub fn quick(&mut self, sound: &[i16], screen: &[String], ctl: &Control) -> Result<Option<String>, Halt> {
        self.understand(sound, None, screen, |first| names_an_app(first) || (whole_command(first) && !no_names(first)), ctl)
    }

    /// One pass, for a longer request. Only for sound that has words in it:
    /// Whisper may repeat a hint when it hears noise.
    /// `near` are names on the screen that sound like what was heard so far.
    pub fn plain(&mut self, sound: &[i16], near: &[&str], ctl: &Control) -> Result<Option<String>, Halt> {
        let hint = with_names(SEARCHES, near);
        self.understand(sound, self.english.then_some(&hint), &[], |_| false, ctl)
    }

    /// `None` if there were no words in it.
    pub fn hear(&mut self, sound: &[i16], ctl: &Control) -> Result<Option<String>, Halt> {
        self.understand(sound, None, &[], |first| !no_names(first), ctl)
    }

    fn understand(&mut self, sound: &[i16], hint: Option<&str>, screen: &[String], again: impl Fn(&str) -> bool, ctl: &Control) -> Result<Option<String>, Halt> {
        self.ready(ctl)?;
        let sound = &listen::louder(sound)[..];
        // Whisper always looks at 30 seconds. Most requests take 3, so it gets a quarter of that.
        // On 36 recordings that was 40% faster than half, with no more mistakes.
        // Trying again when it’s unsure took seconds and changed nothing for the better.
        let secs = sound.len() / listen::RATE as usize;
        let part = [("audio_ctx", if secs < 7 && !self.card { "384" } else { "768" }), ("temperature_inc", "0.0")];
        let short: &[(&str, &str)] = if sound.len() < 14 * listen::RATE as usize { &part } else { &[] };
        let mut plain = short.to_vec();
        if self.english {
            // Guessing is slower, and can take an accent for another language.
            plain.push(("language", "en"));
        }
        plain.extend(hint.map(|h| ("prompt", h)));
        let (mut first, mut language) = self.ask(sound, &plain, ctl)?;
        if let (Some(h), Some(f)) = (hint, &first) {
            // A name from the screen on its own is a fine request.
            if only_the_hint(h.split(" Names: ").next().unwrap_or(h), f) {
                plain.pop();
                (first, language) = self.ask(sound, &plain, ctl)?;
            }
        }
        let Some(first) = first else { return Ok(None) };
        if !self.english && language != "english" && language != "en" {
            return Ok(Some(first));
        }
        if !again(&first) {
            return Ok(Some(first));
        }
        // There are real words, so now the names are safe to mention.
        let mut hinted = short.to_vec();
        let names = with_names(NAMES, &heard::near(&first, screen, 6));
        hinted.extend([("language", "en"), ("prompt", &names)]);
        let (second, _) = self.ask(sound, &hinted, ctl)?;
        Ok(Some(second.filter(|s| alike(&first, s)).unwrap_or(first)))
    }

    /// The words, and the language they're in.
    fn ask(&mut self, sound: &[i16], options: &[(&str, &str)], ctl: &Control) -> Result<(Option<String>, String), Halt> {
        let Some(r) = self.running.as_ref() else { return Err(failed("I couldn’t start speech recognition.")) };
        let got = post(r, sound, options, ctl);
        if matches!(got, Err(Halt::Failed(_))) && self.card {
            // The graphics card gave up, perhaps because a game needs it.
            CARD.store(BROKEN, Relaxed);
            self.running = None;
            self.ready(ctl)?;
            return self.ask(sound, options, ctl);
        }
        let (code, text) = got?;
        self.used = Instant::now();
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        match v["text"].as_str() {
            Some(t) if code == 200 => Ok((listen::clean(t), v["language"].as_str().unwrap_or("").to_lowercase())),
            _ => Err(failed("I couldn’t turn that into words. Try again.")),
        }
    }
}

/// In noise, Whisper can read the hint back. Nobody asked for that.
fn only_the_hint(hint: &str, heard: &str) -> bool {
    let plain = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let heard = plain(heard);
    heard.split_whitespace().count() > 2 && plain(hint).contains(&heard)
}

/// The hint may fix a name, not change the whole request.
fn alike(first: &str, second: &str) -> bool {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let (a, b) = (words(first), words(second));
    let same = b.iter().filter(|w| a.contains(w)).count();
    same * 3 >= b.len() && same > 0 && b.len() <= a.len() + 2
}

#[cfg(test)]
mod tests {
    use super::{alike, only_the_hint, SEARCHES};

    #[test]
    fn the_hint_is_not_a_request() {
        assert!(only_the_hint(SEARCHES, "Google how to boil an egg"));
        assert!(only_the_hint(SEARCHES, "Look up the opening hours. Google how to boil an egg."));
        assert!(!only_the_hint(SEARCHES, "Google how to boil rice"));
        assert!(!only_the_hint(SEARCHES, "Search for"));
    }

    #[test]
    fn a_hint_only_fixes_names() {
        assert!(alike("Open crew", "Open Chrome"));
        assert!(alike("opens for TV and plays some music", "Open Spotify and play some music"));
        assert!(!alike("the", "Click Save"));
        assert!(!alike("hello", "hello Chrome, Notepad, Spotify"));
    }
}
