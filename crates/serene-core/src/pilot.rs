//! For an AI that can see. It gets a picture of the screen, picks a few steps,
//! and sees what became of them before it picks more. The rules here hold
//! whatever it picks.
use crate::assist::{Icon, Picture, View};
use crate::command::{Chord, ClickKind, Command, Key};
use crate::control::{Control, Halt};
use crate::memory::{harmless, nameable, Move};
use crate::notes::Pc;
use crate::review::{review, unreadable, AskMode, Question};
use crate::run::{alike, finish, Desktop, Event, Found, Rect, Runner, Tab, Timing, Window};
use std::time::Duration;

/// What the AI says a step causes. It can only add a question, never remove one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effect {
    #[default]
    None,
    Pay,
    Delete,
    Send,
    Move,
    Run,
    Agree,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Open(String),
    Hover,
    Click(ClickKind),
    /// Holds the button down from here to there.
    Drag((f32, f32)),
    Scroll(i32),
    Press(Chord),
    Type(String),
    Label(String),
    /// Copies a part of the screen as a picture.
    Copy,
    Wait,
    /// Closes these tabs, by their numbers in the last list of tabs.
    CloseTabs(Vec<usize>),
    /// Closes every tab but the ones with one of these words in their name. Those
    /// stay open until the request is done, whatever comes later.
    CloseOthers(Vec<String>),
    /// Shows the tab with this number.
    ShowTab(usize),
    /// Closes the window with this title, or of the app with this name.
    CloseWindow(String),
    /// Writes this to a person or group in the chat app in front, and sends it if asked to.
    Message { to: String, text: String, send: bool },
    /// Finds these in the shop in front and puts them in its cart.
    AddToCart(Vec<Want>),
    /// The AI wants to see the window, because words aren't enough.
    Look,
    /// The icon at this spot, which had no name, is this. Nothing happens on the screen.
    Called(String),
    /// Something that Windows or Serene does by itself, without any window.
    Pc(crate::notes::Pc),
    /// The AI says that these words would need these steps any other time too.
    Always,
}

/// Places and sizes go from 0 to 1 across the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub act: Act,
    pub at: Option<(f32, f32)>,
    pub size: Option<(f32, f32)>,
    pub effect: Effect,
}

/// Something to click or type in, and the middle of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub kind: &'static str,
    pub name: String,
    pub at: (f32, f32),
}

/// Words to read, and the middle of them.
pub type Text = (String, (f32, f32));

/// What the AI gets to know after its steps.
#[derive(Default)]
pub struct Seen {
    pub text: String,
    /// The window in front, by its title.
    pub window: String,
    /// How big that window is, in the units that places are told in.
    pub size: (f32, f32),
    pub area: Rect,
    /// Nothing in the lists changed, so they're left out.
    pub same: bool,
    /// Only when the AI asked for one.
    pub picture: Option<Picture>,
    /// Words that can only be read, with their places from 0 to 1.
    pub texts: Vec<Text>,
    /// What's on the screen, with exact places.
    pub things: Vec<Thing>,
    /// The tabs of every browser window, from left to right: the name, the window,
    /// and whether it shows.
    pub tabs: Vec<(String, usize, bool)>,
    /// The titles of the other open windows, only once.
    pub windows: Vec<String>,
    /// What the apps on this PC are called, with the first look.
    pub apps: Vec<String>,
    /// Every step worked.
    pub ok: bool,
}

pub trait Crew {
    /// `last` means the AI doesn't need to see what becomes of it.
    fn act(&mut self, steps: &[Step], last: bool) -> Result<Seen, Halt>;
    fn say(&mut self, text: &str);
}

pub trait Pilot {
    /// Works on one request until it's done, and returns what to tell the person.
    /// It remembers earlier requests by itself.
    fn fly(&mut self, request: &str, seen: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt>;
    /// Connects before anybody asks for something.
    fn warm_up(&mut self, _: &Control) {}
}

/// Answers are read out loud. Then they have to be written so that a voice can.
pub static ALOUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const MOST_STEPS: usize = 8;
const MOST_ROUNDS: usize = 25;
/// More than this only makes the AI slower.
const MOST_THINGS: usize = 100;
/// Letters of plain text. Enough for a long page.
const MOST_TEXT: usize = 5000;
/// The longest side of a picture, and of a window as the AI measures it.
const LONGEST: f32 = 1440.0;
const MOVED: &str = "the screen changed at that spot since your last look, so nothing was clicked";

/// Is this one of the tabs to keep? “you tube” is YouTube as well.
pub fn keeps(keep: &[String], tab: &str) -> bool {
    let plain = |t: &str| t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let tab = plain(tab);
    keep.iter().map(|k| plain(k)).any(|k| !k.is_empty() && tab.contains(&k))
}

/// The numbers of the tabs that may close. The ones to keep are left out, even
/// if the AI picked them.
pub fn may_close(which: &[usize], keep: &[String], name: impl Fn(usize) -> Option<String>) -> Vec<usize> {
    which.iter().copied().filter(|n| !name(*n).is_some_and(|t| keeps(keep, &t))).collect()
}

pub const ALL_STAY: &str = "that is a tab the person wants to keep, so it stays open";

/// The numbers of all tabs but the ones to keep. A word that fits no tab is a
/// mistake, and closing everything would be the worst way to find out.
pub fn others(names: &[String], keep: &[String]) -> Result<Vec<usize>, String> {
    if let Some(k) = keep.iter().find(|k| !names.iter().any(|n| keeps(std::slice::from_ref(k), n))) {
        return Err(format!("nothing was closed, because no open tab has “{k}” in its name. Use a word from the list of tabs"));
    }
    let close: Vec<usize> = (1..=names.len()).filter(|i| !keeps(keep, &names[i - 1])).collect();
    if keep.is_empty() || close.is_empty() { Err("there are no other tabs to close".into()) } else { Ok(close) }
}

/// Nothing went wrong. It only has to plan again.
pub const HELD: &str = "These steps were held back, because there is more to the request.";

pub fn went_on(words: &str) -> String {
    format!(" The person went on talking: “{words}”. Take that together with their request: it completes it, corrects it, or comes after it. If it is clearly not meant for you, such as other people talking, leave it out. Nothing is broken, and the request is still open, so call the tool again now with the steps for all of it.")
}

#[path = "chat.rs"]
mod chat;
#[path = "shop.rs"]
mod shop;
pub use shop::Want;

struct Flight<'a, D: Desktop> {
    r: Runner<'a, D>,
    /// This click can't do anything that matters.
    harmless: bool,
    /// More about how a step went, for the AI.
    told: Option<String>,
    area: Rect,
    /// What it was told last.
    last: (String, Vec<Thing>, Vec<Text>),
    pictures: bool,
    keep: Vec<String>,
    /// Things jump around in this window, as when a page loads its adverts.
    jumpy: Option<Window>,
    /// This window never holds still, such as one with a video.
    restless: Option<Window>,
    /// It asked to see the window.
    wants: bool,
    /// Its last steps were held back, and it hasn't sent new ones since.
    held: Option<String>,
    /// Something was done for this request already.
    acted: bool,
    tabs: Vec<Tab>,
    /// The things in its last list, so a click can follow one that moves.
    known: Vec<Found>,
    /// The icons in it, with the names that are known for them.
    icons: Vec<Icon>,
    /// The web page in the window, if there is one.
    page: Option<Rect>,
    /// What the memory calls the app or website in front, if it may remember it.
    app: Option<String>,
    /// How this request was done so far.
    way: Vec<Move>,
    /// Nothing in it is anything but plain buttons, menus and keys.
    pure: bool,
    /// The AI said that the request means the same whenever it's said.
    always: bool,
    /// What to say if the AI says nothing.
    confirm: Option<String>,
    /// The window in front when the picture was taken.
    front: Window,
    rounds: usize,
    n: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn pilot<D: Desktop>(
    request: &str,
    target: Window,
    desk: &mut D,
    ai: &mut dyn Pilot,
    ctl: &Control,
    mode: AskMode,
    time: Timing,
    pictures: bool,
    emit: &mut dyn FnMut(Event),
) {
    let r = Runner { desk, ctl, emit: &mut *emit, target, mode, time, typed: vec![] };
    let mut f = Flight { r, harmless: false, told: None, area: Rect::default(), last: Default::default(), pictures, keep: vec![], jumpy: None, restless: None, wants: false, held: None, acted: false, tabs: vec![], known: vec![], icons: vec![], page: None, app: None, way: vec![], pure: true, always: false, confirm: None, front: target, rounds: 0, n: 1 };
    ctl.listen();
    let mut last = f.go(request, ai, ctl);
    // What they added while the last answer was on its way comes next.
    let mut again = 0;
    while last.is_ok() {
        // It said it was done, but its last steps were held back. What was done
        // before that must never be done twice, so then only the new words count.
        if let Some(words) = f.held.take().filter(|_| again < 1) {
            again += 1;
            let whole = if f.acted { words } else { format!("{request} {words}") };
            last = f.go(&whole, ai, ctl);
            continue;
        }
        let more = ctl.close();
        if more.is_empty() {
            break;
        }
        last = f.go(&more.join(" "), ai, ctl);
    }
    finish(ctl, emit, last);
}

impl<D: Desktop> Flight<'_, D> {
    fn go(&mut self, request: &str, ai: &mut dyn Pilot, ctl: &Control) -> Result<String, Halt> {
        let asked = request.to_string();
        if crate::unclear(request) {
            return Err(Halt::Failed("I didn’t understand that, so I did nothing.".into()));
        }
        self.keep.clear();
        self.acted = false;
        self.r.checkpoint()?;
        (self.way, self.pure, self.always) = (vec![], true, false);
        if let Some(m) = self.r.desk.memory() {
            if crate::parts::talk(&asked) == crate::parts::Talk::Instead {
                m.was_wrong();
            }
            // The volume needs no look at any window, so it's there at once.
            if let Some(moves) = m.sure("", &asked).filter(|w| w.iter().all(Move::anywhere)) {
                let done = self.go_again(&moves)?;
                if let Some(m) = self.r.desk.memory() {
                    if done == moves.len() {
                        m.did_alone("", &asked);
                        return Ok(String::new());
                    }
                    m.forget("", &asked);
                }
                if done > 0 {
                    return Err(Halt::Failed("Only a part of that worked.".into()));
                }
            }
        }
        self.say("Looking at the screen");
        // A conversation goes on in the language it began in, unless it's told.
        let language = crate::spoken::answer_language(request);
        let request = format!("{}\n{}", self.r.heard_as(request), crate::spoken::answer_in(language, &aloud(language)));
        let mut seen = self.look(String::new())?;
        let home = self.app.clone();
        if let Some(m) = self.r.desk.memory() {
            if let Some(moves) = home.as_ref().and_then(|a| m.sure(a, &asked)) {
                let done = self.go_again(&moves)?;
                let (app, all) = (home.as_deref().unwrap_or_default(), done == moves.len());
                if let Some(m) = self.r.desk.memory() {
                    if all { m.did_alone(app, &asked) } else { m.forget(app, &asked) }
                }
                if all {
                    return Ok(String::new());
                }
                // Part of it may be done already, and must not be done twice.
                self.pure = done == 0;
                seen = self.look(if done == 0 { String::new() } else { format!("Serene already did the first {done} of {} steps for this request, the way they worked before. The rest didn’t fit any more. Go on from what you see now.", moves.len()) })?;
            }
        }
        let notes = self.r.desk.notes();
        seen.text = format!("{} {notes}", seen.text).trim().into();
        if let Some(m) = self.r.desk.memory() {
            for t in [m.told(), home.as_ref().and_then(|a| m.hints(a, &asked))].into_iter().flatten() {
                seen.text = format!("{} {t}", seen.text).trim().into();
            }
        }
        self.say("Thinking");
        let end = ai.fly(&request, seen, self, ctl);
        // Only what was done without a word: an answer is different every time.
        if let (Ok(""), true, true, false) = (end.as_deref(), self.pure, self.always, self.way.is_empty()) {
            let way = std::mem::take(&mut self.way);
            if let Some(m) = self.r.desk.memory() {
                m.worked(home.as_deref().unwrap_or_default(), &asked, way);
            }
        }
        let confirm = self.confirm.take();
        end.map(|said| if said.is_empty() { confirm.unwrap_or_default() } else { said })
    }

    /// Does what worked before, each step through the same checks as any other. Returns
    /// how many of them worked.
    fn go_again(&mut self, moves: &[Move]) -> Result<usize, Halt> {
        self.say("Going the way that worked before");
        for (i, m) in moves.iter().enumerate() {
            let mut spot = None;
            for again in 0..8 {
                if again > 0 {
                    self.settle(1, 4)?;
                    self.look(String::new())?;
                }
                // Two with the same name could be the wrong one.
                let hits: Vec<Rect> = match m {
                    Move::Press(_) | Move::Pc(_) => break,
                    Move::Click { role, name } => self.known.iter().filter(|f| f.role == *role && f.name.trim() == name && self.mine(f.rect)).map(|f| f.rect).collect(),
                    Move::Icon(key) => self.icons.iter().filter(|i| i.key == *key).map(|i| i.rect).collect(),
                };
                if let [one] = hits[..] {
                    spot = self.within(one);
                    break;
                }
            }
            let act = match m {
                Move::Press(c) => Act::Press(*c),
                Move::Pc(p) => Act::Pc(p.clone()),
                _ if spot.is_none() => return Ok(i),
                _ => Act::Click(ClickKind::Single),
            };
            self.n += 1;
            self.say(&doing(&act));
            match self.step(&Step { act, at: spot, size: None, effect: Effect::None }, i == 0) {
                Ok(()) => self.acted = true,
                Err(Halt::Failed(_)) => return Ok(i),
                Err(stop) => return Err(stop),
            }
            if i + 1 < moves.len() && !moves[i + 1].anywhere() {
                self.settle(2, 8)?;
                self.look(String::new())?;
            }
        }
        Ok(moves.len())
    }

    /// In a browser, only the page belongs to the website.
    fn mine(&self, r: Rect) -> bool {
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        self.page.is_none_or(|p| x >= p.x && y >= p.y && x < p.x + p.w && y < p.y + p.h)
    }

    fn icon_at(&self, (x, y): (i32, i32)) -> Option<&Icon> {
        self.icons.iter().find(|i| x >= i.rect.x && y >= i.rect.y && x < i.rect.x + i.rect.w && y < i.rect.y + i.rect.h)
    }

    /// What the memory would keep of this step. `None` if it's nothing to remember, and
    /// then the whole request isn't.
    fn trace(&self, s: &Step) -> Option<Option<Move>> {
        if s.effect != Effect::None {
            return None;
        }
        match &s.act {
            Act::Wait | Act::Look | Act::Label(_) | Act::Called(_) | Act::Always => Some(None),
            Act::Pc(p) => matches!(p, Pc::Volume(_) | Pc::Brightness(_) | Pc::Lock).then(|| Some(Move::Pc(p.clone()))),
            Act::Press(c) if harmless(c) => Some(Some(Move::Press(*c))),
            Act::Click(ClickKind::Single) => {
                let spot = self.place(s.at?);
                match self.known_at(spot) {
                    Some((f, _, true)) if nameable(f.role, &f.name) && self.mine(f.rect) => Some(Some(Move::Click { role: f.role, name: f.name.trim().into() })),
                    Some(_) => None,
                    None => self.icon_at(spot).filter(|i| self.mine(i.rect)).map(|i| Some(Move::Icon(i.key.clone()))),
                }
            }
            _ => None,
        }
    }

    fn look(&mut self, text: String) -> Result<Seen, Halt> {
        let now = self.r.desk.foreground();
        if now != Window(0) && !self.r.desk.is_ours(now) {
            self.r.target = now;
        }
        self.front = self.r.target;
        // A window that's only just opening can't be looked at yet.
        let mut tries = 0;
        self.area = loop {
            match self.r.desk.screen(self.front) {
                Ok(area) => break area,
                // Nothing that can be looked at is open any more, such as after closing
                // the last window. That's an answer, not a failure.
                Err(_) if tries == 20 && self.r.desk.top_window().is_none() => {
                    return Ok(Seen { text: format!("{text} The window that was in front is closed, and no other window is open."), ok: true, ..Default::default() });
                }
                Err(why) if tries == 20 => return Err(Halt::Failed(why)),
                Err(_) => tries += 1,
            }
            self.r.ctl.wait(self.r.time.settle)?;
            let now = self.r.desk.foreground();
            if now != Window(0) && !self.r.desk.is_ours(now) {
                (self.r.target, self.front) = (now, now);
            } else if tries >= 2 {
                // It was just closed, and Windows put nothing in front: the window that's
                // now on top is what there is to see.
                if let Some(top) = self.r.desk.top_window().filter(|t| *t != self.front) {
                    (self.r.target, self.front) = (top, top);
                }
            }
        };
        // Words are enough for most things. A picture has private things in it, so
        // it's only for when the AI can't do without.
        let picture = if std::mem::take(&mut self.wants) { Some(self.r.desk.shown().map_err(Halt::Failed)?) } else { None };
        let view = self.r.desk.view(self.front).unwrap_or_default();
        let (mut things, known): (Vec<Thing>, Vec<Found>) = self.things(&view).into_iter().unzip();
        self.known = known;
        self.page = view.page;
        self.app = app_key(&view);
        let mut unknown = 0;
        self.icons = view.icons.iter().take(60).cloned().collect();
        for i in &mut self.icons {
            if let (Some(app), Some(m)) = (&self.app, self.r.desk.memory()) {
                // Lit up, it looks a little different, and is still the same one.
                if let Some(known) = m.known_icon(app, &i.key) {
                    (i.key, i.name) = known;
                }
            }
        }
        for i in self.icons.clone() {
            let Some(at) = self.within(i.rect) else { continue };
            unknown += i.name.is_empty() as usize;
            if things.len() < MOST_THINGS && (!i.name.is_empty() || unknown <= 15) {
                things.push(Thing { kind: "icon", name: if i.name.is_empty() { "?".into() } else { i.name }, at });
            }
        }
        let texts = self.texts(&view, &things);
        let window: String = if view.title.trim().is_empty() { view.app.clone() } else { view.title.chars().take(90).collect() };
        let now = (window.clone(), things.clone(), texts.clone());
        let same = self.rounds > 0 && now == self.last;
        self.last = now;
        let (things, texts) = if same { (vec![], vec![]) } else { (things, texts) };
        let a = self.area;
        let scale = (LONGEST / a.w.max(a.h).max(1) as f32).min(1.0);
        let size = ((a.w as f32 * scale).round().max(1.0), (a.h as f32 * scale).round().max(1.0));
        // A tab can change while the page in front looks the same. And what's open
        // matters whichever app is in front.
        let now = self.r.desk.all_tabs();
        let mut tabs = vec![];
        if now != self.tabs || self.rounds == 0 {
            let mut windows: Vec<Window> = vec![];
            for t in &now {
                if !windows.contains(&t.window) {
                    windows.push(t.window);
                }
                let at = windows.iter().position(|w| *w == t.window).unwrap_or(0);
                tabs.push((t.found.name.chars().take(90).collect(), at + 1, t.shows));
            }
        }
        self.tabs = now;
        let windows = if self.rounds == 0 { self.r.desk.titles() } else { vec![] };
        let mut apps = if self.rounds == 0 { self.r.desk.app_names() } else { vec![] };
        apps.retain(|n| !["readme", "help", "documentation", "manual", "release notes", "website", "license"].iter().any(|w| n.to_lowercase().contains(w)));
        apps.sort();
        apps.dedup();
        apps.truncate(200);
        Ok(Seen { text, window, size, area: a, same, picture, things, texts, tabs, windows, apps, ok: true })
    }

    /// The middle of this, from 0 to 1 in the window. `None` if it's outside.
    fn within(&self, r: Rect) -> Option<(f32, f32)> {
        let (a, x, y) = (self.area, r.x + r.w / 2, r.y + r.h / 2);
        (x > a.x && y > a.y && x < a.x + a.w && y < a.y + a.h).then(|| ((x - a.x) as f32 / a.w as f32, (y - a.y) as f32 / a.h as f32))
    }

    fn texts(&self, view: &View, things: &[Thing]) -> Vec<Text> {
        let mut left = MOST_TEXT;
        let mut out: Vec<Text> = vec![];
        for (t, r) in &view.texts {
            let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect();
            let Some(at) = self.within(*r) else { continue };
            // The words on a button are in the other list already.
            if t.is_empty() || things.iter().any(|i| i.name.contains(&t)) || out.iter().any(|o| o.0 == t) {
                continue;
            }
            let long = t.chars().count();
            if long > left {
                break;
            }
            left -= long;
            out.push((t, at));
        }
        out
    }

    fn things(&self, view: &View) -> Vec<(Thing, Found)> {
        // Files, folders and results. Sidebars are made of other things.
        const ROWS: [i32; 2] = [50007, 50029];
        let mut all: Vec<((bool, bool), (Thing, Found))> = vec![];
        let holds = |a: Rect, b: Rect| b.x >= a.x && b.y >= a.y && b.x + b.w <= a.x + a.w && b.y + b.h <= a.y + a.h;
        let lines: Vec<&Found> = view.items.iter().map(|i| &i.found).filter(|f| ROWS.contains(&f.role)).collect();
        for i in &view.items {
            let (r, name) = (i.found.rect, i.found.name.trim());
            let shown = r.w > 2 && r.h > 2 && !name.is_empty() && !name.chars().any(char::is_control);
            let Some(at) = self.within(r).filter(|_| shown) else { continue };
            // A row can be listed again inside itself, with the same words.
            if ROWS.contains(&i.found.role) && lines.iter().any(|o| o.rect != r && holds(o.rect, r) && o.name.trim().starts_with(name)) {
                continue;
            }
            let name = &crate::names::readable(name)[..];
            let short = |s: &str| s.chars().take(70).collect::<String>();
            all.push(((!view.on_page(i), !ROWS.contains(&i.found.role)), (Thing { kind: i.kind, name: short(name), at }, i.found.clone())));
        }
        // In a browser, the page matters more than the toolbar.
        all.sort_by_key(|t| t.0);
        all.into_iter().take(MOST_THINGS).map(|t| t.1).collect()
    }

    /// Waits until the screen stops changing, so the AI doesn't see half a page.
    fn settle(&mut self, least: u32, most: u32) -> Result<(), Halt> {
        let t = self.r.time.settle;
        self.r.ctl.wait(t * least)?;
        // Waiting for a video to end would only cost time.
        let w = self.r.desk.foreground();
        let most = if self.restless == Some(w) { most.min(2) } else { most };
        let until = std::time::Instant::now() + t * most;
        let (mut still, mut first) = (0, true);
        while still < 2 && std::time::Instant::now() < until && !self.r.ctl.has_added() {
            still = if self.r.desk.moving(std::mem::take(&mut first)) { 0 } else { still + 1 };
            self.r.ctl.wait(t / 4)?;
        }
        if still < 2 && !self.r.ctl.has_added() {
            self.restless = Some(w);
        }
        Ok(())
    }

    /// Waits for a new window. If it was in front already, nothing new comes.
    fn arrive(&mut self, before: Window, same: bool) -> Result<(), Halt> {
        if self.r.at_switched() {
            return self.r.ctl.wait(self.r.time.settle);
        }
        let tick = Duration::from_millis(40).min(self.r.time.open);
        let most = if same { self.r.time.settle * 4 } else { self.r.time.open / 2 };
        let (mut waited, mut seen, mut steady, mut looks) = (Duration::ZERO, before, 0, 0);
        while waited < most {
            self.r.ctl.wait(tick)?;
            waited += tick;
            looks += 1;
            // Somebody said something else, and shouldn't have to wait for this.
            if self.r.ctl.has_added() {
                break;
            }
            // Still in the back after a while, so it gets some help.
            if looks % 10 == 0 && steady == 0 {
                self.r.desk.raise_new();
            }
            let now = self.r.desk.foreground();
            if now == Window(0) || now == before || self.r.desk.is_ours(now) {
                continue;
            }
            steady = if now == seen { steady + 1 } else { 0 };
            seen = now;
            if steady >= 3 {
                self.r.target = now;
                break;
            }
        }
        Ok(())
    }

    fn place(&self, (x, y): (f32, f32)) -> (i32, i32) {
        let a = self.area;
        let on = |from: i32, size: i32, part: f32| from + ((size as f32 * part) as i32).clamp(0, (size - 1).max(0));
        (on(a.x, a.w, x), on(a.y, a.h, y))
    }

    /// Somebody who is still talking isn't done asking. “Close all tabs” can go on
    /// with “but not YouTube”.
    fn all_said(&mut self) -> Result<(), Halt> {
        self.r.checkpoint()?;
        if self.r.ctl.has_added() { Err(Halt::Failed("the person said more first".into())) } else { Ok(()) }
    }

    fn ask(&mut self, q: Option<Question>) -> Result<(), Halt> {
        let Some(q) = q else { return Ok(()) };
        // What needs a question is never done from memory.
        self.pure = false;
        self.all_said()?;
        let emit = &mut *self.r.emit;
        let answer = self.r.ctl.ask(self.r.time.answer, || emit(Event::Ask(q)));
        if answer == Err(Halt::Declined) && self.r.ctl.has_added() {
            return Err(Halt::Failed("the person said more instead of answering".into()));
        }
        answer
    }

    /// `fresh` means nothing was done yet since the picture was taken.
    fn step(&mut self, s: &Step, fresh: bool) -> Result<(), Halt> {
        let spot = s.at.map(|p| self.place(p));
        let needed = || spot.ok_or_else(|| Halt::Failed("that step needs x and y".into()));
        let target = self.r.target;
        match &s.act {
            Act::Open(name) => {
                self.ask(declared(s.effect, &format!("Open {name}?")))?;
                self.r.checkpoint()?;
                let before = self.r.desk.foreground();
                // Only a real address is surely a website. “Claude” can be an app as well,
                // and an installed app comes first.
                let address = crate::site::mailto(name).or_else(|| name.contains(['.', '/']).then(|| crate::site::address(name)).flatten());
                let same = match address {
                    Some(address) => {
                        self.r.desk.visit(&address, None).map_err(Halt::Failed)?;
                        self.r.desk.is_browser(before)
                    }
                    None => {
                        let opened = match self.r.desk.open(name) {
                            Ok(o) => o,
                            Err(why) => {
                                let names = self.r.desk.app_names();
                                let mut near: Vec<(f32, &String)> = names.iter().map(|n| (crate::names::likeness(name, n), n)).filter(|n| n.0 >= 0.4).collect();
                                near.sort_by(|a, b| b.0.total_cmp(&a.0));
                                let near: Vec<String> = near.iter().take(5).map(|n| format!("“{}”", n.1)).collect();
                                return Err(Halt::Failed(if near.is_empty() { why } else { format!("{} The closest names here are {}", why.trim_end(), near.join(", ")) }));
                            }
                        };
                        self.r.desk.shows(before, &opened)
                    }
                };
                // If nothing new comes to the front, the next picture shows that.
                self.arrive(before, same)
            }
            Act::Click(kind) => self.click(s, needed()?, *kind, fresh),
            Act::Drag(to) => self.drag(s, needed()?, self.place(*to), fresh),
            Act::Hover => {
                let (mut x, mut y) = needed()?;
                self.r.checkpoint()?;
                if let Some((f, part, _)) = self.known_at((x, y)) {
                    if let Some(now) = self.r.desk.whereabouts(self.front, &f) {
                        (x, y) = part_of(now.rect, part);
                    }
                }
                self.r.desk.hover(x, y).map_err(Halt::Failed)?;
                self.r.ctl.wait(self.r.time.show)
            }
            Act::Scroll(amount) => {
                let mut left = (*amount).clamp(-6000, 6000);
                while left != 0 {
                    self.r.ready()?;
                    let notch = left.clamp(-120, 120);
                    self.r.desk.scroll_at(target, spot, notch).map_err(Halt::Failed)?;
                    left -= notch;
                    self.r.ctl.wait(self.r.time.key)?;
                }
                self.r.ctl.wait(self.r.time.settle)
            }
            // Windows hands these to whatever is playing, so no window has to be in front.
            Act::Press(c) if c.key.media() => {
                let q = self.key_question(*c, s.effect);
                self.ask(q)?;
                self.r.checkpoint()?;
                self.r.desk.press(*c).map_err(Halt::Failed)
            }
            Act::Press(c) => {
                self.r.controllable()?;
                // Keys run things in a terminal too.
                self.no_terminal()?;
                let q = self.key_question(*c, s.effect);
                self.ask(q)?;
                self.r.ready()?;
                self.r.desk.press(*c).map_err(Halt::Failed)?;
                self.r.follow()
            }
            Act::Type(text) => {
                self.r.controllable()?;
                self.no_terminal()?;
                if self.r.desk.in_password() {
                    return Err(Halt::Failed("that’s a password box. Ask the person to type it themselves".into()));
                }
                // In a letter, a new line is a new line. In a chat, it sends.
                let letter = self.r.mode == AskMode::WhenItMatters && self.r.desk.is_editor(target);
                // In a chat, every new line would send what's there so far.
                let lines = !letter && self.r.mode == AskMode::WhenItMatters && text.contains('\n');
                let local = if letter || lines { None } else { review(&Command::Type(text.clone()), None, self.r.mode) };
                let said = declared(s.effect, "Type this?").map(|q| Question { detail: format!("{} “{text}”", q.detail), ..q });
                self.ask(said.or(local))?;
                if !lines {
                    return self.r.write(text);
                }
                for (i, line) in text.split('\n').enumerate() {
                    if i > 0 {
                        self.r.ready()?;
                        self.r.desk.press(Chord { shift: true, ..Chord::new(Key::Enter) }).map_err(Halt::Failed)?;
                    }
                    self.r.write(line)?;
                }
                Ok(())
            }
            Act::Label(text) => {
                self.r.checkpoint()?;
                if let Some((x, y)) = spot {
                    let (w, h) = s.size.map_or((40, 28), |(w, h)| ((self.area.w as f32 * w) as i32, (self.area.h as f32 * h) as i32));
                    let (x, y) = if s.size.is_some() { (x, y) } else { (x - w / 2, y - h / 2) };
                    self.r.desk.mark(&Found { name: text.clone(), rect: Rect { x, y, w: w.max(8), h: h.max(8) }, ..Default::default() });
                }
                self.r.desk.label(text);
                Ok(())
            }
            Act::Copy => {
                let (x, y) = needed()?;
                let (w, h) = s.size.ok_or_else(|| Halt::Failed("that step needs w and h".into()))?;
                let (w, h) = ((self.area.w as f32 * w) as i32, (self.area.h as f32 * h) as i32);
                let rect = Rect { x, y, w: w.min(self.area.x + self.area.w - x), h: h.min(self.area.y + self.area.h - y) };
                if rect.w < 2 || rect.h < 2 {
                    return Err(Halt::Failed("that part of the screen is too small".into()));
                }
                self.r.checkpoint()?;
                self.r.desk.copy(rect).map_err(Halt::Failed)
            }
            Act::Wait => self.settle(5, 25),
            Act::CloseTabs(which) => self.close_tabs(which),
            Act::CloseOthers(words) => {
                let names: Vec<String> = self.tabs.iter().map(|t| t.found.name.clone()).collect();
                let which = others(&names, words).map_err(Halt::Failed)?;
                self.keep.clone_from(words);
                self.close_tabs(&which)
            }
            Act::ShowTab(n) => self.show_tab(*n),
            Act::CloseWindow(name) => self.close_window(name),
            Act::Message { to, text, send } => self.message(to, text, *send),
            Act::AddToCart(all) => self.add_to_cart(all),
            Act::Look if self.pictures => {
                self.wants = true;
                Ok(())
            }
            Act::Always => {
                self.always = true;
                Ok(())
            }
            Act::Pc(p) => {
                self.r.checkpoint()?;
                let mut told = self.r.desk.pc(p).map_err(Halt::Failed)?;
                if p.tells() {
                    told += " Now answer the person from this, in one or two short sentences.";
                }
                // They don't see on the screen that it worked, and must know for when it is.
                if matches!(p, Pc::Remind { .. } | Pc::Unremind(_) | Pc::Remember(_) | Pc::Forget(_)) {
                    self.confirm = Some(told.clone());
                }
                self.told = Some(match self.told.take() {
                    Some(t) => format!("{t} {told}"),
                    None => told,
                });
                Ok(())
            }
            Act::Called(name) => {
                if let (Some(app), Some(key)) = (self.app.clone(), spot.and_then(|s| self.icon_at(s)).map(|i| i.key.clone())) {
                    if let Some(m) = self.r.desk.memory() {
                        m.name_icon(&app, &key, name);
                    }
                }
                Ok(())
            }
            Act::Look => Err(Halt::Failed("the person switched pictures off, so go by the lists. If it can’t be done without seeing it, say so".into())),
        }
    }

    /// The tabs with these numbers in the last list.
    fn picked(&self, which: &[usize]) -> Result<Vec<Tab>, Halt> {
        let all: Option<Vec<Tab>> = which.iter().map(|n| self.tabs.get(n.checked_sub(1)?).cloned()).collect();
        all.filter(|p| !p.is_empty()).ok_or_else(|| Halt::Failed("there is no tab with that number in the last list".into()))
    }

    /// Goes on in this window.
    fn enter(&mut self, w: Window) -> Result<(), Halt> {
        if self.r.desk.foreground() != w {
            self.r.checkpoint()?;
            if !self.r.desk.to_front(w) {
                return Err(Halt::Failed("that window didn’t come to the front".into()));
            }
        }
        self.r.target = w;
        self.r.ready()
    }

    /// Each tab is shown first, so only the right one can close. Going by their
    /// places would hit others, because the rest move up after each one.
    fn close_tabs(&mut self, which: &[usize]) -> Result<(), Halt> {
        let mut which = which.to_vec();
        which.sort_unstable();
        which.dedup();
        self.picked(&which)?;
        let which = may_close(&which, &self.keep, |n| Some(self.tabs.get(n.checked_sub(1)?)?.found.name.clone()));
        if which.is_empty() {
            return Err(Halt::Failed(ALL_STAY.into()));
        }
        let picked = self.picked(&which)?;
        let (all, home) = (self.tabs.clone(), self.front);
        let names: Vec<String> = picked.iter().map(|t| t.found.name.chars().take(40).collect::<String>()).collect();
        let more = if names.len() > 6 { format!(" and {} more", names.len() - 6) } else { String::new() };
        let title = match picked.len() {
            1 => "Close this tab?".into(),
            n if n == all.len() => format!("Close all {n} tabs?"),
            n => format!("Close {n} tabs?"),
        };
        let yes = if picked.len() == 1 { "Close it" } else { "Close them" };
        // They come back with Ctrl+Shift+T, so it only asks if everything has to be asked.
        let q = Question { title, detail: format!("{}{more}", names[..names.len().min(6)].join(", ")), yes: yes.into(), no: "Keep open".into(), danger: false };
        self.ask((self.r.mode == AskMode::Always).then_some(q))?;
        self.all_said()?;
        let close = Chord { ctrl: true, ..Chord::new(Key::Char('w')) };
        for (i, tab) in picked.iter().enumerate() {
            let (w, name) = (tab.window, &tab.found.name);
            // They can still say which one should stay.
            if self.r.ctl.has_added() {
                return Err(Halt::Failed(format!("{i} of {} tabs closed, and then the person said more", picked.len())));
            }
            self.enter(w)?;
            self.r.desk.check(w).map_err(Halt::Failed)?;
            if !self.r.desk.show_tab(w, &tab.found) {
                return Err(Halt::Failed(format!("{i} of {} tabs closed, and then “{name}” couldn’t be shown", picked.len())));
            }
            self.r.ready()?;
            self.r.desk.press(close).map_err(Halt::Failed)?;
            // A page with unsaved writing asks first. Nothing here answers that.
            let mut left = 40;
            while self.r.desk.foreground() == w && self.r.desk.tabs(w).iter().any(|t| t.0.id == tab.found.id) {
                left -= 1;
                if left == 0 {
                    return Err(Halt::Failed(format!("{i} of {} tabs closed, but “{name}” stays open. It may be asking something", picked.len())));
                }
                self.r.ctl.wait(self.r.time.settle / 2)?;
            }
        }
        // Back to what they were looking at, if it's still there.
        for (_, t) in all.iter().enumerate().filter(|(i, t)| t.shows && !which.contains(&(i + 1)) && picked.iter().any(|p| p.window == t.window)) {
            self.r.desk.show_tab(t.window, &t.found);
        }
        if self.r.desk.foreground() != home && self.r.desk.to_front(home) {
            self.r.target = home;
        }
        Ok(())
    }

    fn show_tab(&mut self, n: usize) -> Result<(), Halt> {
        let tab = self.picked(&[n])?.remove(0);
        self.enter(tab.window)?;
        if self.r.desk.show_tab(tab.window, &tab.found) { Ok(()) } else { Err(Halt::Failed("that tab couldn’t be shown".into())) }
    }

    fn close_window(&mut self, name: &str) -> Result<(), Halt> {
        // A website is a tab: closing Gmail mustn't take the whole browser with it.
        if let Some(tabs) = self.tabs_called(name) {
            return self.close_tabs(&tabs);
        }
        let (w, q) = self.r.to_close(name)?;
        self.ask(q)?;
        self.all_said()?;
        self.r.close_window(w, name)
    }

    /// The browser tabs this name means, if it's a website in one and not the browser
    /// itself, or a window of its own.
    fn tabs_called(&mut self, name: &str) -> Option<Vec<usize>> {
        let low = name.to_lowercase();
        let words: Vec<&str> = low.split_whitespace().filter(|w| !matches!(*w, "tab" | "tabs" | "the")).collect();
        if words.is_empty() || words.iter().any(|w| w.contains("browser")) {
            return None;
        }
        let hits: Vec<usize> = self.tabs.iter().enumerate().filter(|(_, t)| { let n = t.found.name.to_lowercase(); words.iter().all(|w| n.contains(w)) }).map(|(i, _)| i + 1).collect();
        if hits.is_empty() {
            return None;
        }
        match self.r.desk.window_called(name) {
            // An app of its own with that name, such as the Gmail app.
            Some((w, _)) if !self.r.desk.is_browser(w) => None,
            // The browser itself, by the name at the end of its title: “… - Brave”.
            Some((_, title)) if title.rsplit(" - ").next().is_some_and(|app| words.iter().all(|w| app.to_lowercase().contains(w))) => None,
            _ => Some(hits),
        }
    }

    /// A website takes a moment to become a tab, more so when the browser is only just
    /// starting. Until then the picture says it didn't open, so it waits, 6 seconds at most.
    /// A slow page has its name only at the end, so a new tab for each one is enough, and
    /// one more for each app that was opened: a browser starts with an empty tab.
    /// True if a page may still be loading.
    fn wait_for_sites(&mut self, steps: &[Step]) -> Result<bool, Halt> {
        let sites: Vec<String> = steps.iter().filter_map(|s| if let Act::Open(n) = &s.act { site_word(n) } else { None }).collect();
        if sites.is_empty() {
            return Ok(false);
        }
        let others = steps.iter().filter(|s| matches!(s.act, Act::Open(_))).count() - sites.len();
        let mut missing = 0;
        for _ in 0..75 {
            let tabs = self.r.desk.all_tabs();
            missing = sites.iter().filter(|w| !tabs.iter().any(|t| t.found.name.to_lowercase().contains(*w))).count();
            let new = tabs.iter().filter(|t| !self.tabs.iter().any(|o| (o.window, &o.found.id, &o.found.name) == (t.window, &t.found.id, &t.found.name))).count();
            if missing == 0 || new >= sites.len() + others {
                break;
            }
            self.r.ctl.wait(Duration::from_millis(80))?;
        }
        Ok(missing > 0)
    }

    /// What they said since the last call, if anything.
    fn more(&mut self) -> Option<String> {
        let all = self.r.ctl.take_added();
        if !all.is_empty() {
            self.pure = false;
            self.keep.clear();
            self.held = Some(all.join(" "));
        }
        let words = all.join(" ");
        (!all.is_empty()).then(|| format!("{} If you answer, answer in {}, the language they spoke just now.", went_on(&self.r.heard_as(&words)), crate::spoken::answer_language(&words)))
    }

    fn no_terminal(&mut self) -> Result<(), Halt> {
        let target = self.r.target;
        if self.r.desk.is_terminal(target) {
            return Err(Halt::Failed("Serene never uses the keyboard in a terminal. Tell the person".into()));
        }
        Ok(())
    }

    /// The window at this spot and what's there, if Serene can tell.
    fn under(&mut self, (x, y): (i32, i32)) -> Result<(Window, Option<Found>), Halt> {
        // It can be a menu or the desktop, so it doesn't have to be in front yet.
        let w = self.r.desk.window_at(x, y);
        self.r.desk.check(w).map_err(Halt::Failed)?;
        let mut seen = self.r.desk.at(w, x, y).map_err(Halt::Failed)?;
        if let Some(f) = &mut seen {
            f.name = f.name.trim().into();
        }
        Ok((w, seen))
    }

    /// Shows the spot, asks if needed, and makes sure it's still the same thing.
    fn aim(&mut self, spot: (i32, i32), fresh: bool, question: impl FnOnce(&mut Self, Window, Option<&Found>) -> Option<Question>) -> Result<(), Halt> {
        self.r.checkpoint()?;
        if fresh && self.r.desk.changed(spot.0, spot.1) {
            return Err(Halt::Failed(MOVED.into()));
        }
        let (w, seen) = self.under(spot)?;
        let rect = seen.as_ref().map(|f| f.rect).unwrap_or_default();
        // A whole page or a long list isn't what's being clicked.
        let close = rect.w > 0 && rect.h > 0 && rect.h < self.area.h / 3 && (rect.w < self.area.w / 2 || rect.h < self.area.h / 12);
        let rect = if close { rect } else { Rect { x: spot.0 - 18, y: spot.1 - 18, w: 36, h: 36 } };
        self.r.desk.mark(&Found { rect, ..Default::default() });
        self.r.ctl.wait(self.r.time.show)?;
        let q = question(self, w, seen.as_ref());
        if q.is_some() {
            self.ask(q)?;
            // The bar had the keyboard for the question.
            self.r.ready()?;
        }
        self.r.checkpoint()?;
        let (now, there) = self.under(spot)?;
        if now != w || there.map(|f| f.name) != seen.map(|f| f.name) {
            return Err(Halt::Failed(MOVED.into()));
        }
        self.r.checkpoint()?;
        Ok(())
    }

    fn click(&mut self, s: &Step, spot: (i32, i32), kind: ClickKind, fresh: bool) -> Result<(), Halt> {
        if let Some(known) = self.known_at(spot) {
            return self.click_known(s, kind, known, fresh);
        }
        let effect = s.effect;
        // An icon's name can give a reason to ask, and never takes one away.
        let named = self.icon_at(spot).map(|i| i.name.clone()).filter(|n| !n.is_empty());
        self.aim(spot, fresh, |me, _, seen| {
            let icon = named.map(|name| Found { name, ..seen.cloned().unwrap_or_default() }).filter(|_| seen.is_none_or(|f| f.name.is_empty()));
            icon.and_then(|i| click_question(Some(&i), effect, me.r.mode)).or_else(|| click_question(seen, effect, me.r.mode))
        })?;
        self.r.desk.click_at(spot.0, spot.1, kind).map_err(Halt::Failed)?;
        self.r.typed.clear();
        self.r.follow()
    }

    /// What in the last list this spot means: the thing, how far across it the spot
    /// is, and whether that's its middle, which is the place the list gives.
    fn known_at(&self, (x, y): (i32, i32)) -> Option<(Found, (f32, f32), bool)> {
        // Places were rounded to the pixels the AI counts in.
        let near = 2 + (self.area.w.max(self.area.h) as f32 / LONGEST).ceil() as i32;
        let middle = |r: Rect| (r.x + r.w / 2 - x).abs() <= near && (r.y + r.h / 2 - y).abs() <= near;
        let holds = |r: Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h && r.h < self.area.h / 3;
        let least = |f: &&Found| f.rect.w as i64 * f.rect.h as i64;
        let exact = self.known.iter().filter(|f| middle(f.rect)).min_by_key(least);
        let f = exact.or_else(|| self.known.iter().filter(|f| holds(f.rect)).min_by_key(least))?;
        let part = if exact.is_some() { (0.5, 0.5) } else { ((x - f.rect.x) as f32 / f.rect.w as f32, (y - f.rect.y) as f32 / f.rect.h as f32) };
        Some((f.clone(), part, exact.is_some()))
    }

    /// Clicks this thing where it is now. Pages go on moving while the AI thinks, and
    /// planning again takes seconds, so only the thing itself has to be the same.
    fn click_known(&mut self, s: &Step, kind: ClickKind, (f, part, exact): (Found, (f32, f32), bool), fresh: bool) -> Result<(), Halt> {
        let mut agreed: Option<String> = None;
        let (mut last, mut lively): (Option<((i32, i32), Vec<u8>)>, usize) = (None, 0);
        for i in 0..12 {
            self.r.checkpoint()?;
            let Some(now) = self.r.desk.whereabouts(self.front, &f) else {
                self.r.ctl.wait(self.r.time.settle)?;
                continue;
            };
            let at = part_of(now.rect, part);
            // After steps of its own, such as scrolling, it's no wonder that it moved.
            if (fresh && part_of(f.rect, part) != at) || last.as_ref().is_some_and(|(spot, _)| *spot != at) {
                self.jumpy = Some(self.front);
            }
            if self.within(Rect { x: at.0, y: at.1, w: 0, h: 0 }).is_none() {
                return Err(Halt::Failed(format!("“{}” has moved out of the window, so nothing was clicked", now.name.trim())));
            }
            // Menus are windows as well. But it has to be the same app.
            let w = self.r.desk.window_at(at.0, at.1);
            self.r.desk.check(w).map_err(Halt::Failed)?;
            let seen = self.r.desk.at(self.front, at.0, at.1).map_err(|_| Halt::Failed("another window is in the way, so nothing was clicked".into()))?;
            let name = seen.as_ref().map(|t| t.name.trim().to_string()).unwrap_or_default();
            let inside = |r: Rect| r.w > 0 && r.x >= now.rect.x && r.y >= now.rect.y && r.x + r.w <= now.rect.x + now.rect.w && r.y + r.h <= now.rect.y + now.rect.h;
            let it = seen.as_ref().is_some_and(|t| (!now.id.is_empty() && t.id == now.id) || alike(&t.name, &now.name) || inside(t.rect));
            // Something else is there. It may only be passing. If it stays, it was part
            // of what the AI saw, unless that spot looks different now.
            if (!it && i < 2) || ((!it || !exact) && fresh && self.r.desk.changed(at.0, at.1)) {
                self.r.ctl.wait(self.r.time.settle)?;
                continue;
            }
            // Browsers tell late that something moved, but the screen shows it at once.
            // So both have to be the same as a moment ago.
            let look = self.r.desk.glimpse(part_around(now.rect, at));
            let (stays, same) = last.as_ref().map_or((false, false), |(spot, was)| (*spot == at, !differs(was, &look)));
            lively += (stays && !same) as usize;
            last = Some((at, look));
            if !agreed.as_ref().is_some_and(|a| alike(a, &name)) {
                if agreed.is_none() {
                    self.r.desk.mark(&now);
                }
                let q = if self.harmless && self.r.mode != AskMode::Always { None } else { click_question(seen.as_ref(), s.effect, self.r.mode) };
                if q.is_some() {
                    self.ask(q)?;
                    // The bar had the keyboard for the question.
                    self.r.ready()?;
                    last = None;
                }
                agreed = Some(name);
                self.r.ctl.wait(self.r.time.show)?;
                continue;
            }
            // Between the last look and the press it can jump once more. Windows can press
            // it wherever it is. That's only for here: fewer pages understand it.
            if it && exact && kind == ClickKind::Single && self.jumpy == Some(self.front) {
                if let Ok(same) = self.r.desk.again(self.front, &now) {
                    self.r.checkpoint()?;
                    self.r.desk.click(self.front, &same).map_err(Halt::Failed)?;
                    self.r.typed.clear();
                    return self.r.follow();
                }
            }
            // Some buttons have a picture in them that never holds still.
            if !stays || (!same && lively < 3) {
                self.r.ctl.wait(self.r.time.settle)?;
                continue;
            }
            self.r.checkpoint()?;
            self.r.desk.click_at(at.0, at.1, kind).map_err(Halt::Failed)?;
            self.r.typed.clear();
            return self.r.follow();
        }
        Err(Halt::Failed(MOVED.into()))
    }

    /// Clicks a place that has no name.
    fn aimed(&mut self, s: &Step, spot: (i32, i32)) -> Result<(), Halt> {
        self.aim(spot, false, |_, _, _| None)?;
        self.r.desk.click_at(spot.0, spot.1, ClickKind::Single).map_err(Halt::Failed)?;
        let _ = s;
        self.r.follow()
    }

    fn drag(&mut self, s: &Step, from: (i32, i32), to: (i32, i32), fresh: bool) -> Result<(), Halt> {
        let effect = s.effect;
        self.aim(from, fresh, |me, w, seen| {
            let name = seen.map_or("", |f| &f.name);
            let title = if name.is_empty() { "Drag this?".into() } else { format!("Drag “{name}”?") };
            // In a folder, dragging moves files.
            let effect = if effect == Effect::None && me.r.desk.holds_files(w) { Effect::Move } else { effect };
            let always = (me.r.mode == AskMode::Always).then(|| Question { title: title.clone(), detail: String::new(), yes: "Allow".into(), no: "Don’t drag".into(), danger: false });
            declared(effect, &title).or(always)
        })?;
        self.r.desk.drag(from, to).map_err(Halt::Failed)?;
        self.r.follow()
    }

    fn key_question(&mut self, c: Chord, effect: Effect) -> Option<Question> {
        if let Some(q) = declared(effect, &format!("Press {}?", c.label())) {
            return Some(q);
        }
        let plain = !c.ctrl && !c.alt && !c.win;
        let target = self.r.target;
        if self.r.mode == AskMode::WhenItMatters && plain && matches!(c.key, Key::Enter | Key::Space | Key::Delete) {
            if self.r.desk.is_editor(target) {
                return None;
            }
            let name = self.r.desk.focused().unwrap_or_default().to_lowercase();
            // Searching a page sends nothing to anybody. Outside a browser it
            // isn't safe: the Start menu and File Explorer run what's typed.
            let search = ["search", "address", "find", "url"].iter().any(|w| name.contains(w));
            if search && c.key != Key::Delete && self.r.desk.is_browser(target) {
                return None;
            }
            // It presses the button that has the keyboard, so that one decides, as for a
            // click. In a text box it sends or searches, and that's what they asked for.
            if c.key != Key::Delete && !name.trim().is_empty() && self.r.desk.on_button() {
                let q = review(&Command::ClickHere(ClickKind::Single), Some(&name), self.r.mode).filter(|_| !unreadable(&name));
                return q.map(|q| Question { title: format!("Press {}?", c.label()), ..q });
            }
        }
        // The Start menu and File Explorer run what's written in their boxes.
        if self.r.mode == AskMode::WhenItMatters && c.key == Key::Enter && plain && !self.r.desk.is_browser(target) {
            let name = self.r.desk.focused().unwrap_or_default().to_lowercase();
            if ["search box", "address"].iter().any(|w| name.contains(w)) {
                return declared(Effect::Run, &format!("Press {}?", c.label()));
            }
        }
        review(&Command::Press(c), None, self.r.mode)
    }
}

/// A small part of this thing, around the spot.
fn part_around(r: Rect, (x, y): (i32, i32)) -> Rect {
    let (left, top) = ((x - 60).max(r.x), (y - 20).max(r.y));
    Rect { x: left, y: top, w: (x + 60).min(r.x + r.w) - left, h: (y + 20).min(r.y + r.h) - top }
}

/// More than one dot in twenty looks different.
fn differs(a: &[u8], b: &[u8]) -> bool {
    let far = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 24)).count();
    a.len() != b.len() || far * 20 > a.len() / 4
}

/// The spot this far across, and always inside.
fn part_of(r: Rect, (x, y): (f32, f32)) -> (i32, i32) {
    let on = |from: i32, size: i32, part: f32| from + ((size as f32 * part) as i32).clamp(0, (size - 1).max(0));
    (on(r.x, r.w, x), on(r.y, r.h, y))
}

fn declared(effect: Effect, title: &str) -> Option<Question> {
    let (detail, danger) = match effect {
        // Told to send or to move something, so that's settled. Both can be put right again.
        Effect::None | Effect::Send | Effect::Move => return None,
        Effect::Pay => ("This could cost you money.", true),
        Effect::Delete => ("This could delete or lose something.", true),
        Effect::Run => ("This runs something on your PC.", false),
        Effect::Agree => ("This agrees to something or gives access.", false),
    };
    Some(Question { title: title.into(), detail: detail.into(), yes: if danger { "Do it" } else { "Allow" }.into(), no: "Don’t do it".into(), danger })
}

fn click_question(seen: Option<&Found>, effect: Effect, mode: AskMode) -> Option<Question> {
    let name = seen.map_or("", |f| &f.name);
    let title = if name.is_empty() { "Click here?".to_string() } else { format!("Click “{name}”?") };
    let local = review(&Command::ClickHere(ClickKind::Single), Some(name), mode);
    // A headline such as “How to send a letter to a friend” isn't a Send button,
    // and a drawing has no name at all. The AI knows what those are, and says so
    // if they delete or pay. Where Serene can't make out anything at all, it asks.
    let content = mode == AskMode::WhenItMatters && seen.is_some() && (name.is_empty() || name.split_whitespace().count() > 5 || unreadable(name));
    match (local, declared(effect, &title)) {
        (Some(l), Some(d)) => Some(if l.danger { l } else { d }),
        (Some(l), None) => (!content).then_some(l),
        (None, d) => d,
    }
}

fn aloud(language: &str) -> String {
    match language {
        _ if !ALOUD.load(std::sync::atomic::Ordering::Relaxed) => String::new(),
        "Malayalam" | "Hindi" => format!(" A voice reads your answer out loud: write every word of it in {language} letters, names and English words too, never letters of a third language, and numbers as words. One or two short sentences, the way people talk."),
        _ => " A voice reads your answer out loud: one or two short sentences, the way people talk, without web addresses.".into(),
    }
}

/// What the memory calls what's in front: the program, or the website if it's one that
/// everybody knows. Any other page, a private window and chats aren't remembered: their
/// names could say too much.
fn app_key(view: &View) -> Option<String> {
    let title = view.title.to_lowercase();
    let secret = ["inprivate", "incognito", "private browsing", "private window"].iter().any(|w| title.contains(w));
    let app = view.app.trim().to_lowercase();
    let chats = ["whatsapp", "telegram", "unigram", "messenger", "signal", "discord", "slack", "teams"];
    let key = if view.page.is_some() {
        let known: Vec<String> = crate::site::all_known().map(|n| n.to_lowercase()).collect();
        format!("site {}", crate::site::parts_of(&view.title).into_iter().rev().find(|p| known.contains(p))?)
    } else {
        app
    };
    (!secret && !key.is_empty() && !chats.iter().any(|c| key.contains(c))).then_some(key)
}

/// The word a site's tab has in its title: amazon for amazon.in, flipkart for
/// www.flipkart.com/search. Only for addresses: a name alone can be an app.
fn site_word(name: &str) -> Option<String> {
    if name.starts_with("mailto:") || !name.contains('.') {
        return None;
    }
    let host = name.split("://").last()?.split(['/', '?', '#']).next()?.to_lowercase();
    host.split('.').find(|p| *p != "www" && *p != "m" && p.len() > 2).map(String::from)
}

fn doing(a: &Act) -> String {
    match a {
        Act::Open(n) => format!("Opening {n}"),
        Act::Hover => "Pointing".into(),
        Act::Click(_) => "Clicking".into(),
        Act::Drag(_) => "Dragging".into(),
        Act::Scroll(_) => "Scrolling".into(),
        Act::Press(c) => format!("Pressing {}", c.label()),
        Act::Type(_) => "Typing".into(),
        Act::Label(_) => "Showing you".into(),
        Act::Copy => "Copying a picture".into(),
        Act::Wait => "Waiting".into(),
        Act::ShowTab(_) => "Switching tabs".into(),
        Act::CloseWindow(n) => format!("Closing {n}"),
        Act::CloseOthers(_) => "Closing the other tabs".into(),
        Act::Message { to, .. } => format!("Writing to {to}"),
        Act::AddToCart(_) => "Shopping".into(),
        Act::Look => "Taking a look".into(),
        Act::Called(name) => format!("Remembering “{name}”"),
        Act::Always => "Remembering".into(),
        Act::Pc(p) => match p {
            Pc::Volume(_) => "Changing the volume",
            Pc::Brightness(_) => "Changing the brightness",
            Pc::Lock => "Locking the PC",
            Pc::Status => "Checking this PC",
            Pc::Weather(_) => "Checking the weather",
            Pc::Remind { .. } => "Setting a reminder",
            Pc::Reminders | Pc::Unremind(_) => "Looking at your reminders",
            Pc::Remember(_) => "Remembering that",
            Pc::Forget(_) => "Forgetting that",
        }
        .into(),
        Act::CloseTabs(n) if n.len() == 1 => "Closing a tab".into(),
        Act::CloseTabs(n) => format!("Closing {} tabs", n.len()),
    }
}

impl<D: Desktop> Crew for Flight<'_, D> {
    fn act(&mut self, steps: &[Step], last: bool) -> Result<Seen, Halt> {
        self.rounds += 1;
        if self.rounds > MOST_ROUNDS {
            return Err(Halt::Failed("That’s taking a lot of steps, so I stopped. Say “carry on” if I should.".into()));
        }
        if steps.is_empty() || steps.iter().filter(|s| !matches!(s.act, Act::Called(_) | Act::Always)).count() > MOST_STEPS {
            return self.look(format!("Nothing was done. Send 1 to {MOST_STEPS} steps."));
        }
        self.held = None;
        self.r.checkpoint()?;
        if let Some(more) = self.more() {
            let seen = self.look(format!("{HELD}{more}"))?;
            self.say("Thinking");
            return Ok(Seen { ok: false, ..seen });
        }
        // The person may have gone somewhere else while the AI was thinking.
        let now = self.r.desk.foreground();
        let anywhere = steps.iter().all(|s| matches!(&s.act, Act::Pc(_) | Act::Always) || matches!(s.act, Act::Press(c) if c.key.media()));
        if !anywhere && now != Window(0) && !self.r.desk.is_ours(now) && now != self.front {
            return self.look("Nothing was done, because another window came to the front. Look again.".into());
        }
        let (mut text, mut fresh, mut ok) = (String::from("Done."), true, true);
        for (i, s) in steps.iter().enumerate() {
            if i > 0 && self.r.ctl.has_added() {
                ok = false;
                text = format!("Only the first {i} steps were done.");
                break;
            }
            if !matches!(s.act, Act::Called(_) | Act::Always) {
                self.n += 1;
                self.say(&doing(&s.act));
            }
            // Before it's done: a menu that was clicked is gone afterwards.
            let trace = self.trace(s);
            match self.step(s, fresh) {
                Ok(()) => {
                    self.pure &= trace.is_some();
                    self.way.extend(trace.flatten());
                    self.acted |= !matches!(s.act, Act::Wait | Act::Look | Act::Called(_) | Act::Always);
                    fresh &= matches!(s.act, Act::Wait | Act::Label(_) | Act::Copy | Act::Look | Act::Called(_) | Act::Always | Act::Pc(_))
                }
                Err(Halt::Failed(why)) => {
                    ok = false;
                    text = format!("Step {} didn’t work: {}.", i + 1, why.trim_end_matches('.'));
                    if i + 1 < steps.len() {
                        text += " The steps after it were not done.";
                    }
                    break;
                }
                Err(stop) => return Err(stop),
            }
        }
        if let Some(told) = self.told.take() {
            text += &format!(" {told}");
        }
        if let Some(more) = self.more() {
            text += &more;
            ok = false;
            // These steps were done, so there's nothing to do over.
            self.held = None;
        }
        if last && ok && !self.wants {
            return Ok(Seen { text, ok, ..Default::default() });
        }
        // A link or a search takes a moment before anything changes.
        let loads = |s: &Step| matches!(s.act, Act::Open(_) | Act::Click(_)) || matches!(s.act, Act::Press(c) if c.key == Key::Enter);
        let slow = steps.iter().rev().take(2).any(loads) && self.r.desk.is_browser(self.r.target);
        self.settle(if slow { 3 } else { 0 }, 8)?;
        if self.wait_for_sites(steps)? {
            text += " A page that was just opened may still be loading, and has no name yet then. Its tab is in the list.";
        }
        if let Some(name) = self.r.desk.focused().filter(|n| !n.trim().is_empty()) {
            text += &format!(" The keyboard is in “{}”.", name.chars().take(60).collect::<String>());
            if let Some(t) = self.r.desk.written().filter(|t| !t.trim().is_empty()) {
                text += &format!(" Written there: “{}”.", t.chars().take(1500).collect::<String>());
            }
        }
        let seen = self.look(text)?;
        self.say("Checking the result");
        Ok(Seen { ok, ..seen })
    }

    fn say(&mut self, text: &str) {
        (self.r.emit)(Event::Step { n: self.n, total: 0, text: text.into() });
    }
}

#[cfg(test)]
#[path = "pilot_tests.rs"]
mod tests;
