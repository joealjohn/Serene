//! Lets a model choose the next step. It can only pick from [`Command`], and
//! every step goes through the same checks and questions as a typed one.
use crate::command::{Chord, Command, Key};
use crate::control::{Control, Halt};
use crate::pick::{into_box, nth, numbered, shares_a_word, the_box};
use crate::review::{review, AskMode, Question};
use crate::run::{finish, Desktop, Event, Found, Rect, Runner, Timing, Window, SWITCHED};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// “button”, “link” and so on.
    pub kind: &'static str,
    pub found: Found,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub app: String,
    pub title: String,
    pub items: Vec<Item>,
    /// Where the web page is, in a browser. Everything else there is toolbar.
    pub page: Option<Rect>,
    /// Words that can only be read, and where they are.
    pub texts: Vec<(String, Rect)>,
    pub icons: Vec<Icon>,
}

/// Something to click that doesn't say what it is.
#[derive(Clone, Debug, Default)]
pub struct Icon {
    /// What it's known by: what its app calls it, or what it looks like.
    pub key: String,
    /// A name that's a good guess, or nothing.
    pub name: String,
    pub rect: Rect,
}

impl View {
    pub fn on_page(&self, i: &Item) -> bool {
        let r = i.found.rect;
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        self.page.is_none_or(|p| x >= p.x && y >= p.y && x < p.x + p.w && y < p.y + p.h)
    }
}

pub struct Picture {
    pub png: Vec<u8>,
    /// Where it was on the screen.
    pub area: Rect,
}

pub struct Turn<'a> {
    pub request: &'a str,
    pub view: &'a View,
    /// What has been done so far, in plain words.
    pub done: &'a [String],
    /// The titles of the open windows.
    pub windows: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    Do(Command),
    /// Look at the window and answer this.
    Look(String),
    Finish(String),
}

pub trait Brain {
    /// The request in English, if it's in another language. `None` if it is English
    /// already, or if this AI needs no help with it.
    fn english(&mut self, _request: &str, _ctl: &Control) -> Option<String> {
        None
    }
    fn next(&mut self, turn: &Turn, ctl: &Control) -> Result<Move, Halt>;
    /// `None` when the answer isn't in the picture.
    fn look(&mut self, question: &str, picture: &Picture, ctl: &Control) -> Result<Option<String>, Halt>;
    /// How the last request went, so “open it” can be understood next time.
    fn remember(&mut self, _request: &str, _result: &str) {}
    /// Where something is in the picture, from 0 to 1 each way.
    fn locate(&mut self, what: &str, picture: &Picture, ctl: &Control) -> Result<Option<(f32, f32)>, Halt>;
}

const MAX_TURNS: usize = 10;
const MAX_MISSES: usize = 2;

fn words(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A key that got stuck, or a hand on the keyboard.
pub fn unclear(request: &str) -> bool {
    let (mut run, mut most, mut last) = (0, 0, ' ');
    for c in request.to_lowercase().chars() {
        run = if c == last { run + 1 } else { 1 };
        last = c;
        if c.is_alphabetic() {
            most = most.max(run);
        }
    }
    let w = words(request);
    w.is_empty() || most >= 8 || (w.len() == 1 && most >= 4)
}

/// Did the person ask for something to be closed? Only then the AI may.
pub fn wants_closing(request: &str) -> bool {
    let close: Vec<String> = ["ക്ലോസ്", "അടയ്ക്ക്", "അടയ്ക്കൂ", "അടയ്ക്കുക", "അടച്ചേക്ക്", "क्लोज", "बंद", "बन्द"].iter().map(|w| w.to_string()).collect();
    words(request).iter().any(|w| ["close", "quit", "exit", "shut", "kill"].contains(&w.as_str())) || request.split_whitespace().any(|w| close.iter().any(|c| w.starts_with(c.as_str())))
}

/// Did the person ask for something to be typed? If not, nothing may be.
pub fn wants_typing(request: &str) -> bool {
    let w = words(request);
    let question = w.first().is_some_and(|f| ["what", "where", "why", "who", "when", "which", "how", "is", "are", "does"].contains(&f.as_str()));
    let asks = ["write", "type", "enter", "reply", "respond", "fill", "put", "draft", "compose", "note", "message", "search", "find", "look", "insert", "email", "text", "tell"];
    !question && (w.iter().any(|w| asks.contains(&w.as_str())) || w.first().is_some_and(|f| f == "say" || f == "add"))
}

/// Some keys send, delete or change things. Did the person ask for that?
pub fn wants_key(request: &str, c: &Chord) -> bool {
    let w = words(request);
    let said = |any: &[&str]| w.iter().any(|w| any.contains(&w.as_str()));
    match c.key {
        Key::Enter => said(&["enter", "return", "send", "submit", "tell", "message", "reply", "email", "text", "search", "find", "look", "go", "line", "lines", "paragraph"]),
        Key::Delete | Key::Backspace => said(&["delete", "remove", "erase", "clear", "backspace"]),
        Key::Space => said(&["space", "play", "pause", "stop"]),
        Key::Char('v') if c.ctrl => said(&["paste"]),
        _ => true,
    }
}

/// “open gmail” is one thing. “open gmail and write to sam” is more.
fn one_thing(request: &str) -> bool {
    let w = words(request);
    !request.contains(',') && !w.iter().any(|w| ["and", "then", "after"].contains(&w.as_str()))
}

fn is_opening(request: &str) -> bool {
    words(request).first().is_some_and(|w| ["open", "go", "switch", "launch", "visit"].contains(&w.as_str()))
}

/// About the person or what's in front of them, so the web can't know and
/// shouldn't be told.
fn about_here(request: &str) -> bool {
    let here = [
        "my", "mine", "i", "me", "we", "our", "us", "this", "these", "that", "those", "here", "it", "window", "screen", "page", "file", "files", "folder", "email", "emails", "message", "messages", "letter", "document",
    ];
    words(request).iter().any(|w| here.contains(&w.as_str()))
}

/// Extra questions for steps a model chose. `guess` means the person never named the item.
fn extra(step: &Command, request: &str, title: &str, terminal: bool, guess: bool) -> Option<Question> {
    let ask = |title: &str, detail: String| Some(Question { title: title.into(), detail, yes: "Allow".into(), no: "Don’t allow".into(), danger: false });
    let said = words(request);
    let yours = |t: &str| words(t).iter().all(|w| said.contains(w));
    match step {
        Command::Type(t) if terminal => ask("Type this in the terminal?", format!("“{t}”")),
        // For somebody else to read, so nothing goes in that they didn't say.
        Command::Type(t) if !yours(t) && ["tell", "message", "reply", "respond", "email", "text"].iter().any(|w| said.iter().any(|s| s == w)) => {
            ask("Type this message?", if title.is_empty() { format!("“{t}”") } else { format!("“{t}” in {title}") })
        }
        Command::Type(t) => {
            // “write a poem about the sea” asks for new words, not for those words.
            let made_up = ["about", "poem", "story", "letter", "essay", "list", "joke", "summary"].iter().any(|w| said.iter().any(|s| s == w));
            if yours(t) && !made_up { None } else { ask("Type this?", format!("“{t}”")) }
        }
        // What's on your screen must not end up on the web unnoticed.
        Command::Inside { site, query, .. } if !yours(query) => ask(&format!("Send this to {}?", site.name), format!("“{query}”")),
        Command::Search { query, .. } if !yours(query) => ask("Search the web for this?", format!("“{query}”")),
        Command::Open(n) if !yours(n) && crate::site::known(n).is_none() && crate::site::address(n).is_some() => ask("Open this website?", n.clone()),
        Command::ClickItem(f) if guess => ask(&format!("Click “{}”?", f.name), "You didn’t name this one, so I’m checking first.".into()),
        Command::Press(_) if guess => ask("Press this key?", format!("{}. You didn’t ask for this one, so I’m checking first.", step.doing())),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn assist<D: Desktop>(
    request: &str,
    target: Window,
    desk: &mut D,
    brain: &mut dyn Brain,
    ctl: &Control,
    mode: AskMode,
    time: Timing,
    emit: &mut dyn FnMut(Event),
) {
    let mut r = Runner { desk, ctl, emit: &mut *emit, target, mode, time, typed: vec![] };
    let heard = r.heard_as(request);
    let request = &brain.english(&heard, ctl).unwrap_or(heard)[..];
    let mut quiet = false;
    let last = turns(request, &mut r, brain, &mut quiet);
    if let Ok(result) = &last {
        brain.remember(request, result);
    }
    // They see on the screen what was done. Only answers are worth reading.
    finish(ctl, emit, if quiet { last.map(|_| String::new()) } else { last });
}

/// They asked to be told something, so what the AI says at the end is the answer.
fn wants_answer(request: &str) -> bool {
    let asks = ["what", "whats", "where", "why", "who", "when", "which", "how", "tell", "read", "explain", "is", "are", "does", "did"];
    // In another language there's no telling, and one sentence too many does less harm.
    request.contains('?') || !request.is_ascii() || words(request).iter().any(|w| asks.contains(&w.as_str()))
}

/// `quiet` is set when the result only says what was done.
fn turns<D: Desktop>(request: &str, r: &mut Runner<D>, brain: &mut dyn Brain, quiet: &mut bool) -> Result<String, Halt> {
    if unclear(request) {
        return Err(Halt::Failed("I didn’t understand that, so I did nothing.".into()));
    }
    let (mut done, mut before, mut misses): (Vec<String>, Option<Command>, usize) = (vec![], None, 0);
    let mut worked = false;
    // Counting is something to do exactly, not to guess at.
    if let (Some((which, sort)), true) = (numbered(request), r.target != Window(0)) {
        (r.emit)(Event::Step { n: 1, total: 0, text: "Looking at the window".into() });
        let view = r.desk.view(r.target).map_err(Halt::Failed)?;
        let Some(item) = nth(&view, which, sort) else {
            return Err(Halt::Failed("I can’t tell which one that is in this window. Try saying part of its name.".into()));
        };
        let step = Command::ClickItem(item.found.clone());
        (r.emit)(Event::Step { n: 1, total: 0, text: step.doing() });
        *quiet = true;
        return r.step(&step, false);
    }
    if let (Some((text, name)), true) = (into_box(request), r.target != Window(0)) {
        let view = r.desk.view(r.target).map_err(Halt::Failed)?;
        // If it isn't clear which box, the AI looks.
        if let Some(field) = the_box(&view, &name) {
            for (n, step) in [Command::ClickItem(field.found.clone()), Command::Type(text.clone())].iter().enumerate() {
                (r.emit)(Event::Step { n: n + 1, total: 2, text: step.doing() });
                r.step(step, true)?;
            }
            *quiet = true;
            return Ok(format!("Typed “{text}” in {}", field.found.name));
        }
    }
    let mut clicked: Option<View> = None;
    for n in 1..=MAX_TURNS {
        r.checkpoint()?;
        (r.emit)(Event::Step { n, total: 0, text: "Thinking".into() });
        let view = if r.target == Window(0) { View::default() } else { r.desk.view(r.target).unwrap_or_default() };
        // A click that changed nothing isn't a step done.
        if clicked.take().is_some_and(|old| old.title == view.title && old.items == view.items) {
            if let Some(last) = done.last_mut() {
                *last += ", but nothing in the window changed";
            }
        }
        let windows = if wants_closing(request) { r.desk.open_titles() } else { vec![] };
        let step = match brain.next(&Turn { request, view: &view, done: &done, windows: &windows }, r.ctl)? {
            Move::Finish(text) => {
                *quiet = worked && !wants_answer(request);
                return Ok(text);
            }
            Move::Look(question) => {
                if r.target == Window(0) {
                    return Err(Halt::Failed("Click the window you want me to look at, then ask again.".into()));
                }
                (r.emit)(Event::Step { n, total: 0, text: "Looking at the window".into() });
                let picture = r.desk.picture(r.target).map_err(Halt::Failed)?;
                if let Some(answer) = brain.look(&question, &picture, r.ctl)? {
                    return Ok(answer);
                }
                r.checkpoint()?;
                // Only a question about the world goes to the web, in the person's own words.
                if about_here(request) {
                    return Ok("I can’t see that in this window.".into());
                }
                let search = Command::Search { query: request.trim().to_string(), browser: None };
                (r.emit)(Event::Step { n, total: 0, text: search.doing() });
                *quiet = true;
                return r.step(&search, false);
            }
            // “I want chatgpt to…” is for ChatGPT, whatever the model thinks.
            Move::Do(Command::Search { query, browser }) => match crate::site::meant(request) {
                Some(site) => Command::Inside { site, query, browser },
                None => Command::Search { query, browser },
            },
            Move::Do(step) => step,
        };
        if before.as_ref() == Some(&step) && !matches!(step, Command::Scroll(_)) {
            // Choosing the step that just worked again means there's nothing left.
            *quiet = true;
            return if worked { Ok(done.pop().unwrap_or_default()) } else { Err(Halt::Failed("I got stuck repeating a step, so I stopped.".into())) };
        }
        // The person may have pressed Stop or a key while the model was thinking.
        r.checkpoint()?;
        (r.emit)(Event::Step { n, total: 0, text: step.doing() });
        if matches!(step, Command::Type(_)) && !wants_typing(request) {
            return Err(Halt::Failed("I’m not sure what you meant, so I typed nothing.".into()));
        }
        let guess = match &step {
            // Clicking in a text box changes nothing, and dangerous buttons ask anyway.
            Command::ClickItem(f) => {
                let is_box = view.items.iter().any(|i| i.kind == "text box" && i.found.id == f.id);
                !is_box && !shares_a_word(request, &f.name) && !(f.name.trim().eq_ignore_ascii_case("send") && wants_key(request, &Chord::new(Key::Enter))) && review(&step, Some(&f.name), r.mode).is_none()
            }
            Command::Press(c) => !wants_key(request, c) && review(&step, None, r.mode).is_none(),
            _ => false,
        };
        let terminal = matches!(step, Command::Type(_)) && r.desk.is_terminal(r.target);
        if let Some(q) = extra(&step, request, &view.title, terminal, guess) {
            let emit = &mut *r.emit;
            r.ctl.ask(r.time.answer, || emit(Event::Ask(q)))?;
        }
        match r.step(&step, true) {
            Ok(text) if matches!(step, Command::PointItem(_)) => return Ok(text),
            Ok(text) => {
                worked = true;
                done.push(if let Command::Type(t) = &step { format!("{text}: “{t}”") } else { text })
            }
            Err(Halt::Failed(why)) if why != SWITCHED && misses < MAX_MISSES => {
                (misses, worked) = (misses + 1, false);
                done.push(format!("{} didn’t work: {why}", step.doing()));
            }
            Err(e) => return Err(e),
        }
        // One thing was asked for and it worked, so stop there.
        let landed = matches!(step, Command::Search { .. } | Command::Inside { .. } | Command::Visit { .. }) || (is_opening(request) && matches!(step, Command::Open(_) | Command::ClickItem(_))) || matches!(step, Command::CloseApp(_));
        if worked && landed && one_thing(request) {
            *quiet = true;
            return Ok(done.pop().unwrap_or_default());
        }
        if worked && matches!(step, Command::ClickItem(_)) {
            clicked = Some(view);
        }
        before = Some(step);
    }
    Err(Halt::Failed("That needed too many steps, so I stopped.".into()))
}

/// Finds something by sight when Windows has no name for it. It only points:
/// a guessed position is never clicked.
#[allow(clippy::too_many_arguments)]
pub fn locate<D: Desktop>(
    what: &str,
    target: Window,
    desk: &mut D,
    brain: &mut dyn Brain,
    ctl: &Control,
    mode: AskMode,
    time: Timing,
    emit: &mut dyn FnMut(Event),
) {
    let mut r = Runner { desk, ctl, emit: &mut *emit, target, mode, time, typed: vec![] };
    let mut go = || {
        r.checkpoint()?;
        (r.emit)(Event::Step { n: 1, total: 0, text: format!("Looking for {what}") });
        let p = r.desk.picture(target).map_err(Halt::Failed)?;
        let Some((x, y)) = brain.locate(what, &p, r.ctl)? else {
            return Err(Halt::Failed(format!("I can’t see “{what}” in this window.")));
        };
        r.checkpoint()?;
        let (x, y) = (p.area.x + (p.area.w as f32 * x) as i32, p.area.y + (p.area.h as f32 * y) as i32);
        r.desk.mark(&Found { name: what.into(), rect: Rect { x: x - 28, y: y - 18, w: 56, h: 36 }, ..Default::default() });
        Ok(format!("I think this is {what}."))
    };
    let last = go();
    finish(ctl, emit, last);
}
