//! Listens from when you start it until you stop it, and hands each request to
//! the bar. The words are worked out during the pause after you speak. A quick
//! model hears commands, and a careful one hears everything else.
use crate::bar::Msg;
use serene_ai::malayalam::{Malayalam, Tongue};
use serene_ai::mouth::{pieces, tongue_of, wav, wav_at, Mouth};
use serene_ai::tonic::Tonic;
use serene_ai::whisper::{on_card, Whisper};
use serene_core::focus::{self, Look};
use serene_core::listen::{loudness, BLOCK, Ear, Listener, KNOWN_PAUSE, LONGEST, PAUSE, SHORT_PAUSE};
use serene_core::parts::unfinished;
use serene_core::{heard, names_an_app, whole_command, Control, Desktop, Halt, Window};
use serene_windows::{mic, shell, speak, Marks, WinDesktop};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Quiet blocks before working out the words: 120 ms.
const EARLY: usize = 6;
/// 300 ms: late enough to have a softly spoken last word.
const LATER: usize = 15;
/// The graphics card is done so soon that it can start at 240 ms.
const LATER_ON_CARD: usize = 12;
/// Longer speech takes longer to work out, so it's only done once, at the end.
const EARLY_MOST: usize = 10 * 16_000;
/// The sound wave has settled after a second and a half.
const CALM: usize = 75;
/// 20 seconds without even a hiss.
const MUTED: usize = 20 * 50;

#[derive(Debug)]
pub enum Heard {
    /// How loud it is, from 0 to 1, about 17 times a second, and 5 in a quiet room.
    Level(f32),
    /// Somebody clearly started to talk.
    Started,
    /// What was said so far. More may come.
    SoFar(String),
    /// They stopped talking. The words come next.
    Working,
    /// `clear` is false for something so quiet that it may not be for Serene.
    /// `also` is what the program for another language made of the same sound.
    Words { text: String, clear: bool, also: Option<String> },
    /// Somebody spoke, but there were no words in it.
    Missed,
    /// Not a single sound for a long time.
    Muted,
    /// The microphone is off now.
    Failed(String),
    /// One more sentence of the owner's voice was learned, and what was heard in it. 3 is
    /// all of them.
    Learned(usize, String),
    /// A sentence for learning the voice was too short to count.
    TooShort(String),
    /// Somebody else talked, so nothing was done. What they said.
    Stranger(String),
}

type Tell = Arc<dyn Fn(Heard) + Send + Sync>;
type Model = Arc<Mutex<Option<Whisper>>>;

#[derive(Clone, Default)]
struct Ears {
    quick: Model,
    careful: Model,
    /// Used instead of both when somebody speaks Malayalam.
    malayalam: Arc<Mutex<Option<Malayalam>>>,
    hindi: Arc<Mutex<Option<Malayalam>>>,
    /// 0 is English, 1 Malayalam and 2 all languages.
    tongue: Arc<AtomicUsize>,
    /// The languages they speak: 1 English, 2 Malayalam, 4 Hindi. 0 is all.
    langs: Arc<std::sync::atomic::AtomicU8>,
    /// Hindi was spoken last, and not Malayalam.
    last_hindi: Arc<AtomicBool>,
    screen: Screen,
    /// The microphone is on, so the models stay loaded.
    open: Arc<AtomicBool>,
    /// Serene is talking itself, and that isn't a request.
    talking: Arc<AtomicBool>,
    /// Since when it plays what it's saying, and how loud each moment of that is.
    sounding: Arc<Mutex<Option<(Instant, Vec<f32>)>>>,
    /// Counts up whenever it should be quiet, or say something else.
    words: Arc<AtomicUsize>,
    mouth: Arc<Mutex<Option<Mouth>>>,
    /// English and Hindi, if its files are here.
    tonic: Arc<Mutex<Option<Tonic>>>,
    /// Only this voice counts, if it's set.
    owner: Arc<Mutex<Option<Vec<Vec<f32>>>>>,
    /// The sentences of a voice that it's learning.
    learning: Arc<Mutex<Option<Vec<Vec<f32>>>>>,
    who: Arc<Mutex<Option<serene_ai::voiceid::Ears>>>,
    /// The voiceprint of what Serene is saying, so its own voice coming back isn't taken
    /// for somebody talking. One for each of its voices, once made.
    own: Arc<Mutex<Option<Vec<f32>>>>,
    /// When somebody other than the owner talked last.
    others: Arc<Mutex<Option<Instant>>>,
    voices: Arc<Mutex<std::collections::HashMap<&'static str, Vec<f32>>>>,
    /// The voice chosen for English, Malayalam and Hindi. Empty is the usual one.
    chosen: Arc<Mutex<[String; 3]>>,
}

/// The names of the buttons, links and people in the window in use, read when
/// somebody starts to talk. They're only compared with the words, on this PC.
#[derive(Clone, Default)]
struct Screen {
    names: Arc<Mutex<Vec<String>>>,
    look: Option<Sender<()>>,
}

impl Screen {
    fn start() -> Self {
        let (look, todo) = channel();
        let s = Screen { names: Arc::default(), look: Some(look) };
        let names = s.names.clone();
        std::thread::spawn(move || {
            let mut desk = WinDesktop::new(Marks::start());
            while todo.recv().is_ok() {
                while todo.try_recv().is_ok() {}
                let w = shell::last_front();
                let seen = if w == Window(0) { None } else { desk.view(w).ok() };
                *lock(&names) = seen.map(|v| short_names(v.items.into_iter().map(|i| i.found.name))).unwrap_or_default();
            }
        });
        s
    }

    fn look(&self) {
        if let Some(l) = &self.look {
            let _ = l.send(());
        }
    }

    fn names(&self) -> Vec<String> {
        lock(&self.names).clone()
    }
}

/// A chat in a list is “Karla, see you at 5, 10:32”. The name comes first.
fn short_names(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in all {
        let first = n.trim().lines().next().unwrap_or("");
        let n = if first.chars().count() <= 40 { first.to_string() } else { first.split_whitespace().take(4).collect::<Vec<_>>().join(" ") };
        // Your own address is on the screen in Gmail. It mustn't replace the one you say.
        if !n.is_empty() && !n.contains('@') && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Stop only works on something that's running.
fn running() -> Arc<Control> {
    let c = Control::default();
    c.begin();
    Arc::new(c)
}

/// Sound to work out, and how much talking was in it.
struct Clip {
    /// Which request it belongs to, counted from 1.
    id: u64,
    sound: Vec<i16>,
    talked: usize,
    /// Long enough for the careful model.
    whole: bool,
    last: bool,
    clear: bool,
}

struct Words {
    id: u64,
    text: String,
    /// How much talking they came from.
    talked: usize,
    /// Nothing would make them better.
    sure: bool,
    also: Option<String>,
}

#[derive(Default)]
struct Shared {
    known: Mutex<Option<Words>>,
    /// The careful model at work, on which request, and how much talking it knows about.
    busy: Mutex<Option<(u64, usize, Arc<Control>)>>,
    /// Whose voice it was, piece by piece: for which request, how many pieces were sent
    /// to look at, and what came back.
    looks: Mutex<Vec<(u64, usize, Vec<Look>)>>,
}

/// A piece of sound to tell whose voice it is: the request, where it starts, and the sound.
type Piece = (u64, usize, Vec<i16>);

impl Shared {
    /// Looks at the pieces while somebody still talks, so nothing has to wait for it.
    fn watch(&self, ears: &Ears, todo: &Receiver<Piece>) {
        let mut peak: (u64, f32) = (0, 0.0);
        while let Ok((id, at, sound)) = todo.recv() {
            let loud = sound.chunks_exact(BLOCK).map(loudness).fold(0.0, f32::max);
            peak = (id, if peak.0 == id { peak.1.max(loud) } else { loud });
            let like = focus::enough(&sound, peak.1).then(|| {
                let mut who = lock(&ears.who);
                if who.is_none() {
                    *who = serene_ai::voiceid::Ears::load().ok();
                }
                let print = who.as_mut()?.print_of_part(&sound)?;
                drop(who);
                lock(&ears.owner).as_ref().map(|o| serene_ai::voiceid::closest(o, &print))
            });
            if let Some(l) = lock(&self.looks).iter_mut().find(|l| l.0 == id) {
                l.2.push(Look { at, like: like.flatten() });
            }
        }
    }

    /// Leaves only what the owner said, if somebody else talked as well.
    fn only_owner(&self, clip: &mut Clip) {
        // Only the last pieces can still be missing, and only the end is worth a wait.
        let until = Instant::now() + Duration::from_millis(if clip.last { 300 } else { 0 });
        let looks = loop {
            let all = lock(&self.looks).iter().find(|l| l.0 == clip.id).map(|l| (l.1, l.2.clone()));
            let Some((sent, all)) = all else { return };
            if all.len() >= sent || Instant::now() >= until {
                break all;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        if let Some(parts) = focus::mine(&looks, &clip.sound) {
            let before = clip.sound.len();
            clip.sound = focus::only(&clip.sound, &parts);
            if clip.last {
                crate::history::note(&format!("  left out {:.1} s of other voices", (before - clip.sound.len()) as f32 / 16_000.0));
            }
        }
    }
}

pub struct Voice {
    tx: Sender<Msg>,
    ctx: eframe::egui::Context,
    ears: Ears,
    on: Arc<AtomicBool>,
    ctl: Arc<Control>,
    /// Anything from before the microphone was last turned off is ignored.
    pub turn: u64,
}

impl Voice {
    pub fn new(tx: Sender<Msg>, ctx: eframe::egui::Context) -> Self {
        let ears = Ears { screen: Screen::start(), ..Default::default() };
        let quiet = ears.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            // The voices take a few hundred MB, and are back in a second or two.
            let long = lock(&quiet.sounding).as_ref().is_some_and(|(at, _)| at.elapsed() > Duration::from_secs(600));
            if long && !quiet.talking.load(Relaxed) {
                if let (Ok(mut t), Ok(mut m)) = (quiet.tonic.try_lock(), quiet.mouth.try_lock()) {
                    (*t, *m) = (None, None);
                }
            }
            if quiet.open.load(Relaxed) {
                continue;
            }
            for ear in [&quiet.malayalam, &quiet.hindi] {
                if let Ok(mut e) = ear.try_lock() {
                    if e.as_ref().is_some_and(Malayalam::idle) {
                        *e = None;
                    }
                }
            }
            for ear in [&quiet.quick, &quiet.careful] {
                if let Ok(mut e) = ear.try_lock() {
                    if e.as_ref().is_some_and(Whisper::idle) {
                        *e = None;
                    }
                }
            }
        });
        Voice { tx, ctx, ears, on: Arc::default(), ctl: running(), turn: 0 }
    }

    /// Reads this out, in the language it's in. What it was saying before stops.
    pub fn aloud(&self, text: &str) {
        let (ears, text) = (self.ears.clone(), text.to_string());
        let mine = ears.words.fetch_add(1, Relaxed) + 1;
        ears.talking.store(true, Relaxed);
        std::thread::spawn(move || {
            let on = || ears.words.load(Relaxed) == mine;
            let mut until = Instant::now();
            let voice = std::cell::Cell::new("");
            // The next piece is made while this one plays, so there's no gap.
            let mut say = |wav: Vec<u8>| {
                while on() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(15));
                }
                if on() {
                    know_voice(&ears, voice.get(), &wav);
                    let levels = levels_of(&wav);
                    until = Instant::now() + speak::play(wav);
                    *lock(&ears.sounding) = Some((Instant::now(), levels));
                }
            };
            let tongue = tongue_of(&text);
            let chosen = lock(&ears.chosen)[match tongue {
                None => 0,
                Some(Tongue::Malayalam) => 1,
                Some(Tongue::Hindi) => 2,
            }]
            .clone();
            match way(&chosen, tongue) {
                // The first sentence plays while the rest is made, and the rest plays as one
                // sound: each new sound leaves a gap.
                Way::Tonic(n) => {
                    let mut held = lock(&ears.tonic);
                    if held.is_none() {
                        *held = Tonic::load().ok();
                    }
                    let Some(t) = held.as_mut() else { return ears.talking.store(false, Relaxed) };
                    voice.set(serene_ai::tonic::NAMES[n]);
                    let mut rest = vec![];
                    for (i, p) in serene_ai::tonic::pieces(&text).iter().enumerate() {
                        if !on() {
                            break;
                        }
                        if let Ok(sound) = t.say(p, tongue == Some(Tongue::Hindi), n) {
                            if i == 0 {
                                say(wav_at(&sound, t.rate));
                            } else {
                                rest.extend(sound);
                                rest.extend(std::iter::repeat_n(0, t.rate as usize / 8));
                            }
                        }
                    }
                    if !rest.is_empty() {
                        say(wav_at(&rest, t.rate));
                    }
                }
                Way::Indic(tongue, man) => {
                    voice.set(if man { INDIC[1] } else { INDIC[0] });
                    let mut held = lock(&ears.mouth);
                    if held.is_none() {
                        *held = Mouth::load().ok();
                    }
                    // A piece takes about 70 ms to make, so all of it is made first and plays
                    // as one sound, without gaps between the pieces.
                    if let Some(m) = held.as_mut() {
                        let mut all = vec![];
                        for p in pieces(&text, tongue) {
                            if !on() {
                                break;
                            }
                            if let Ok(sound) = m.say(&p, tongue, man) {
                                all.extend(sound);
                                all.extend(std::iter::repeat_n(0, serene_ai::mouth::RATE as usize / 10));
                            }
                        }
                        if !all.is_empty() {
                            say(wav(&all));
                        }
                    }
                }
                Way::Windows(name) => {
                    voice.set("Windows");
                    if let Some(wav) = speak::english_as(&text, ears.tongue.load(Relaxed) == 2, &name) {
                        say(wav);
                    }
                }
            }
            // The room goes on sounding for a moment.
            while on() && Instant::now() < until + Duration::from_millis(250) {
                std::thread::sleep(Duration::from_millis(15));
            }
            if on() {
                ears.talking.store(false, Relaxed);
            }
        });
    }

    /// Only the voice it learned counts from now on, or every voice again.
    pub fn only_me(&self, on: bool) {
        *lock(&self.ears.owner) = on.then(serene_ai::voiceid::prints).flatten();
        // Loaded now, so the first time they talk over it isn't slow.
        if on {
            let who = self.ears.who.clone();
            std::thread::spawn(move || {
                let mut w = lock(&who);
                if w.is_none() {
                    *w = serene_ai::voiceid::Ears::load().ok();
                }
            });
        }
    }

    /// The next three sentences teach it the owner's voice.
    pub fn learn(&self) {
        *lock(&self.ears.learning) = Some(vec![]);
    }

    pub fn stop_learning(&self) {
        *lock(&self.ears.learning) = None;
    }

    /// How loud its own voice is right now, from 0 to 1, or nothing when it isn't talking.
    pub fn talking(&self) -> Option<f32> {
        if !self.ears.talking.load(Relaxed) {
            return None;
        }
        let playing = lock(&self.ears.sounding);
        Some(playing.as_ref().and_then(|(since, l)| l.get((since.elapsed().as_millis() / MOMENT) as usize)).copied().unwrap_or(0.0))
    }

    pub fn hush(&self) {
        if self.ears.talking.swap(false, Relaxed) {
            self.ears.words.fetch_add(1, Relaxed);
            speak::quiet();
        }
    }

    /// The voices for English, Malayalam and Hindi, by their names in [`voices`].
    pub fn voices(&self, chosen: [String; 3]) {
        *lock(&self.ears.chosen) = chosen;
    }

    /// Only these languages are listened for: 1 English, 2 Malayalam, 4 Hindi.
    pub fn languages(&self, mask: u8) {
        self.ears.langs.store(mask, Relaxed);
    }

    /// Counts from the next time the microphone is turned on.
    pub fn speak(&self, tongue: usize) {
        self.ears.tongue.store(tongue, Relaxed);
    }

    /// Hears nothing, for tests.
    #[cfg(test)]
    pub fn silent(ctx: eframe::egui::Context) -> Self {
        Voice { tx: channel().0, ctx, ears: Ears::default(), on: Arc::default(), ctl: running(), turn: 0 }
    }

    /// Turns the microphone on. It stays on until [`Voice::stop`].
    pub fn start(&mut self) {
        self.stop();
        (self.on, self.ctl) = (Arc::new(AtomicBool::new(true)), running());
        self.ears.open.store(true, Relaxed);
        let (turn, tx, ctx) = (self.turn, self.tx.clone(), self.ctx.clone());
        let tell: Tell = Arc::new(move |h| {
            let _ = tx.send(Msg::Voice(turn, h));
            ctx.request_repaint();
        });
        let mut hearing = Hearing::start(&self.ears, &self.ctl, tell.clone());
        let on = self.on.clone();
        let (talking, ears) = (self.ears.talking.clone(), self.ears.clone());
        std::thread::spawn(move || {
            let mut over = Over::default();
            let mut hear = |b: &[i16]| {
                if !talking.load(Relaxed) {
                    if over.seen > 0 {
                        over = Over::default();
                    }
                    return hearing.block(b);
                }
                // Talking over Serene stops it, and what they said so far still counts.
                if over.push(&ears, b) {
                    stop_talking(&ears);
                    for old in std::mem::take(&mut over).recent {
                        hearing.block(&old);
                    }
                }
            };
            if let Err(why) = mic::stream(&|| on.load(Relaxed), &mut hear) {
                tell(Heard::Failed(why));
            }
            // Nobody wants what was still being worked out.
            hearing.give_up();
        });
    }

    pub fn stop(&mut self) {
        self.on.store(false, Relaxed);
        self.ears.open.store(false, Relaxed);
        self.ctl.stop();
        self.turn += 1;
    }
}

/// Turns sound into requests, one after another.
struct Hearing {
    ear: Listener,
    id: u64,
    told: bool,
    /// Which request the names on the screen were read for.
    looked: u64,
    screen: Screen,
    muted: bool,
    /// The loudest lately, and over how many blocks.
    level: (f32, u8),
    /// Blocks in a row with hardly any sound.
    calm: usize,
    blocks: usize,
    clips: Sender<Clip>,
    pieces: Sender<Piece>,
    owner: Arc<Mutex<Option<Vec<Vec<f32>>>>>,
    shared: Arc<Shared>,
    tell: Tell,
}

impl Hearing {
    fn start(ears: &Ears, ctl: &Arc<Control>, tell: Tell) -> Self {
        let (clips, todo) = channel();
        let shared = Arc::new(Shared::default());
        let (pieces, looking) = channel();
        {
            let (ears, shared) = (ears.clone(), shared.clone());
            std::thread::spawn(move || shared.watch(&ears, &looking));
        }
        let tongue = ears.tongue.load(Relaxed);
        if tongue != 1 {
            // Loads while you talk.
            let (ears, ctl) = (ears.clone(), ctl.clone());
            std::thread::spawn(move || {
                let mut e = lock(&ears.careful);
                if e.is_none() {
                    *e = Whisper::careful();
                }
                if let Some(w) = e.as_mut() {
                    let _ = w.ready(&ctl);
                }
            });
        }
        {
            let (ears, ctl, shared, tell) = (ears.clone(), ctl.clone(), shared.clone(), tell.clone());
            std::thread::spawn(move || match tongue {
                0 => understand(&ears, &ctl, &todo, &shared, &*tell),
                1 => in_malayalam(&ears, &ctl, &todo, &shared, &*tell),
                _ => in_any(&ears, &ctl, &todo, &shared, &*tell),
            });
        }
        Hearing { ear: Listener::default(), id: 1, told: false, looked: 0, screen: ears.screen.clone(), muted: false, level: (0.0, 0), calm: 0, blocks: 0, clips, pieces, owner: ears.owner.clone(), shared, tell }
    }

    fn block(&mut self, sound: &[i16]) {
        let ended = self.ear.push(sound) == Ear::Finished;
        self.blocks += 1;
        self.level = (self.level.0.max((loudness(sound) / 5000.0).sqrt().min(1.0)), self.level.1 + 1);
        self.calm = if self.level.0 < 0.15 { self.calm + 1 } else { 0 };
        // Every one of these draws the bar again, so silence gets fewer.
        if self.level.1 >= if self.calm > CALM { 10 } else { 3 } {
            (self.tell)(Heard::Level(self.level.0));
            self.level = (0.0, 0);
        }
        if self.blocks > MUTED && !self.muted && self.ear.silent() {
            self.muted = true;
            (self.tell)(Heard::Muted);
        }
        if !self.ear.spoke() {
            return;
        }
        if self.looked != self.id {
            self.looked = self.id;
            self.screen.look();
        }
        if self.ear.sure() && !self.told {
            self.told = true;
            (self.tell)(Heard::Started);
        }
        let (id, talked, pause, told) = (self.id, self.ear.talked(), self.ear.pause(), self.told);
        // There's more to hear, so what it's working on is out of date. An older
        // request still counts: people say one thing after another.
        if let Some((.., c)) = lock(&self.shared.busy).take_if(|(i, t, _)| *i == id && *t < talked) {
            c.stop();
        }
        // How long to wait depends on the words, if nothing was said since: not at
        // all after a whole command, and longer after “search for”.
        let most = match lock(&self.shared.known).as_ref().filter(|w| (w.id, w.talked) == (id, talked)) {
            Some(w) if whole_command(&w.text) => SHORT_PAUSE,
            Some(w) if unfinished(&w.text) => LONGEST,
            Some(w) if w.sure => KNOWN_PAUSE,
            _ => PAUSE,
        };
        let later = if on_card() { LATER_ON_CARD } else { LATER };
        // They stopped, and a TV goes on.
        let left = self.listen_for_owner();
        if ended || left || pause >= most {
            if told {
                (self.tell)(Heard::Working);
            }
            self.send(talked, true, true);
            self.ear.next();
            (self.id, self.told) = (id + 1, false);
        } else if [EARLY, later].contains(&pause) && self.ear.sound.len() <= EARLY_MOST {
            self.send(talked, pause == later, false);
        }
    }

    /// Sends off the next piece, if a voice was learned. Whether the owner has stopped
    /// while somebody else goes on.
    fn listen_for_owner(&self) -> bool {
        let blocks = self.ear.sound.len() / BLOCK;
        let due = blocks >= focus::WINDOW && (blocks - focus::WINDOW) % focus::HOP == 0;
        let mut all = lock(&self.shared.looks);
        if due && lock(&self.owner).is_some() {
            all.retain(|l| l.0 + 4 > self.id);
            if !all.iter().any(|l| l.0 == self.id) {
                all.push((self.id, 0, vec![]));
            }
            let mine = all.iter_mut().find(|l| l.0 == self.id).unwrap();
            // A slow PC skips some, and never falls behind.
            if mine.1 < mine.2.len() + 4 {
                let at = blocks - focus::WINDOW;
                mine.1 += self.pieces.send((self.id, at, self.ear.sound[at * BLOCK..blocks * BLOCK].to_vec())).is_ok() as usize;
            }
        }
        all.iter().find(|l| l.0 == self.id).is_some_and(|l| focus::left(&l.2))
    }

    fn send(&self, talked: usize, whole: bool, last: bool) {
        let _ = self.clips.send(Clip { id: self.id, sound: self.ear.sound.clone(), talked, whole, last, clear: self.told });
    }

    fn give_up(&self) {
        if let Some((.., c)) = lock(&self.shared.busy).take() {
            c.stop();
        }
    }
}

/// Works out one clip at a time, until the microphone is turned off.
fn understand(ears: &Ears, ctl: &Arc<Control>, todo: &Receiver<Clip>, shared: &Shared, tell: &dyn Fn(Heard)) {
    let mut held = lock(&ears.quick);
    if held.is_none() {
        *held = Whisper::find();
    }
    let Some(quick) = held.as_mut() else { return tell(Heard::Failed("The speech files are missing.".into())) };
    let _ = quick.ready(ctl);
    while let Ok(mut clip) = todo.recv() {
        // Only the newest matters, but every request counts.
        while let (false, Ok(newer)) = (clip.last, todo.try_recv()) {
            clip = newer;
        }
        shared.only_owner(&mut clip);
        let before = lock(&shared.known).take().filter(|w| (w.id, w.talked) == (clip.id, clip.talked));
        let words = match before {
            Some(w) => Ok(Some(w)),
            None => {
                let names = ears.screen.names();
                quick.quick(&clip.sound, &names, ctl).map(|t| {
                    t.map(|text| {
                        let text = heard::mend(&text, &names);
                        Words { id: clip.id, sure: whole_command(&text) || names_an_app(&text), talked: clip.talked, text, also: None }
                    })
                })
            }
        };
        let words = match words {
            // The quick model hears nothing in some soft speech, so this goes on.
            Ok(w) => w,
            Err(Halt::Failed(why)) if clip.last => return tell(Heard::Failed(why)),
            Err(Halt::Failed(_)) => continue,
            Err(_) => return,
        };
        let words = match words {
            Some(w) if clip.whole && !w.sure => {
                tell(Heard::SoFar(w.text.clone()));
                match carefully(ears, ctl, &clip, &w.text, shared) {
                    Some(text) => Some(Words { text, sure: true, ..w }),
                    None => Some(w),
                }
            }
            // Soft speech that the quick one can't make out. Only when somebody
            // surely spoke: from noise, the careful one can make up words.
            None if clip.whole && clip.clear && on_card() => carefully(ears, ctl, &clip, "", shared).map(|text| Words { id: clip.id, text, talked: clip.talked, sure: true, also: None }),
            w => w,
        };
        match words {
            Some(w) if clip.last => {
                if counts(ears, &clip.sound, &w.text, tell) {
                    tell(Heard::Words { text: w.text, clear: clip.clear, also: None })
                }
            }
            None if clip.last && clip.clear => tell(Heard::Missed),
            Some(w) => {
                tell(Heard::SoFar(w.text.clone()));
                *lock(&shared.known) = Some(w);
            }
            None => {}
        }
    }
}

/// The same for Malayalam. One model hears everything, in about 0.1 seconds.
fn in_malayalam(ears: &Ears, ctl: &Control, todo: &Receiver<Clip>, shared: &Shared, tell: &dyn Fn(Heard)) {
    let mut held = lock(&ears.malayalam);
    if held.is_none() {
        match Malayalam::load() {
            Ok(m) => *held = Some(m),
            Err(why) => return tell(Heard::Failed(why)),
        }
    }
    let Some(m) = held.as_mut() else { return };
    while let Ok(mut clip) = todo.recv() {
        while let (false, Ok(newer)) = (clip.last, todo.try_recv()) {
            clip = newer;
        }
        shared.only_owner(&mut clip);
        if matches!(ctl.checkpoint(|| {}), Err(Halt::Stopped)) {
            return;
        }
        // The end of a word can still be missing early in a pause, so only words
        // from later in it are kept for the end.
        let known = lock(&shared.known).take().filter(|w| (w.id, w.talked) == (clip.id, clip.talked) && w.sure);
        let text = match known {
            Some(w) => Some(w.text),
            None => match m.hear(&clip.sound) {
                Ok(t) => t,
                Err(why) if clip.last => return tell(Heard::Failed(why)),
                Err(_) => None,
            },
        };
        match text {
            Some(text) if clip.last => {
                if counts(ears, &clip.sound, &text, tell) {
                    tell(Heard::Words { text, clear: clip.clear, also: None })
                }
            }
            None if clip.last && clip.clear => tell(Heard::Missed),
            Some(text) => {
                tell(Heard::SoFar(text.clone()));
                *lock(&shared.known) = Some(Words { id: clip.id, text, talked: clip.talked, sure: clip.whole, also: None });
            }
            None => {}
        }
    }
}

/// The Indic voices, by their names in the settings.
pub const INDIC: [&str; 2] = ["Indic woman", "Indic man"];

/// How a piece of text is read.
enum Way {
    /// One of Supertonic's voices.
    Tonic(usize),
    /// Indic Tiny TTS, a man's voice or a woman's.
    Indic(Tongue, bool),
    /// A Windows voice, by its name. Empty is the usual one.
    Windows(String),
}

/// The voice chosen for this language, if it's here and can read it. Otherwise the usual
/// one: Supertonic for English and Hindi when it's here, Indic Tiny TTS for Malayalam, and
/// Windows for English without Supertonic.
fn way(chosen: &str, tongue: Option<Tongue>) -> Way {
    let here = &known().0;
    let tonic = !here.is_empty();
    let n = serene_ai::tonic::NAMES.iter().position(|n| *n == chosen);
    let file = |n: usize| here.contains(&n);
    match (tongue, n) {
        (Some(Tongue::Malayalam), _) => Way::Indic(Tongue::Malayalam, chosen == INDIC[1]),
        (_, Some(n)) if file(n) => Way::Tonic(n),
        (Some(Tongue::Hindi), _) if INDIC.contains(&chosen) || !tonic => Way::Indic(Tongue::Hindi, chosen == INDIC[1]),
        (None, _) if !chosen.is_empty() && !INDIC.contains(&chosen) && n.is_none() => Way::Windows(chosen.into()),
        _ if tonic => Way::Tonic(0),
        _ => Way::Windows(String::new()),
    }
}

/// The name of the voice that reads this language: 0 English, 1 Malayalam, 2 Hindi.
pub fn in_use(chosen: &str, language: usize) -> String {
    let tongue = [None, Some(Tongue::Malayalam), Some(Tongue::Hindi)][language.min(2)];
    match way(chosen, tongue) {
        Way::Tonic(n) => serene_ai::tonic::NAMES[n].into(),
        Way::Indic(_, man) => INDIC[man as usize].into(),
        Way::Windows(n) if n.is_empty() => "Windows voice".into(),
        Way::Windows(n) => n,
    }
}

/// A sentence to hear a voice by.
pub const SAMPLES: [&str; 3] = ["Hi, I'm Serene. This is how I sound.", "ഹായ്, ഞാൻ സെറീൻ ആണ്. എന്റെ ശബ്ദം ഇങ്ങനെയാണ്.", "नमस्ते, मैं सेरीन हूँ। मेरी आवाज़ ऐसी है।"];

/// Which Supertonic voices are here, and every voice for English, Malayalam and Hindi.
/// Asking Windows and the disk takes a while, and the settings draw it many times a
/// second, so it's looked up again only every 10 seconds.
fn known() -> std::sync::Arc<(Vec<usize>, [Vec<String>; 3])> {
    static KNOWN: Mutex<Option<(Instant, std::sync::Arc<(Vec<usize>, [Vec<String>; 3])>)>> = Mutex::new(None);
    let mut k = lock(&KNOWN);
    if let Some((_, all)) = k.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(10)) {
        return all.clone();
    }
    let here: Vec<usize> = serene_ai::tonic::folder().map(|f| (0..serene_ai::tonic::VOICES.len()).filter(|n| f.join(serene_ai::tonic::VOICES[*n]).exists()).collect()).unwrap_or_default();
    let all = std::sync::Arc::new((here.clone(), look_up(&here)));
    *k = Some((Instant::now(), all.clone()));
    all
}

/// Every voice that can be chosen for English, Malayalam and Hindi, by name.
pub fn voices() -> [Vec<String>; 3] {
    known().1.clone()
}

fn look_up(here: &[usize]) -> [Vec<String>; 3] {
    let tonic: Vec<String> = here.iter().map(|n| serene_ai::tonic::NAMES[*n].to_string()).collect();
    let indic: Vec<String> = if serene_ai::mouth::folder().is_some() { INDIC.map(String::from).to_vec() } else { vec![] };
    let mut english = tonic.clone();
    english.extend(speak::english_voices());
    let mut hindi = tonic;
    hindi.extend(indic.clone());
    [english, indic, hindi]
}

/// What Serene says stops at once.
fn stop_talking(ears: &Ears) {
    if ears.talking.swap(false, Relaxed) {
        ears.words.fetch_add(1, Relaxed);
        speak::quiet();
    }
}

/// How many milliseconds one bar of the moving wave stands for.
pub const MOMENT: u128 = 60;

/// How loud each moment of this sound is, next to its loudest one.
fn levels_of(wav: &[u8]) -> Vec<f32> {
    let Some(rate) = wav.get(24..28).map(|b| u32::from_le_bytes(b.try_into().unwrap())) else { return vec![] };
    let sound: Vec<i16> = wav.get(44..).unwrap_or_default().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let all: Vec<f32> = sound.chunks((rate as usize * MOMENT as usize / 1000).max(1)).map(loudness).collect();
    let most = all.iter().copied().fold(1.0, f32::max);
    all.into_iter().map(|l| l / most).collect()
}

/// Makes the voiceprint of one of its voices the first time it's heard, from what it plays.
fn know_voice(ears: &Ears, voice: &'static str, wav: &[u8]) {
    let known = lock(&ears.voices).get(voice).cloned();
    if let Some(p) = known {
        *lock(&ears.own) = Some(p);
        return;
    }
    let Some(rate) = wav.get(24..28).map(|b| u32::from_le_bytes(b.try_into().unwrap())) else { return };
    let sound: Vec<i16> = wav.get(44..).unwrap_or_default().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let (ears, sound) = (ears.clone(), to_16k(&sound, rate));
    *lock(&ears.own) = None;
    std::thread::spawn(move || {
        let mut who = lock(&ears.who);
        if who.is_none() {
            *who = serene_ai::voiceid::Ears::load().ok();
        }
        if let Some(p) = who.as_mut().and_then(|w| w.print_of(&sound)) {
            *lock(&ears.own) = Some(p.clone());
            lock(&ears.voices).insert(voice, p);
        }
    });
}

/// Sound at another rate, made 16 000 a second.
fn to_16k(sound: &[i16], rate: u32) -> Vec<i16> {
    let step = rate as f32 / serene_core::listen::RATE as f32;
    (0..(sound.len() as f32 / step) as usize).map(|k| sound[((k as f32 * step) as usize).min(sound.len() - 1)]).collect()
}

/// How many blocks of 20 ms a look at the sound takes, while Serene talks.
const WINDOW: usize = 60;
/// Its own voice comes back at 0.66 or more, alike to what it plays. Under this, somebody
/// talks over it: a learned voice is checked as well, so the bar can be lower then.
const MINE: (f32, f32) = (0.6, 0.45);

/// Whether somebody talks while Serene does. Its own voice comes back through the
/// microphone, so only the owner's voice counts, or without one, much louder sound
/// than its own for a moment.
#[derive(Default)]
struct Over {
    /// The last 1.5 seconds, so what they said is heard from its start.
    recent: std::collections::VecDeque<Vec<i16>>,
    seen: usize,
}

impl Over {
    fn push(&mut self, ears: &Ears, block: &[i16]) -> bool {
        self.seen += 1;
        self.recent.push_back(block.to_vec());
        if self.recent.len() > 75 {
            self.recent.pop_front();
        }
        // A look every 0.2 seconds at the last moment of sound.
        if self.seen < WINDOW || self.seen % 10 != 0 {
            return false;
        }
        let Some(own) = lock(&ears.own).clone() else { return false };
        let sound: Vec<i16> = self.recent.iter().rev().take(WINDOW).collect::<Vec<_>>().into_iter().rev().flatten().copied().collect();
        let mut who = lock(&ears.who);
        let Some(print) = who.as_mut().and_then(|w| w.print_of(&sound)) else { return false };
        drop(who);
        // Its own voice comes back at 0.66 or more. Somebody over it brings that down.
        let mine = serene_ai::voiceid::alike(&own, &print);
        match lock(&ears.owner).as_ref() {
            Some(o) => {
                let theirs = serene_ai::voiceid::closest(o, &print);
                mine < MINE.0 && theirs >= 0.25 && theirs > mine
            }
            None => mine < MINE.1,
        }
    }
}

/// A TV or a talk in the room goes on for a while.
const OTHERS_TALK: Duration = Duration::from_secs(15);

/// A test never writes over the voice that was learned on this PC.
fn keep_voice(bank: &[Vec<f32>]) {
    if !cfg!(test) {
        let _ = serene_ai::voiceid::keep(bank);
    }
}

/// Whether these words count: they're the owner's, or nobody's voice was learned.
/// While it learns, they're one of the sentences for that, and don't count.
fn counts(ears: &Ears, sound: &[i16], text: &str, tell: &dyn Fn(Heard)) -> bool {
    use serene_ai::voiceid::{self, Ears as Who};
    let learning = lock(&ears.learning).is_some();
    if !learning && lock(&ears.owner).is_none() {
        return true;
    }
    let mut who = lock(&ears.who);
    if who.is_none() {
        *who = Who::load().ok();
    }
    // A missing model must never make Serene deaf.
    let Some(print) = who.as_mut().and_then(|w| w.print_of(sound)) else {
        if learning {
            tell(Heard::TooShort(text.into()));
            return false;
        }
        let Some(print) = who.as_mut().and_then(|w| w.print_of_part(sound)) else { return true };
        let like = lock(&ears.owner).as_ref().map_or(1.0, |o| voiceid::closest(o, &print));
        let lately = lock(&ears.others).is_some_and(|t| t.elapsed() < OTHERS_TALK);
        if voiceid::short_stranger(like, voiceid::voiced(sound), lately) {
            crate::history::note(&format!("  voice {like:.2}, short: “{}”", text.chars().take(60).collect::<String>()));
            *lock(&ears.others) = Some(Instant::now());
            tell(Heard::Stranger(text.into()));
            return false;
        }
        return true;
    };
    if learning {
        let mut l = lock(&ears.learning);
        let Some(all) = l.as_mut() else { return false };
        all.push(print);
        let n = all.len();
        if n == voiceid::LINES.len() {
            // Each sentence, and their average.
            let mut bank = all.clone();
            bank.push(voiceid::average(all));
            keep_voice(&bank);
            *lock(&ears.owner) = Some(bank);
            *l = None;
        }
        tell(Heard::Learned(n, text.into()));
        return false;
    }
    drop(who);
    let mut owner = lock(&ears.owner);
    let same = owner.as_ref().map_or(1.0, |o| voiceid::closest(o, &print));
    // So the bar can be set from real numbers.
    crate::history::note(&format!("  voice {same:.2}: “{}”", text.chars().take(60).collect::<String>()));
    if same < voiceid::SAME {
        *lock(&ears.others) = Some(Instant::now());
        tell(Heard::Stranger(text.into()));
        return false;
    }
    if same >= voiceid::SURE {
        if let Some(bank) = owner.as_mut() {
            voiceid::add(bank, print);
            keep_voice(bank);
        }
    }
    true
}

/// What one model made of it, and how sure it is.
type Guess = Option<(String, f32)>;

/// How requests in Hindi end.
const VERBS: &[&str] = &[
    "करो", "करना", "कर", "करें", "करिए", "कीजिए", "दो", "दे", "दीजिए", "लो", "है", "हैं", "हूँ", "हूं", "था", "थी", "थे", "भेजो", "भेज", "खोलो", "बताओ", "दिखाओ", "चलाओ", "लगाओ", "बजाओ", "जाओ", "रोको", "लिखो", "ढूंढो", "सुनाओ", "हटाओ", "पढ़ो",
    "देखो", "बोलो", "होगा", "रहा", "रही", "गया", "गई", "चाहिए",
];

#[derive(Debug, PartialEq)]
enum Said {
    English,
    Malayalam(String),
    Hindi(String),
    Nothing,
}

/// Which language it was. English sounds the same to all models, so if the English one
/// heard what another one heard, it's English. On 33 recordings, Malayalam came to 0.62
/// at most and English to 0.72 at least. Between the others, the surer one is right, and
/// people mostly go on in the language they spoke last.
fn which(malayalam: Guess, hindi: Guess, english: Option<&str>, last_hindi: bool) -> Said {
    let same = |g: &Guess| g.as_ref().zip(english).map_or(0.0, |((t, _), e)| serene_core::spoken::same_sounds(t, e));
    // The English model can write Hindi down by its sound: “gana band karo”. But Hindi
    // ends in a verb, and English spoken to the Hindi model doesn't.
    let verb = |t: &str| t.trim_end_matches(['।', '?', '.', '!', ' ']).rsplit(' ').next().is_some_and(|w| VERBS.contains(&w));
    let ends = hindi.as_ref().is_some_and(|(t, sure)| *sure >= 0.7 && t.contains(' ') && verb(t));
    // “എനിക്ക് വേണ്ടത്” became “any event” once.
    let theirs = |g: &Guess| g.as_ref().is_some_and(|(t, sure)| *sure >= 0.6 && serene_core::spoken::not_english(t));
    let (ours, his) = (theirs(&malayalam), theirs(&hindi));
    // “കാൻ യു ഓപ്പൺ…” is “can you open…”, and one of these words in the other language
    // can be a slip of that model.
    let small = |g: &Guess| g.as_ref().map_or(0, |(t, _)| serene_core::spoken::english_words(t));
    let (a, b) = (small(&malayalam), small(&hindi));
    let his = his && a < 2;
    let alike = same(&malayalam).max(same(&hindi));
    let long = malayalam.as_ref().is_some_and(|(t, _)| t.split_whitespace().count() > 2);
    let sounds = alike >= 0.68 || alike >= 0.45 && a + b > 0 || alike >= 0.55 && long && !ours;
    if !ours && !(ends && a < 2) && (!his && sounds || a >= 2 || b >= 3 && !his) {
        return Said::English;
    }
    match (malayalam, hindi) {
        (Some((m, a)), Some((h, b))) => {
            let (a, b) = if last_hindi { (a, b + 0.12) } else { (a + 0.12, b) };
            // Real words of the language say more than how sure a model feels.
            let (a, b) = match (ours, his) {
                (true, false) => (a + 0.1, b),
                (false, true) => (a, b + 0.1),
                _ => (a, b),
            };
            if a >= b { Said::Malayalam(m) } else { Said::Hindi(h) }
        }
        (Some((m, _)), None) => Said::Malayalam(m),
        // The Hindi one makes a word of a cough now and then.
        (None, Some((h, _))) if h.split_whitespace().count() > 1 => Said::Hindi(h),
        _ => Said::Nothing,
    }
}

/// English, Malayalam and Hindi, also mixed. All three models listen at the same time,
/// which takes about 0.15 seconds.
fn in_any(ears: &Ears, ctl: &Arc<Control>, todo: &Receiver<Clip>, shared: &Shared, tell: &dyn Fn(Heard)) {
    let (mut a, mut b, mut c) = (lock(&ears.malayalam), lock(&ears.hindi), lock(&ears.quick));
    if a.is_none() || b.is_none() {
        let hindi = std::thread::spawn(Malayalam::hindi);
        match (Malayalam::load(), hindi.join().unwrap_or_else(|_| Err("I couldn’t start Hindi speech.".into()))) {
            (Ok(m), Ok(h)) => (*a, *b) = (Some(m), Some(h)),
            (Err(why), _) | (_, Err(why)) => return tell(Heard::Failed(why)),
        }
    }
    // Without the English files, English comes out in Malayalam letters.
    if c.is_none() {
        *c = Whisper::find();
    }
    if let Some(w) = c.as_mut() {
        let _ = w.ready(ctl);
    }
    let (Some(m), Some(h)) = (a.as_mut(), b.as_mut()) else { return };
    // A language nobody speaks here is never guessed, and costs no time.
    let mask = match ears.langs.load(Relaxed) {
        0 => 7,
        m => m,
    };
    let (en_on, ml_on, hi_on) = (mask & 1 != 0, mask & 2 != 0, mask & 4 != 0);
    while let Ok(mut clip) = todo.recv() {
        while let (false, Ok(newer)) = (clip.last, todo.try_recv()) {
            clip = newer;
        }
        shared.only_owner(&mut clip);
        if matches!(ctl.checkpoint(|| {}), Err(Halt::Stopped)) {
            return;
        }
        let known = lock(&shared.known).take().filter(|w| (w.id, w.talked) == (clip.id, clip.talked) && w.sure);
        let text = match known {
            Some(w) => Some((w.text, true, w.also)),
            None => {
                let names = ears.screen.names();
                let (sound, quick) = (&clip.sound, c.as_mut());
                let (ml, hi, en) = std::thread::scope(|s| {
                    let ml = s.spawn(|| ml_on.then(|| m.judge(sound)));
                    let hi = s.spawn(|| hi_on.then(|| h.judge(sound)));
                    let en = quick.filter(|_| en_on).and_then(|q| q.quick(sound, &names, ctl).ok().flatten());
                    (ml.join().ok().flatten(), hi.join().ok().flatten(), en)
                });
                if let (Some(Err(why)), true) = (&ml, clip.last) {
                    return tell(Heard::Failed(why.clone()));
                }
                let guess = |g: Option<Result<Guess, String>>| g.and_then(Result::ok).flatten();
                let (ml, hi) = (guess(ml), guess(hi));
                let mut said = which(ml.clone(), hi.clone(), en.as_deref(), ears.last_hindi.load(Relaxed));
                if said == Said::English && !en_on {
                    said = match (&ml, &hi) {
                        (Some((m, _)), _) => Said::Malayalam(m.clone()),
                        (None, Some((h, _))) => Said::Hindi(h.clone()),
                        _ => Said::Nothing,
                    };
                }
                // Names come out right in one of them more often than in both: a town in Kerala
                // in Malayalam, a brand in English.
                let theirs = ml.as_ref().or(hi.as_ref()).filter(|(_, sure)| *sure >= 0.5).map(|(t, _)| t.clone());
                let ours = en.clone().filter(|_| en_on);
                match said {
                    Said::Nothing => None,
                    Said::Malayalam(t) => {
                        ears.last_hindi.store(false, Relaxed);
                        Some((t, clip.whole, ours))
                    }
                    Said::Hindi(t) => {
                        ears.last_hindi.store(true, Relaxed);
                        Some((t, clip.whole, ours))
                    }
                    Said::English => {
                        let quick = heard::mend(&en.unwrap_or_default(), &names);
                        if whole_command(&quick) || names_an_app(&quick) {
                            Some((quick, true, theirs))
                        } else if clip.whole {
                            tell(Heard::SoFar(quick.clone()));
                            Some((carefully(ears, ctl, &clip, &quick, shared).unwrap_or(quick), true, theirs))
                        } else {
                            Some((quick, false, theirs))
                        }
                    }
                }
            }
        };
        match text {
            Some((text, _, also)) if clip.last => {
                if counts(ears, &clip.sound, &text, tell) {
                    tell(Heard::Words { text, clear: clip.clear, also })
                }
            }
            None if clip.last && clip.clear => tell(Heard::Missed),
            Some((text, sure, also)) => {
                tell(Heard::SoFar(text.clone()));
                *lock(&shared.known) = Some(Words { id: clip.id, text, talked: clip.talked, sure, also });
            }
            None => {}
        }
    }
}

/// `None` if there's no careful model, it heard nothing, or there was more to hear.
fn carefully(ears: &Ears, ctl: &Arc<Control>, clip: &Clip, so_far: &str, shared: &Shared) -> Option<String> {
    let mut held = lock(&ears.careful);
    // It gives its memory back when nobody has needed it for a while.
    if held.is_none() {
        *held = Whisper::careful();
    }
    let w = held.as_mut()?;
    let job = running();
    *lock(&shared.busy) = Some((clip.id, clip.talked, job.clone()));
    // Turned off just before this started.
    if matches!(ctl.checkpoint(|| {}), Err(Halt::Stopped)) {
        job.stop();
    }
    let names = ears.screen.names();
    let words = w.plain(&clip.sound, &heard::near(so_far, &names, 6), &job);
    *lock(&shared.busy) = None;
    words.ok().flatten().map(|t| heard::mend(&t, &names))
}

#[cfg(test)]
mod tests {
    use super::*;


    /// What the three models really made of recordings.
    #[test]
    fn tells_the_languages_apart() {
        let g = |t: &str, s: f32| Some((t.to_string(), s));
        for (ml, hi, en) in [
            (g("സെർച്ച് ഫോർ ചിക്കൻ ബിരിയാണി റെസിപ്പി", 1.0), g("सच फॉर जेके मीडिया ने रेसिपी", 0.84), "search for chicken biryani recipe"),
            (g("ഓപ്പൺ നോട്ട് പാഡ്", 0.9), g("ओपन नोट पैर", 0.89), "Open Notepad"),
            (g("സെർച്ച് സെർച്ച് ഫോർ ദി വെതർ ഇൻ മുമ്പായിട്ട് മാറും", 0.92), g("सच फॉर द वेदर इन मुंबई तुमारो", 0.96), "Search for the weather in Mumbai tomorrow"),
            (g("ലുക്ക്ഔട്ട് ദി ട്രെയിൻ ടൈംസ് ഇൻ ചെന്നൈ", 0.91), g("लुक अप द ट्रेन टाइम्स इन चेन्नई।", 0.92), "Look up the train times in Chennai"),
        ] {
            assert_eq!(which(ml, hi, Some(en), true), Said::English, "{en}");
        }
        for (ml, a, hi, b, en) in [
            ("പാട്ട് നിർത്തും", 0.91, "वाटर मर्दू", 0.54, "for to know"),
            ("ക്രോം ഓപ്പൺ ചെയ്യും", 0.83, "क्रोम चाहिए", 0.64, "Chroma protein"),
            ("വാട്സാപ്പിലും അമ്മയുടെ ചാറ്റ് ഓപ്പണും ചെയ്യും", 0.80, "व्हाट्सएप पर मेरा चार्ट अपना चाहिए।", 0.84, "WhatsApp will be on the web, chat open and see you"),
        ] {
            assert_eq!(which(g(ml, a), g(hi, b), Some(en), false), Said::Malayalam(ml.into()));
        }
        assert_eq!(which(g("ഗാന", 0.5), g("गाना बंद करो", 0.9), Some("Gana band karo"), false), Said::Hindi("गाना बंद करो".into()));
        assert_eq!(which(g("എനിക്ക് വേണ്ടത് ഫോർഡ് മസ്താങ് ജിടി", 0.85), g("एनी वेन्ट द फोर्ड मस्टैंग जीटी", 0.8), Some("Any event, the Ford Mustang GT"), true), Said::Malayalam("എനിക്ക് വേണ്ടത് ഫോർഡ് മസ്താങ് ജിടി".into()));
        // English that was taken for Malayalam: “can you open Flipkart for me”.
        assert_eq!(which(g("ഓൺ ഫ്ലിപ്കാർട്ട് കാൻ യു ഓപ്പൺ ഫ്ലിപ്കാർട്ട് ഫോമിങ്ങ്?", 0.8), g("ऑन फ्लिपकार्ट कैन यू ओपन फ्लिपकार्ट फॉर मी", 0.85), Some("On flip card, can you open a flip cart for me?"), false), Said::English);
        assert_eq!(which(g("വാട്ട് ഈസ് ഓൺ ദിസ് പേജ്", 0.8), g("ये क्या है", 0.6), Some("What is on this page"), true), Said::English);
        // A cough.
        assert_eq!(which(None, g("एक", 0.95), Some("taking"), true), Said::Nothing);
    }

    /// Can be heard: `cargo test -p serene-app talks_and_stops -- --ignored`
    #[test]
    #[ignore = "makes sound"]
    fn talks_and_stops() {
        let v = Voice::silent(Default::default());
        let busy = || v.ears.talking.load(Relaxed);
        for text in ["ശരി, കേൾക്കാം.", "ठीक है, सुनाई देता है।", "Okay, you can hear me."] {
            let began = Instant::now();
            v.aloud(text);
            assert!(busy());
            while busy() {
                assert!(began.elapsed() < Duration::from_secs(12), "{text} never ended");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(began.elapsed() > Duration::from_millis(900), "{text} made no sound");
        }
        // Esc or the next request ends it at once.
        v.aloud("This is a long sentence that nobody wants to hear to its end, so it stops early.");
        std::thread::sleep(Duration::from_millis(900));
        v.hush();
        assert!(!busy());
        std::thread::sleep(Duration::from_millis(500));
        assert!(!busy(), "it started again");
    }

    /// Learns a voice from three recordings, and then lets that voice through and no other.
    /// `SERENE_LEARN=a;b;c SERENE_CLIPS=d;e cargo test -p serene-app knows_the_owner -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the voice model and recordings"]
    fn knows_the_owner() {
        let read = |f: &str| -> Vec<i16> { std::fs::read(f).expect(f)[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect() };
        let ears = Ears::default();
        *lock(&ears.learning) = Some(vec![]);
        let learned = Mutex::new(0);
        let tell = |h: Heard| if let Heard::Learned(n, _) = h { *learned.lock().unwrap() = n };
        for f in std::env::var("SERENE_LEARN").unwrap().split(';') {
            assert!(!counts(&ears, &read(f), "words", &tell), "learning words are never a request");
        }
        assert_eq!(*learned.lock().unwrap(), 3);
        assert!(lock(&ears.owner).is_some() && lock(&ears.learning).is_none());
        for f in std::env::var("SERENE_CLIPS").unwrap().split(';') {
            let p = lock(&ears.who).as_mut().and_then(|w| w.print_of(&read(f)));
            let score = p.map(|p| serene_ai::voiceid::closest(lock(&ears.owner).as_ref().unwrap(), &p));
            println!("{} {score:?} {}", if counts(&ears, &read(f), "words", &|_| {}) { "heard  " } else { "ignored" }, f.rsplit(['/', '\\']).next().unwrap());
        }
    }

    /// Its own voice alone never stops it, and the owner talking over it does, with a
    /// learned voice and without one.
    /// `SERENE_LEARN=a;b;c SERENE_CLIPS=d;e SERENE_ECHO=f;g cargo test -p serene-app --release stops_when_talked_over -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the voice model and recordings"]
    fn stops_when_talked_over() {
        use serene_core::listen::RATE;
        let read = |f: &str| -> Vec<i16> {
            let b = std::fs::read(f).expect(f);
            let rate = u32::from_le_bytes(b[24..28].try_into().unwrap());
            to_16k(&b[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>(), rate)
        };
        let env = |k: &str| std::env::var(k).unwrap().split(';').map(String::from).collect::<Vec<_>>();
        let (learn, clips, echoes) = (env("SERENE_LEARN"), env("SERENE_CLIPS"), env("SERENE_ECHO"));
        let ears = Ears::default();
        *lock(&ears.learning) = Some(vec![]);
        for f in &learn {
            counts(&ears, &read(f), "words", &|_| {});
        }
        let owner = lock(&ears.owner).clone();
        assert!(owner.is_some());
        let stops = |ears: &Ears, sound: &[i16]| {
            let mut over = Over::default();
            sound.chunks_exact(BLOCK).position(|b| over.push(ears, b)).map(|n| n as f32 * 0.02)
        };
        let (mut wrong, mut missed) = (0, 0);
        for learned in [true, false] {
            *lock(&ears.owner) = if learned { owner.clone() } else { None };
            for e in &echoes {
                let made = read(e);
                *lock(&ears.own) = lock(&ears.who).as_mut().and_then(|w| w.print_of(&made));
                // Through the room: quieter than it was made.
                let echo: Vec<i16> = made.iter().cycle().take(RATE as usize * 6).map(|s| s / 3).collect();
                let alone = stops(&ears, &echo);
                wrong += alone.is_some() as usize;
                let name = |f: &str| f.rsplit(['/', '\\']).next().unwrap().to_string();
                let mut said = format!("{:8} {:16} alone {alone:?}, talked over at 1.0 s:", if learned { "learned" } else { "no voice" }, name(e));
                // How loud its voice comes back next to theirs: 1 is as loud.
                let echo_to_them: f32 = std::env::var("SERENE_ECHO_LEVEL").ok().and_then(|l| l.parse().ok()).unwrap_or(0.5);
                let level = |s: &[i16]| { let mut l: Vec<f32> = s.chunks_exact(BLOCK).map(loudness).filter(|l| *l > 50.0).collect(); l.sort_by(f32::total_cmp); l.get(l.len() / 2).copied().unwrap_or(1.0) };
                for c in &clips {
                    let theirs = read(c);
                    let k = echo_to_them * level(&theirs) / level(&echo);
                    let mut mixed: Vec<i16> = echo.iter().map(|s| (*s as f32 * k) as i16).collect();
                    for (i, s) in theirs.into_iter().enumerate() {
                        if let Some(m) = mixed.get_mut(RATE as usize + i) {
                            *m = m.saturating_add(s);
                        }
                    }
                    let at = stops(&ears, &mixed);
                    missed += at.is_none() as usize;
                    said += &format!(" {}", at.map_or("missed".into(), |t| format!("{t:.1}")));
                }
                println!("{said}");
            }
        }
        println!("{missed} missed of {}", 2 * echoes.len() * clips.len());
        assert_eq!(wrong, 0, "its own voice stopped it");
    }

    /// How long finding the voices takes, the first time and after.
    #[test]
    #[ignore = "asks Windows"]
    fn finds_voices_quickly() {
        for _ in 0..2 {
            let t = Instant::now();
            let v = voices();
            println!("{:?} for {} voices", t.elapsed(), v.iter().map(Vec::len).sum::<usize>());
        }
        let t = Instant::now();
        let _ = speak::english_voices();
        println!("Windows alone: {:?}", t.elapsed());
        let t = Instant::now();
        let _ = serene_ai::mouth::folder();
        println!("Indic folder: {:?}", t.elapsed());
    }

    /// A sample of every voice in every language it reads, to choose from.
    /// `SERENE_OUT=folder cargo test -p serene-app --release samples_every_voice -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the voices"]
    fn samples_every_voice() {
        let folder = std::path::PathBuf::from(std::env::var("SERENE_OUT").expect("SERENE_OUT"));
        let lines = [
            "Hi, I'm Serene. I opened YouTube for you, and your new message is from Maya.",
            "ഹായ്, ഞാൻ സെറീൻ ആണ്. യൂട്യൂബ് തുറന്നു, മായയുടെ പുതിയ മെസ്സേജ് ഉണ്ട്.",
            "नमस्ते, मैं सेरीन हूँ। मैंने यूट्यूब खोल दिया, और माया का नया मैसेज आया है।",
        ];
        let (mut tonic, mut mouth) = (Tonic::load().ok(), Mouth::load().ok());
        for (lang, (name, all)) in ["English", "Malayalam", "Hindi"].iter().zip(voices()).enumerate() {
            let text = lines[lang];
            let tongue = tongue_of(text);
            for v in all {
                let wav = match way(&v, tongue) {
                    Way::Tonic(n) => {
                        let t = tonic.as_mut().unwrap();
                        let s: Vec<i16> = serene_ai::tonic::pieces(text).iter().flat_map(|p| t.say(p, tongue == Some(Tongue::Hindi), n).unwrap()).collect();
                        wav_at(&s, t.rate)
                    }
                    Way::Indic(tg, man) => wav(&pieces(text, tg).iter().flat_map(|p| mouth.as_mut().unwrap().say(p, tg, man).unwrap()).collect::<Vec<_>>()),
                    Way::Windows(n) => speak::english_as(text, false, &n).unwrap(),
                };
                std::fs::write(folder.join(format!("{lang} {name} - {v}.wav")), wav).unwrap();
                println!("{name}: {v}");
            }
        }
    }

    #[test]
    fn the_wave_follows_its_own_voice() {
        // Quiet, loud and quiet again, each for as long as two bars.
        let part = |v: i16| std::iter::repeat_n([v, -v], 24_000 * 120 / 1000 / 2).flatten();
        let sound: Vec<i16> = part(0).chain(part(9000)).chain(part(3000)).collect();
        let l = levels_of(&wav_at(&sound, 24_000));
        assert_eq!(l.len(), 6);
        assert!(l[0] == 0.0 && l[2] > 0.99 && (l[4] - 1.0 / 3.0).abs() < 0.01, "{l:?}");
        let v = Voice::silent(eframe::egui::Context::default());
        assert_eq!(v.talking(), None);
        v.ears.talking.store(true, Relaxed);
        assert_eq!(v.talking(), Some(0.0), "still making the sound");
        *lock(&v.ears.sounding) = Some((Instant::now() - Duration::from_millis(150), l));
        assert!(v.talking().unwrap() > 0.99);
        v.ears.talking.store(false, Relaxed);
        assert_eq!(v.talking(), None);
    }

    #[test]
    fn keeps_the_name_of_a_chat() {
        let all = ["Karla see you tomorrow at the station then 10:32 Delivered", "Send", "Send", "me@example.com", "Anand\nok"];
        assert_eq!(short_names(all.iter().map(|t| t.to_string())), ["Karla see you tomorrow", "Send", "Anand"]);
    }

    /// The owner and a TV: what's heard without the focus on one voice and with it.
    /// `SERENE_LEARN=a;b;c SERENE_CLIPS=d;e SERENE_ECHO=f;g SERENE_FOCUS=0 or 1 cargo test -p serene-app --release hears_only -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the speech models and recordings"]
    fn hears_only_the_owner() {
        let read = |f: &str| -> Vec<i16> { std::fs::read(f).expect(f)[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect() };
        let env = |k: &str| std::env::var(k).unwrap().split(';').map(read).collect::<Vec<_>>();
        let (learn, clips, tv) = (env("SERENE_LEARN"), env("SERENE_CLIPS"), env("SERENE_ECHO"));
        let ears = Ears::default();
        *lock(&ears.learning) = Some(vec![]);
        learn.iter().for_each(|s| { counts(&ears, s, "words", &|_| {}); });
        if std::env::var("SERENE_FOCUS").as_deref() == Ok("0") {
            *lock(&ears.owner) = None;
        }
        let level = |s: &[i16]| { let mut l: Vec<f32> = s.chunks_exact(BLOCK).map(loudness).filter(|l| *l > 60.0).collect(); l.sort_by(f32::total_cmp); l.get(l.len() * 3 / 4).copied().unwrap_or(1.0) };
        // A TV that never stops for a breath, or one that does.
        let mut show: Vec<i16> = tv.concat();
        if std::env::var("SERENE_PAUSES").is_err() {
            let floor = level(&show) / 6.0;
            show = show.chunks_exact(BLOCK).filter(|b| loudness(b) > floor).flatten().copied().collect();
        }
        for (name, before, after) in [("alone", 0, 0), ("TV goes on after", 0, 5), ("TV before and after", 3, 4)] {
            for clip in &clips {
                // Not even a breath between the TV and the owner.
                let tight = std::env::var("SERENE_TIGHT").is_ok();
                let loud = |b: &[i16]| loudness(b) > level(clip) / 5.0;
                let (a, z) = if tight { (clip.chunks_exact(BLOCK).position(loud).unwrap() * BLOCK, (clip.chunks_exact(BLOCK).rposition(loud).unwrap() + 1) * BLOCK) } else { (0, clip.len()) };
                let clip = &clip[a..z].to_vec();
                let breath = if tight { 0 } else { 3200 };
                let k = 0.8 * level(clip) / level(&show);
                let part = |from: usize, secs: usize| show.iter().cycle().skip(from).take(secs * 16_000).map(|s| (*s as f32 * k) as i16).collect::<Vec<_>>();
                let sound = [vec![0; 8000], part(0, before), vec![0; breath], clip.clone(), vec![0; if after > 0 { breath } else { 0 }], part(40_000, after)].concat();
                let ended = (8000 + before * 16_000 + breath + clip.len()) as f32 / 16_000.0;
                let began = Arc::new(Mutex::new(Instant::now()));
                let tell: Tell = {
                    let began = began.clone();
                    Arc::new(move |h| match h {
                        Heard::Words { text, .. } => println!("{name:20} {:+.1} s  {text}", lock(&began).elapsed().as_secs_f32() - ended),
                        Heard::Stranger(t) => println!("{name:20} somebody else ({} words)", t.split(' ').count()),
                        _ => {}
                    })
                };
                let ctl = running();
                let mut hearing = Hearing::start(&ears, &ctl, tell);
                std::thread::sleep(Duration::from_millis(if name == "alone" { 5000 } else { 400 }));
                let mut next = Instant::now();
                *lock(&began) = next;
                for b in sound.iter().chain(&[0i16; 24_000]).copied().collect::<Vec<_>>().chunks_exact(BLOCK) {
                    hearing.block(b);
                    next += Duration::from_millis(20);
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
                std::thread::sleep(Duration::from_millis(600));
                ctl.stop();
            }
        }
    }

    /// Plays recordings to it as one open microphone would, at normal speed:
    /// `SERENE_CLIPS=a.wav;b.wav cargo test -p serene-app plays -- --ignored --nocapture`
    /// A number is that many milliseconds of quiet.
    #[test]
    #[ignore = "needs the speech models and recordings"]
    fn plays_recordings() {
        let began = Instant::now();
        let heard: Arc<Mutex<Vec<String>>> = Arc::default();
        // When the last word ended, to see how long the answer took.
        let spoke = Arc::new(Mutex::new(began));
        let tell: Tell = {
            let (heard, spoke) = (heard.clone(), spoke.clone());
            Arc::new(move |h| {
                if !matches!(h, Heard::Level(_)) {
                    println!("{:>6} ms  {h:?}", began.elapsed().as_millis());
                    if let Heard::Words { text, .. } = &h {
                        println!("LAG {:>5} {text}", lock(&spoke).elapsed().as_millis());
                    }
                    lock(&heard).push(format!("{h:?}"));
                }
            })
        };
        let (ears, ctl) = (Ears::default(), running());
        ears.tongue.store(std::env::var("SERENE_TONGUE").ok().and_then(|t| t.parse().ok()).unwrap_or(0), Relaxed);
        let mut hearing = Hearing::start(&ears, &ctl, tell);
        // The graphics card needs a few seconds. SERENE_WAIT=1 shows how it goes meanwhile.
        let wait = std::env::var("SERENE_WAIT").ok().and_then(|w| w.parse().ok()).unwrap_or(15);
        std::thread::sleep(Duration::from_secs(wait));
        let mut next = Instant::now();
        let mut play = |sound: &[i16]| {
            for b in sound.chunks_exact(320) {
                hearing.block(b);
                if hearing.ear.spoke() && hearing.ear.pause() == 0 {
                    *lock(&spoke) = Instant::now();
                }
                next += Duration::from_millis(20);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        };
        for part in std::env::var("SERENE_CLIPS").expect("SERENE_CLIPS").split(';') {
            if let Ok(ms) = part.parse::<usize>() {
                play(&vec![0; ms * 16]);
                continue;
            }
            println!("{:>6} ms  -- {part}", began.elapsed().as_millis());
            let file = std::fs::read(part).expect(part);
            let at = file.windows(4).position(|w| w == b"data").unwrap() + 8;
            play(&file[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>());
        }
        play(&vec![0; 48_000]);
        ctl.stop();
        assert!(lock(&heard).iter().any(|h| h.starts_with("Words")));
    }
}
