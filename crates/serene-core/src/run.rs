//! Runs the steps of a request, one at a time, and checks the target right
//! before each one.
use crate::assist::{Picture, View};
use crate::command::{Chord, ClickKind, Command, Frame};
use crate::control::{Control, Halt};
use crate::review::{review, AskMode, Question};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Window(pub isize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A button, link or field in another app.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Found {
    pub id: Vec<i32>,
    pub name: String,
    pub role: i32,
    pub rect: Rect,
}

impl Found {
    fn same(&self, other: &Found) -> bool {
        self.id == other.id && self.name == other.name && self.role == other.role
    }
}

pub type Try<T> = Result<T, String>;

/// The same name, except for numbers that count up.
pub(crate) fn alike(a: &str, b: &str) -> bool {
    let plain = |t: &str| t.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect::<String>();
    a.trim() == b.trim() || (!plain(a).is_empty() && plain(a) == plain(b))
}

/// A browser tab, and whether it's the one its window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub window: Window,
    pub found: Found,
    pub shows: bool,
}

/// Everything Serene can do to a computer. Nothing else is possible.
pub trait Desktop {
    fn foreground(&mut self) -> Window;
    fn is_ours(&mut self, w: Window) -> bool;
    fn activate(&mut self, w: Window) -> Try<()>;
    /// Says why this window can't be controlled, for example because it runs as administrator.
    fn check(&mut self, w: Window) -> Try<()>;
    fn open(&mut self, name: &str) -> Try<String>;
    fn find(&mut self, w: Window, name: &str) -> Try<Found>;
    fn pointer(&mut self) -> (i32, i32);
    fn at(&mut self, w: Window, x: i32, y: i32) -> Try<Option<Found>>;
    /// Shows where Serene is looking or about to click.
    fn mark(&mut self, f: &Found);
    fn click(&mut self, w: Window, f: &Found) -> Try<()>;
    fn click_at(&mut self, x: i32, y: i32, kind: ClickKind) -> Try<()>;
    fn scroll(&mut self, w: Window, amount: i32) -> Try<()>;
    fn press(&mut self, c: Chord) -> Try<()>;
    /// Minimizes, maximizes or closes it, as its own buttons would.
    fn frame(&mut self, w: Window, f: Frame) -> Try<()>;
    fn type_char(&mut self, c: char) -> Try<()>;
    fn label(&mut self, text: &str);
    fn search(&mut self, query: &str, browser: Option<&str>) -> Try<String>;
    fn visit(&mut self, address: &str, browser: Option<&str>) -> Try<String>;
    fn is_browser(&mut self, w: Window) -> bool;
    /// Opens the next thing anew, even if it's open already.
    fn fresh(&mut self) {}
    /// The window the last opening switched to, if what they wanted was open.
    fn switched(&mut self) -> Option<Window> {
        None
    }
    /// Shows another page in the tab that's in front.
    fn go(&mut self, _: Window, _address: &str) -> bool {
        false
    }
    /// The tabs of a window from left to right, and whether it's the one that shows.
    fn tabs(&mut self, _: Window) -> Vec<(Found, bool)> {
        vec![]
    }
    /// The tabs of every browser window, the front window first.
    fn all_tabs(&mut self) -> Vec<Tab> {
        let w = self.foreground();
        if !self.is_browser(w) {
            return vec![];
        }
        self.tabs(w).into_iter().map(|(found, shows)| Tab { window: w, found, shows }).collect()
    }
    /// Does this through Windows, and says what came of it.
    fn pc(&mut self, _: &crate::notes::Pc) -> Try<String> {
        Err("that doesn’t work here".into())
    }
    /// The time, and what they asked to remember.
    fn notes(&mut self) -> String {
        String::new()
    }
    /// What was learned about the apps, if it may learn.
    fn memory(&mut self) -> Option<&mut crate::memory::Memory> {
        None
    }
    /// The open app window nearest the front, other than Serene's.
    fn top_window(&mut self) -> Option<Window> {
        None
    }
    /// The titles of the other open windows, from front to back.
    fn titles(&mut self) -> Vec<String> {
        vec![]
    }
    /// What the apps on this PC are called.
    fn app_names(&mut self) -> Vec<String> {
        vec![]
    }
    /// Brings a window to the front that has come since the last opening. Windows
    /// leaves new ones in the back now and then.
    fn raise_new(&mut self) -> bool {
        false
    }
    /// The open window with this title, or of the app with this name.
    fn window_called(&mut self, _name: &str) -> Option<(Window, String)> {
        None
    }
    /// Every open window by its title, browsers as well.
    fn open_titles(&mut self) -> Vec<String> {
        self.titles()
    }
    /// Brings this window to the front. `false` if it's gone or Windows doesn't let it.
    fn to_front(&mut self, w: Window) -> bool {
        self.foreground() == w || self.activate(w).is_ok()
    }
    /// Shows this tab. `true` only if it surely shows now.
    fn show_tab(&mut self, _: Window, _: &Found) -> bool {
        false
    }
    /// Ctrl+T opens a tab here.
    fn has_tabs(&mut self, w: Window) -> bool;
    /// The address of the page in front, as the browser shows it.
    fn address(&mut self, _: Window) -> Option<String> {
        None
    }
    /// Did the person press a mouse button since the last time this was asked?
    fn clicked(&mut self) -> bool {
        false
    }
    /// What's written in a text box.
    fn text_in(&mut self, _: Window, _: &Found) -> Option<String> {
        None
    }
    /// The same control again, if it's still there.
    fn again(&mut self, w: Window, f: &Found) -> Try<Found>;
    /// What this small part of the screen looks like, four bytes for each dot.
    fn glimpse(&mut self, _: Rect) -> Vec<u8> {
        vec![]
    }
    /// Where this is now. Pages move while they load, and names such as “Like 10” change.
    fn whereabouts(&mut self, w: Window, f: &Found) -> Option<Found> {
        let it = |n: &Found| !f.id.is_empty() && n.id == f.id && n.role == f.role && alike(&n.name, &f.name);
        // Mostly it's still in the same place, and asking for that is much quicker.
        if let Some(n) = self.at(w, f.rect.x + f.rect.w / 2, f.rect.y + f.rect.h / 2).ok().flatten().filter(|n| it(n)) {
            return Some(n);
        }
        let all: Vec<Found> = self.view(w).ok()?.items.into_iter().map(|i| i.found).collect();
        if let Some(n) = all.iter().find(|n| it(n)) {
            return Some(n.clone());
        }
        // A page that was drawn again has new ids. Then only a name nobody else has will do.
        let mut same = all.into_iter().filter(|n| n.role == f.role && n.name == f.name);
        same.next().filter(|_| same.next().is_none())
    }
    /// What the local AI gets to know about a window.
    fn view(&mut self, w: Window) -> Try<View>;
    /// A picture of this window only, never the whole screen.
    fn picture(&mut self, w: Window) -> Try<Picture>;
    /// Text typed here can run programs.
    fn is_terminal(&mut self, w: Window) -> bool;

    // The rest is only for an AI that can see.

    /// Remembers how this window looks now, for [`Desktop::changed`], and says where
    /// it is. Nothing leaves the PC.
    fn screen(&mut self, _: Window) -> Try<Rect> {
        Err("I can’t see the screen here.".into())
    }
    /// A picture of what [`Desktop::screen`] last saw: that window and nothing else.
    fn shown(&mut self) -> Try<Picture> {
        Err("I can’t see the screen here.".into())
    }
    /// What's written where the keyboard is. Never a password.
    fn written(&mut self) -> Option<String> {
        None
    }
    /// Does this spot look different from the last picture of the screen?
    fn changed(&mut self, _x: i32, _y: i32) -> bool {
        false
    }
    fn window_at(&mut self, _x: i32, _y: i32) -> Window {
        self.foreground()
    }
    fn hover(&mut self, _x: i32, _y: i32) -> Try<()> {
        Err("I can’t do that here.".into())
    }
    fn drag(&mut self, _from: (i32, i32), _to: (i32, i32)) -> Try<()> {
        Err("I can’t do that here.".into())
    }
    fn scroll_at(&mut self, w: Window, _at: Option<(i32, i32)>, amount: i32) -> Try<()> {
        self.scroll(w, amount)
    }
    /// Did the screen change since the last time this was asked? `true` the first time.
    fn moving(&mut self, _first: bool) -> bool {
        false
    }
    /// Is this window the app with that name?
    fn shows(&mut self, _: Window, _name: &str) -> bool {
        false
    }
    /// Puts this part of the screen on the clipboard.
    fn copy(&mut self, _: Rect) -> Try<()> {
        Err("I can’t do that here.".into())
    }
    /// The name of what has the keyboard.
    fn focused(&mut self) -> Option<String> {
        None
    }
    /// The keyboard is on something to press or to pick, and surely not in a text box.
    fn on_button(&mut self) -> bool {
        false
    }
    fn in_password(&mut self) -> bool {
        false
    }
    /// A place for writing, where Enter only starts a new line.
    fn is_editor(&mut self, _: Window) -> bool {
        false
    }
    /// A folder or the desktop, where dragging moves files.
    fn holds_files(&mut self, _: Window) -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Step { n: usize, total: usize, text: String },
    Ask(Question),
    Paused,
    Done(String),
    Stopped(String),
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct Timing {
    pub answer: Duration,
    pub settle: Duration,
    pub open: Duration,
    pub key: Duration,
    pub show: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        let ms = Duration::from_millis;
        Timing { answer: ms(24_000), settle: ms(180), open: ms(8_000), key: ms(8), show: ms(300) }
    }
}

pub(crate) struct Runner<'a, D: Desktop> {
    pub desk: &'a mut D,
    pub ctl: &'a Control,
    pub emit: &'a mut dyn FnMut(Event),
    pub target: Window,
    pub mode: AskMode,
    pub time: Timing,
    /// What was typed since the last click, so a question about sending can show it.
    pub typed: Vec<String>,
}

/// `target` is the window the person was using before they opened the bar.
/// The caller has already called [`Control::begin`].
pub fn run<D: Desktop>(
    steps: &[Command],
    target: Window,
    desk: &mut D,
    ctl: &Control,
    mode: AskMode,
    time: Timing,
    emit: &mut dyn FnMut(Event),
) {
    let mut r = Runner { desk, ctl, emit: &mut *emit, target, mode, time, typed: vec![] };
    let mut last = Ok(String::new());
    for (i, step) in steps.iter().enumerate() {
        (r.emit)(Event::Step { n: i + 1, total: steps.len(), text: step.doing() });
        // New words go in a new document, never into one that's open.
        if matches!((step, steps.get(i + 1)), (Command::Open(n), Some(Command::Type(_))) if writes(n)) {
            r.desk.fresh();
        }
        last = r.step(step, i + 1 < steps.len());
        if last.is_err() {
            break;
        }
    }
    finish(ctl, emit, last);
}

/// Frees the bar and says how it ended.
pub fn finish(ctl: &Control, emit: &mut dyn FnMut(Event), last: Result<String, Halt>) {
    // Free the bar before telling it, so the next request can start at once.
    ctl.end();
    emit(match last {
        Ok(text) => Event::Done(text),
        Err(Halt::Stopped) => Event::Stopped("Stopped.".into()),
        Err(Halt::Declined) => Event::Stopped("Okay, I didn’t do that.".into()),
        Err(Halt::NoAnswer) => Event::Stopped("No answer, so I didn’t do it.".into()),
        Err(Halt::Failed(why)) => Event::Failed(why),
    });
}

/// Other apps ask about unsaved work themselves. A terminal just ends what runs in it.
fn terminal(what: &str) -> Question {
    Question { title: format!("Close {what}?"), detail: "What’s still running or unsaved could be lost.".into(), yes: "Close it".into(), no: "Keep it open".into(), danger: true }
}

/// Apps where typing changes a document.
fn writes(app: &str) -> bool {
    let a = app.to_lowercase();
    a.split(' ').any(|w| ["notepad", "word", "wordpad", "excel", "powerpoint", "onenote"].contains(&w.trim_end_matches('+')))
}

pub(crate) const SWITCHED: &str = "You switched windows, so I stopped.";

impl<D: Desktop> Runner<'_, D> {
    pub fn checkpoint(&mut self) -> Result<bool, Halt> {
        let emit = &mut *self.emit;
        self.ctl.checkpoint(|| emit(Event::Paused))
    }

    /// Every input goes through here first: Stop, pause, then “is this still the right window?”
    pub fn ready(&mut self) -> Result<(), Halt> {
        loop {
            self.checkpoint()?;
            if self.target == Window(0) {
                return Err(Halt::Failed("Click the window you want to use first, then ask again.".into()));
            }
            let now = self.desk.foreground();
            if now == self.target {
                return Ok(());
            }
            // The bar takes the focus while you type or answer. Give it back.
            if now != Window(0) && !self.desk.is_ours(now) {
                return Err(Halt::Failed(SWITCHED.into()));
            }
            self.desk.activate(self.target).map_err(Halt::Failed)?;
            let mut tries = 0;
            while self.desk.foreground() != self.target {
                tries += 1;
                if tries > 20 {
                    return Err(Halt::Failed(SWITCHED.into()));
                }
                self.ctl.wait(Duration::from_millis(15))?;
            }
            // Go around again: a key or Stop may have come in while the window changed.
        }
    }

    pub fn controllable(&mut self) -> Result<(), Halt> {
        self.ready()?;
        self.desk.check(self.target).map_err(Halt::Failed)
    }

    fn ask(&mut self, step: &Command, control: Option<&str>) -> Result<(), Halt> {
        let in_terminal = crate::review::closes(step) && self.desk.is_terminal(self.target);
        let Some(q) = review(step, control, self.mode).or_else(|| in_terminal.then(|| terminal("this window"))) else { return Ok(()) };
        let emit = &mut *self.emit;
        self.ctl.ask(self.time.answer, || emit(Event::Ask(q)))
    }

    /// A click or a shortcut may open a window. Carry on in that one.
    pub fn follow(&mut self) -> Result<(), Halt> {
        self.ctl.wait(self.time.settle)?;
        let now = self.desk.foreground();
        if now != Window(0) && !self.desk.is_ours(now) {
            self.target = now;
        }
        Ok(())
    }

    pub fn step(&mut self, step: &Command, more: bool) -> Result<String, Halt> {
        let fail = Halt::Failed;
        match step {
            Command::Open(name) => {
                self.checkpoint()?;
                let before = self.desk.foreground();
                let opened = self.desk.open(name).map_err(fail)?;
                if more {
                    self.opened(before, &opened)?;
                }
                Ok(self.how(&opened))
            }
            Command::CloseApp(name) => {
                self.checkpoint()?;
                let (w, q) = self.to_close(name)?;
                if let Some(q) = q {
                    let emit = &mut *self.emit;
                    self.ctl.ask(self.time.answer, || emit(Event::Ask(q)))?;
                }
                self.close_window(w, name)?;
                let now = self.desk.foreground();
                if self.target == w && !self.desk.is_ours(now) {
                    self.target = now;
                }
                Ok(format!("Closed {name}"))
            }
            Command::Label(text) => {
                self.checkpoint()?;
                self.desk.label(text);
                Ok("The label is on your screen.".into())
            }
            Command::Point(name) => {
                self.controllable()?;
                let f = self.desk.find(self.target, name).map_err(fail)?;
                self.ready()?;
                self.desk.mark(&f);
                Ok(format!("{} is marked.", f.name))
            }
            Command::ClickNamed(name) => {
                self.controllable()?;
                let seen = self.desk.find(self.target, name).map_err(fail)?;
                self.click(step, seen, |d, w| d.find(w, name))
            }
            Command::ClickItem(f) => {
                self.controllable()?;
                let seen = self.desk.again(self.target, f).map_err(fail)?;
                self.click(step, seen, |d, w| d.again(w, f))
            }
            Command::PointItem(f) => {
                self.controllable()?;
                let f = self.desk.again(self.target, f).map_err(fail)?;
                self.ready()?;
                self.desk.mark(&f);
                Ok(format!("{} is marked.", f.name))
            }
            Command::Search { query, browser } => {
                self.checkpoint()?;
                let before = self.desk.foreground();
                if browser.is_none() && self.same_tab(&crate::site::results(query), crate::site::is_results)? {
                    return Ok(format!("Searched for {query}"));
                }
                let opened = self.desk.search(query, browser.as_deref()).map_err(fail)?;
                if more {
                    self.page_opened(before, &opened)?;
                }
                Ok(format!("Searched for {query}"))
            }
            Command::Visit { name, address, browser } => {
                self.checkpoint()?;
                let before = self.desk.foreground();
                let opened = self.desk.visit(address, browser.as_deref()).map_err(fail)?;
                if more {
                    self.page_opened(before, &opened)?;
                }
                Ok(if crate::site::is_draft(address) { format!("Opened {name}. What should it say?") } else { self.how(name) })
            }
            Command::Inside { site, query, browser } => {
                self.checkpoint()?;
                let before = self.desk.foreground();
                // Somebody who searches YouTube twice wants one tab, not two.
                if browser.is_none() && !site.chat() && self.same_tab(&site.search(query), |a| site.has(a))? {
                    return Ok(format!("Searched {} for {query}", site.name));
                }
                let opened = self.desk.visit(&site.search(query), browser.as_deref()).map_err(fail)?;
                if site.chat() {
                    self.hand_over(site, query, before, &opened)?;
                } else if more {
                    self.page_opened(before, &opened)?;
                }
                Ok(if site.chat() { format!("Opened {} with “{query}”", site.name) } else { format!("Searched {} for {query}", site.name) })
            }
            // In Word, for example, Ctrl+T does something else entirely.
            Command::Keys { doing: "Opening a tab", done, .. } if !self.desk.has_tabs(self.target) => {
                self.checkpoint()?;
                let before = self.desk.foreground();
                self.desk.fresh();
                let opened = self.desk.visit("https://www.google.com", None).map_err(fail)?;
                if more {
                    self.page_opened(before, &opened)?;
                }
                Ok(done.to_string())
            }
            Command::ClickHere(kind) => {
                let (x, y) = self.desk.pointer();
                self.controllable()?;
                let seen = self.desk.at(self.target, x, y).map_err(fail)?;
                self.ask(step, seen.as_ref().map(|f| f.name.as_str()))?;
                self.ready()?;
                let now = self.desk.at(self.target, x, y).map_err(fail)?;
                let same = match (&seen, &now) {
                    (Some(a), Some(b)) => a.same(b),
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    return Err(Halt::Failed("What’s under the pointer changed, so I didn’t click.".into()));
                }
                self.ready()?;
                self.desk.click_at(x, y, *kind).map_err(fail)?;
                self.follow()?;
                Ok("Clicked".into())
            }
            Command::Scroll(amount) => {
                self.controllable()?;
                let mut left = *amount;
                while left != 0 {
                    self.ready()?;
                    let notch = left.clamp(-120, 120);
                    self.desk.scroll(self.target, notch).map_err(fail)?;
                    left -= notch;
                    self.ctl.wait(self.time.key)?;
                }
                Ok(if *amount > 0 { "Scrolled down" } else { "Scrolled up" }.into())
            }
            Command::Keys { chord, done, .. } => {
                self.keys(step, *chord)?;
                Ok(done.to_string())
            }
            Command::Frame(f) => {
                self.controllable()?;
                self.ask(step, None)?;
                self.ready()?;
                self.desk.frame(self.target, *f).map_err(fail)?;
                if more {
                    self.follow()?;
                }
                Ok(match f {
                    Frame::Minimize => "Minimized it",
                    Frame::Maximize => "Maximized it",
                    // The app may still ask about unsaved work.
                    Frame::Close => "Asked the app to close",
                }
                .into())
            }
            Command::Press(chord) => {
                self.keys(step, *chord)?;
                Ok(format!("Pressed {}", chord.label()))
            }
            Command::Type(text) => {
                self.controllable()?;
                self.ask(step, None)?;
                self.write(text)?;
                Ok("Typed it".into())
            }
        }
    }

    /// Whoever calls this has asked first, if it had to.
    pub fn write(&mut self, text: &str) -> Result<(), Halt> {
        self.typed.push(text.into());
        self.desk.clicked();
        for (i, c) in text.chars().enumerate() {
            self.ready()?;
            // The keyboard may be in another box now, or in another chat.
            if self.desk.clicked() {
                return Err(Halt::Failed("You clicked while I was typing, so I stopped.".into()));
            }
            self.desk.type_char(c).map_err(Halt::Failed)?;
            // Windows rounds even a tiny wait up, so one for every letter is slow.
            if i % 4 == 3 {
                self.ctl.wait(self.time.key)?;
            }
        }
        self.ctl.wait(self.time.key)
    }

    fn click(&mut self, step: &Command, seen: Found, again: impl FnOnce(&mut D, Window) -> Try<Found>) -> Result<String, Halt> {
        self.ready()?;
        self.desk.mark(&seen);
        self.ctl.wait(self.time.show)?;
        self.ask(step, Some(&seen.name))?;
        self.ready()?;
        // Look again right before the click. It may have moved or changed.
        let now = again(self.desk, self.target).map_err(Halt::Failed)?;
        if !now.same(&seen) {
            return Err(Halt::Failed(format!("{} changed, so I didn’t click.", seen.name)));
        }
        self.ready()?;
        self.desk.click(self.target, &now).map_err(Halt::Failed)?;
        self.typed.clear();
        self.follow()?;
        Ok(format!("Clicked {}", now.name))
    }

    fn keys(&mut self, step: &Command, chord: Chord) -> Result<(), Halt> {
        // The volume has nothing to do with any window.
        if chord.key.media() {
            self.checkpoint()?;
            self.ask(step, None)?;
            self.checkpoint()?;
            return self.desk.press(chord).map_err(Halt::Failed);
        }
        self.controllable()?;
        self.ask(step, None)?;
        self.ready()?;
        self.desk.press(chord).map_err(Halt::Failed)?;
        self.follow()
    }

    /// ChatGPT sometimes opens without the question, or leaves it unsent. This
    /// waits to see, and only steps in when it's sure the question didn't go.
    fn hand_over(&mut self, site: &crate::site::Site, query: &str, before: Window, browser: &str) -> Result<(), Halt> {
        match self.page_opened(before, browser) {
            Err(Halt::Failed(_)) => return Ok(()),
            other => other?,
        }
        let tick = Duration::from_millis(400);
        let (mut waited, mut lost, mut unsent) = (Duration::ZERO, 0, 0);
        while waited < self.time.open {
            self.checkpoint()?;
            self.ctl.wait(tick)?;
            waited += tick;
            // You've moved on, so leave it.
            if self.desk.foreground() != self.target {
                return Ok(());
            }
            let Some(address) = self.desk.address(self.target).filter(|a| site.has(a)) else { continue };
            // A conversation has an address of its own.
            if address.contains("/c/") || address.contains("/chat/") {
                return Ok(());
            }
            let view = self.desk.view(self.target).unwrap_or_default();
            let Some(field) = view.items.iter().rfind(|i| i.kind == "text box" && view.on_page(i)).map(|i| i.found.clone()) else { continue };
            let Some(text) = self.desk.text_in(self.target, &field) else { continue };
            let text = text.trim();
            if text == query.trim() {
                unsent += 1;
            } else if (text.is_empty() || text == field.name) && !address.contains("q=") {
                lost += 1;
            } else {
                (lost, unsent) = (0, 0);
            }
            if lost < 5 && unsent < 5 {
                continue;
            }
            self.controllable()?;
            let field = self.desk.again(self.target, &field).map_err(Halt::Failed)?;
            self.desk.mark(&field);
            self.desk.click(self.target, &field).map_err(Halt::Failed)?;
            self.ctl.wait(self.time.settle)?;
            if lost >= 5 {
                for c in query.chars().filter(|c| !c.is_control()) {
                    self.ready()?;
                    self.desk.type_char(c).map_err(Halt::Failed)?;
                    self.ctl.wait(self.time.key)?;
                }
                self.ctl.wait(self.time.settle)?;
            }
            self.ready()?;
            return self.desk.press(Chord { ctrl: false, shift: false, alt: false, win: false, key: crate::Key::Enter }).map_err(Halt::Failed);
        }
        Ok(())
    }

    /// Wait until the new window is in front and stays there.
    /// A page often opens in the browser window that's already in front.
    fn how(&mut self, name: &str) -> String {
        if self.desk.switched().is_some() { format!("Switched to {name}") } else { format!("Opened {name}") }
    }

    /// Goes to this page in the tab in front, if that tab fits.
    fn same_tab(&mut self, address: &str, fits: impl Fn(&str) -> bool) -> Result<bool, Halt> {
        if self.target == Window(0) || !self.desk.is_browser(self.target) || !self.desk.address(self.target).is_some_and(|a| fits(&a)) {
            return Ok(false);
        }
        self.ready()?;
        if !self.desk.go(self.target, address) {
            return Ok(false);
        }
        self.ctl.wait(self.time.settle)?;
        Ok(true)
    }

    /// It was open already, so that window is the one to carry on in.
    pub fn at_switched(&mut self) -> bool {
        let Some(w) = self.desk.switched() else { return false };
        self.target = w;
        true
    }

    pub fn page_opened(&mut self, before: Window, name: &str) -> Result<(), Halt> {
        if self.at_switched() {
            return self.ctl.wait(self.time.settle);
        }
        if before != Window(0) && !self.desk.is_ours(before) && self.desk.is_browser(before) {
            self.ctl.wait(self.time.show * 3)?;
            if self.desk.foreground() == before {
                self.target = before;
                return Ok(());
            }
        }
        self.opened(before, name)
    }

    /// Speech in Malayalam letters rarely spells a name right. This puts what's on
    /// this PC and sounds like it next to the word.
    pub fn heard_as(&mut self, words: &str) -> String {
        let words = &crate::address::mark(words)[..];
        if !words.chars().any(crate::spoken::native) {
            return words.into();
        }
        // What's open, and the well-known ones, are meant most of the time.
        let mut names: Vec<String> = crate::site::all_known().collect();
        let open: Vec<String> = self.desk.open_titles().iter().flat_map(|t| crate::site::parts_of(t)).collect();
        let (near, rare): (Vec<String>, Vec<String>) = self.desk.app_names().into_iter().partition(|n| open.contains(&n.to_lowercase()));
        names.extend(near);
        crate::spoken::mark_with(words, &names, &rare)
    }

    /// What closing this window would mean, for a question first.
    pub fn to_close(&mut self, name: &str) -> Result<(Window, Option<Question>), Halt> {
        let Some((w, title)) = self.desk.window_called(name) else {
            return Err(Halt::Failed(format!("no open window is called “{name}”, so there is nothing to close")));
        };
        self.desk.check(w).map_err(Halt::Failed)?;
        let title = format!("“{}”", title.chars().take(50).collect::<String>());
        Ok((w, (self.mode == AskMode::Always || self.desk.is_terminal(w)).then(|| terminal(&title))))
    }

    /// It doesn't have to be in front, so nothing is opened only to be closed.
    pub fn close_window(&mut self, w: Window, name: &str) -> Result<(), Halt> {
        self.checkpoint()?;
        self.desk.frame(w, crate::command::Frame::Close).map_err(Halt::Failed)?;
        for _ in 0..15 {
            self.ctl.wait(self.time.settle)?;
            if self.desk.window_called(name).is_none_or(|(now, _)| now != w) {
                return Ok(());
            }
        }
        Err(Halt::Failed(format!("{name} is still open. It may be asking something")))
    }

    fn opened(&mut self, before: Window, name: &str) -> Result<(), Halt> {
        if self.at_switched() {
            return self.ctl.wait(self.time.settle);
        }
        let tick = Duration::from_millis(50);
        let (mut seen, mut steady) = (Window(0), 0);
        let mut waited = Duration::ZERO;
        while waited < self.time.open {
            let now = self.desk.foreground();
            if now != Window(0) && now != before && !self.desk.is_ours(now) {
                steady = if now == seen { steady + 1 } else { 0 };
                seen = now;
                if steady >= 6 {
                    self.target = now;
                    return Ok(());
                }
            }
            self.ctl.wait(tick)?;
            waited += tick;
            // Windows leaves a new window in the back now and then.
            if steady == 0 && waited.as_millis() % 400 < tick.as_millis() {
                self.desk.raise_new();
            }
        }
        Err(Halt::Failed(format!("{name} didn’t come to the front, so I stopped.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::Phase;
    use crate::parse;
    use std::sync::Arc;

    const APP: Window = Window(1);
    const BAR: Window = Window(99);

    type OnChar = Box<dyn FnMut(usize, &mut Window) + Send>;

    /// A pretend computer that writes down what was done to it.
    #[derive(Default)]
    struct Fake {
        front: Window,
        log: Vec<String>,
        name: String,
        rename_after: Option<usize>,
        finds: usize,
        on_char: Option<OnChar>,
        typed: usize,
        admin: bool,
        terminal: bool,
        opens: Window,
        address: Option<String>,
        written: String,
        videos: bool,
        clicks_at: Option<usize>,
    }

    impl Desktop for Fake {
        fn clicked(&mut self) -> bool {
            self.clicks_at == Some(self.typed)
        }
        fn address(&mut self, _: Window) -> Option<String> {
            self.address.clone()
        }
        fn text_in(&mut self, _: Window, _: &Found) -> Option<String> {
            Some(self.written.clone())
        }
        fn frame(&mut self, _: Window, f: Frame) -> Try<()> {
            self.log.push(format!("{f:?}"));
            Ok(())
        }
        fn foreground(&mut self) -> Window {
            self.front
        }
        fn is_ours(&mut self, w: Window) -> bool {
            w == BAR
        }
        fn activate(&mut self, w: Window) -> Try<()> {
            self.front = w;
            Ok(())
        }
        fn check(&mut self, _: Window) -> Try<()> {
            if self.admin {
                Err("admin".into())
            } else {
                Ok(())
            }
        }
        fn open(&mut self, n: &str) -> Try<String> {
            self.log.push(format!("open {n}"));
            self.front = self.opens;
            Ok(n.into())
        }
        fn find(&mut self, _: Window, n: &str) -> Try<Found> {
            self.finds += 1;
            let name = if self.rename_after.is_some_and(|k| self.finds > k) {
                "Delete".into()
            } else if self.name.is_empty() {
                n.to_string()
            } else {
                self.name.clone()
            };
            Ok(Found { id: vec![1], name, ..Default::default() })
        }
        fn pointer(&mut self) -> (i32, i32) {
            (5, 6)
        }
        fn at(&mut self, _: Window, _: i32, _: i32) -> Try<Option<Found>> {
            Ok(None)
        }
        fn mark(&mut self, f: &Found) {
            self.log.push(format!("mark {}", f.name))
        }
        fn click(&mut self, _: Window, f: &Found) -> Try<()> {
            self.log.push(format!("click {}", f.name));
            Ok(())
        }
        fn click_at(&mut self, x: i32, y: i32, _: ClickKind) -> Try<()> {
            self.log.push(format!("click {x},{y}"));
            Ok(())
        }
        fn scroll(&mut self, _: Window, n: i32) -> Try<()> {
            self.log.push(format!("scroll {n}"));
            Ok(())
        }
        fn press(&mut self, c: Chord) -> Try<()> {
            self.log.push(format!("press {}", c.label()));
            Ok(())
        }
        fn type_char(&mut self, c: char) -> Try<()> {
            self.log.push(c.to_string());
            self.typed += 1;
            if let Some(f) = &mut self.on_char {
                f(self.typed, &mut self.front)
            }
            Ok(())
        }
        fn label(&mut self, t: &str) {
            self.log.push(format!("label {t}"))
        }
        fn search(&mut self, q: &str, _: Option<&str>) -> Try<String> {
            self.log.push(format!("search {q}"));
            self.front = self.opens;
            Ok("browser".into())
        }
        fn visit(&mut self, a: &str, _: Option<&str>) -> Try<String> {
            self.log.push(format!("visit {a}"));
            Ok("browser".into())
        }
        fn is_browser(&mut self, _: Window) -> bool {
            true
        }
        fn has_tabs(&mut self, _: Window) -> bool {
            // An administrator terminal has tabs, and must still be left alone.
            self.admin
        }
        fn again(&mut self, _: Window, f: &Found) -> Try<Found> {
            Ok(f.clone())
        }
        fn view(&mut self, _: Window) -> Try<View> {
            let item = |n: i32, name: &str| crate::Item { kind: "button", found: Found { id: vec![n], name: name.into(), ..Default::default() } };
            let mut items = vec![item(1, "Bold"), item(2, "Send")];
            let at = |n: i32, kind: &'static str, name: &str| {
                let mut i = item(n, name);
                (i.kind, i.found.rect) = (kind, Rect { x: 10, y: n * 100, w: 300, h: 30 });
                i
            };
            if self.address.is_some() {
                items.push(at(3, "text box", "Ask ChatGPT"));
            }
            if self.videos {
                items.extend([at(4, "link", "Cats 2 minutes, 1 second"), at(5, "link", "Dogs 9 minutes, 4 seconds")]);
            }
            Ok(View { app: "App".into(), title: "App".into(), items, page: None, texts: vec![], icons: vec![] })
        }
        fn picture(&mut self, _: Window) -> Try<Picture> {
            Ok(Picture { png: vec![], area: Rect { x: 100, y: 200, w: 1000, h: 500 } })
        }
        fn is_terminal(&mut self, _: Window) -> bool {
            self.terminal
        }
    }

    fn quick() -> Timing {
        let ms = Duration::from_millis;
        Timing { answer: ms(60), settle: ms(0), open: ms(600), key: ms(0), show: ms(0) }
    }

    /// Runs a request. `reply` sees every event and may act on the controls.
    fn go(text: &str, mut d: Fake, ctl: Arc<Control>, mut reply: impl FnMut(&Event, &Control)) -> (Vec<String>, Event) {
        assert!(ctl.begin());
        d.front = BAR;
        let mut last = Event::Paused;
        run(&parse(text).unwrap(), APP, &mut d, &ctl, AskMode::default(), quick(), &mut |e| {
            reply(&e, &ctl);
            last = e;
        });
        assert_eq!(ctl.phase(), Phase::Idle);
        (d.log, last)
    }

    fn simple(text: &str, d: Fake, yes: Option<bool>) -> (Vec<String>, Event) {
        go(text, d, Arc::default(), |e, c| {
            if let (Event::Ask(_), Some(y)) = (e, yes) {
                c.answer(y)
            }
        })
    }

    /// Plays back moves, as if a model had chosen them.
    struct Script(Vec<crate::Move>);
    impl crate::Brain for Script {
        fn next(&mut self, _: &crate::Turn, _: &Control) -> Result<crate::Move, Halt> {
            Ok(if self.0.is_empty() { crate::Move::Finish("ok".into()) } else { self.0.remove(0) })
        }
        fn look(&mut self, q: &str, _: &Picture, _: &Control) -> Result<Option<String>, Halt> {
            Ok((!q.contains("peru") && !q.contains("bank")).then(|| format!("saw {q}")))
        }
        fn locate(&mut self, _: &str, _: &Picture, _: &Control) -> Result<Option<(f32, f32)>, Halt> {
            Ok(Some((0.5, 0.5)))
        }
    }

    fn ai(request: &str, moves: Vec<crate::Move>, mut d: Fake, yes: bool) -> (Vec<String>, Event, usize) {
        let ctl = Control::default();
        ctl.begin();
        d.front = BAR;
        let (mut last, mut asked) = (Event::Paused, 0);
        crate::assist(request, APP, &mut d, &mut Script(moves), &ctl, AskMode::default(), quick(), &mut |e| {
            if let Event::Ask(_) = e {
                asked += 1;
                ctl.answer(yes);
            }
            last = e;
        });
        (d.log, last, asked)
    }

    #[test]
    fn only_questions_about_the_world_go_to_the_web() {
        let ask = |q: &str| ai(q, vec![crate::Move::Look(q.into())], Fake { opens: Window(5), ..Default::default() }, false);
        assert_eq!(ask("which is newest").1, Event::Done("saw which is newest".into()));
        assert_eq!(ask("capital of peru").0, ["search capital of peru"]);
        let (log, end, _) = ask("did my bank write");
        assert!(log.is_empty() && end == Event::Done("I can’t see that in this window.".into()), "{log:?} {end:?}");
    }

    #[test]
    fn the_ai_follows_the_same_rules() {
        use crate::Move::Do;
        let item = |n: i32, name: &str| Found { id: vec![n], name: name.into(), ..Default::default() };
        let (log, end, asked) = ai("make it bold", vec![Do(Command::ClickItem(item(1, "Bold")))], Fake::default(), false);
        assert_eq!((log.last().unwrap().as_str(), end, asked), ("click Bold", Event::Done(String::new()), 0));
        // Told to send, so it sends. Deleting still needs a yes.
        let (log, _, asked) = ai("send it", vec![Do(Command::ClickItem(item(2, "Send")))], Fake::default(), false);
        assert!(log.contains(&"click Send".into()) && asked == 0, "{log:?}");
        let (log, end, asked) = ai("delete it", vec![Do(Command::ClickItem(item(3, "Delete")))], Fake::default(), false);
        assert!(!log.contains(&"click Delete".into()) && matches!(end, Event::Stopped(_)) && asked == 1, "{log:?} {end:?}");
        // Typing into a terminal could run something.
        let (log, _, asked) = ai("type rm", vec![Do(Command::Type("rm".into()))], Fake { terminal: true, ..Default::default() }, false);
        assert!(log.is_empty() && asked == 1);
        // Words that came from the screen, not from the person, need a yes before they leave the PC.
        let s = |q: &str| Do(Command::Search { query: q.into(), browser: None });
        let (log, _, asked) = ai("find cheap flights", vec![s("my secret code 1234")], Fake { opens: Window(5), ..Default::default() }, false);
        assert!(log.is_empty() && asked == 1);
        let (log, _, asked) = ai("find cheap flights", vec![s("cheap flights")], Fake { opens: Window(5), ..Default::default() }, false);
        assert_eq!((log, asked), (vec!["search cheap flights".to_string()], 0));
    }

    #[test]
    fn the_ai_only_types_when_asked() {
        use crate::Move::Do;
        let types = |request: &str, text: &str, yes| ai(request, vec![Do(Command::Type(text.into()))], Fake::default(), yes);
        // What really happened: a slip in the bar ended up in somebody's chat.
        let mess = format!("Ope{}", "a".repeat(88));
        for (request, text) in [(mess.as_str(), mess.as_str()), ("aaaa", "aaaa"), ("i want to connect my headphones", "i want to connect my headphones"), ("what does this page say", "hello"), ("Ope", "Ope")] {
            let (log, end, asked) = types(request, text, true);
            assert!(log.is_empty() && asked == 0 && matches!(end, Event::Failed(_)), "{request:.30}: {log:?} {end:?}");
        }
        // Your own words go straight in. Anything else is shown first.
        assert_eq!(types("write hello sam", "hello sam", false).2, 0);
        for (request, text) in [("write a poem about the sea", "The sea sings low"), ("write a poem about the sea", "a poem about the sea"), ("write open", "ope")] {
            let (log, _, asked) = types(request, text, false);
            assert!(log.is_empty() && asked == 1, "{request}");
        }
    }

    #[test]
    fn only_words_they_said_go_into_a_message() {
        use crate::Move::Do;
        // What really happened: misheard words ended up in somebody's chat.
        let text = "code code that this message is being sent";
        let (log, _, asked) = ai(&format!("tell {text}"), vec![Do(Command::Type(text.into()))], Fake::default(), false);
        assert!(!log.is_empty() && asked == 0, "{log:?}");
        let (log, _, asked) = ai("tell sam hello", vec![Do(Command::Type("I quit my job".into()))], Fake::default(), false);
        assert!(log.is_empty() && asked == 1, "{log:?}");
    }

    #[test]
    fn a_click_stops_the_typing() {
        let (log, end) = simple("type hello", Fake { clicks_at: Some(2), ..Default::default() }, None);
        assert_eq!(log, ["h", "e"]);
        assert!(matches!(end, Event::Failed(_)), "{end:?}");
    }

    #[test]
    fn sends_what_it_was_told_to_send() {
        let mut asked = vec![];
        go("type see you at nine then press enter", Fake::default(), Arc::default(), |e, c| {
            if let Event::Ask(q) = e {
                asked.push(q.detail.clone());
                c.answer(false);
            }
        });
        assert!(asked.is_empty(), "{asked:?}");
    }

    #[test]
    fn the_ai_cannot_press_enter_on_its_own() {
        let enter = || vec![crate::Move::Do(Command::Press(Chord::new(crate::Key::Enter)))];
        let (log, _, asked) = ai("Ope", enter(), Fake::default(), false);
        assert!(log.is_empty() && asked == 1, "{log:?}");
        for t in ["search for tax files", "tell sam hello", "reply that I'm late"] {
            assert_eq!(ai(t, enter(), Fake::default(), false).2, 0, "{t}");
        }
    }

    #[test]
    fn half_a_word_names_nothing() {
        use crate::shares_a_word as s;
        assert!(!s("Ope", "Opensky remake in Rust") && !s("open a new tab", "New Tab"));
        assert!(s("switch to the gmail tab", "Inbox - Gmail") && s("play the volcano video", "How volcanoes work") && s("open my cv", "cv-final.docx"));
    }

    #[test]
    fn the_ai_checks_before_clicking_something_you_did_not_name() {
        use crate::Move::Do;
        let bold = || Do(Command::ClickItem(Found { id: vec![1], name: "Bold".into(), ..Default::default() }));
        let (log, _, asked) = ai("connect my headphones", vec![bold()], Fake::default(), false);
        assert!(!log.contains(&"click Bold".into()) && asked == 1);
        // “open …” is finished after one step that worked. No wandering on to other tabs.
        let (log, end, asked) = ai("open the bold one", vec![bold(), Do(Command::Press(Chord::new(crate::Key::Tab)))], Fake::default(), false);
        assert!(log.last().unwrap() == "click Bold" && asked == 0 && matches!(end, Event::Done(_)), "{log:?}");
        // A web address from the screen, not from you.
        let (log, _, asked) = ai("open the report", vec![Do(Command::Open("secret-1234.example.com".into()))], Fake::default(), false);
        assert!(log.is_empty() && asked == 1);
    }

    #[test]
    fn a_new_tab_is_a_web_page_where_ctrl_t_is_not() {
        let ctl = Control::default();
        ctl.begin();
        let mut d = Fake { front: BAR, ..Default::default() };
        run(&parse("open a new tab").unwrap(), APP, &mut d, &ctl, AskMode::default(), quick(), &mut |_| {});
        assert_eq!(d.log, ["visit https://www.google.com"]);
    }

    #[test]
    fn the_ai_cannot_go_round_in_circles() {
        let press = || crate::Move::Do(Command::Press(Chord::new(crate::Key::Tab)));
        let (log, end, _) = ai("x", (0..50).map(|_| press()).collect(), Fake::default(), true);
        assert!(log.len() <= 2 && matches!(end, Event::Done(_)), "{log:?} {end:?}");
        let mut n = 0;
        let flip = || {
            n += 1;
            crate::Move::Do(Command::Press(Chord::new(if n % 2 == 0 { crate::Key::Tab } else { crate::Key::Enter })))
        };
        let (_, end, _) = ai("x", std::iter::repeat_with(flip).take(50).collect(), Fake::default(), true);
        assert!(matches!(end, Event::Failed(_)), "{end:?}");
    }

    #[test]
    fn gives_the_focus_back_before_typing() {
        let (log, end) = simple("type hi", Fake::default(), None);
        assert_eq!((log.join(""), end), ("hi".into(), Event::Done("Typed it".into())));
    }

    #[test]
    fn a_question_chatgpt_lost_is_typed_and_sent() {
        let ask = |address: &str, written: &str| {
            let d = Fake { address: Some(address.into()), written: written.into(), opens: Window(7), ..Default::default() };
            let ctl: Arc<Control> = Arc::default();
            ctl.begin();
            let mut d = Fake { front: APP, ..d };
            let t = Timing { open: Duration::from_secs(4), ..quick() };
            run(&parse("open chatgpt and search for tea").unwrap(), APP, &mut d, &ctl, AskMode::default(), t, &mut |_| {});
            d.log.join(" ")
        };
        let typed = ask("chatgpt.com", "");
        assert!(typed.ends_with("click Ask ChatGPT t e a press Enter"), "{typed}");
        let waiting = ask("chatgpt.com", "tea");
        assert!(waiting.ends_with("click Ask ChatGPT press Enter"), "{waiting}");
        // It went, or it's still going. Never ask twice.
        for fine in [ask("chatgpt.com/c/12", ""), ask("chatgpt.com/?q=tea", ""), ask("google.com", ""), ask("chatgpt.com", "my own draft")] {
            assert!(!fine.contains("click") && !fine.contains("press"), "{fine}");
        }
    }

    #[test]
    fn counting_never_guesses() {
        let wrong = || vec![crate::Move::Finish("guessed".into())];
        let (log, end, asked) = ai("open the second video", wrong(), Fake { videos: true, ..Default::default() }, true);
        assert!(log.last().unwrap().starts_with("click Dogs") && asked == 0 && matches!(end, Event::Done(_)), "{log:?} {end:?}");
        let (log, end, _) = ai("open the second video", wrong(), Fake::default(), true);
        assert!(!log.iter().any(|l| l.starts_with("click")) && matches!(end, Event::Failed(_)), "{log:?}");
    }

    #[test]
    fn risky_clicks_need_a_yes() {
        for (answer, clicked) in [(Some(true), true), (Some(false), false), (None, false)] {
            let (log, end) = simple("click Delete file", Fake::default(), answer);
            assert_eq!(log.contains(&"click Delete file".to_string()), clicked, "{answer:?} {end:?}");
        }
        let (_, end) = simple("click Delete file", Fake::default(), None);
        assert_eq!(end, Event::Stopped("No answer, so I didn’t do it.".into()));
    }

    #[test]
    fn asks_about_the_real_button_not_the_words_you_used() {
        let mut asked = None;
        let d = Fake { name: "Pay now".into(), ..Default::default() };
        go("click x", d, Arc::default(), |e, c| {
            if let Event::Ask(q) = e {
                asked = Some(q.clone());
                c.answer(false)
            }
        });
        assert!(asked.unwrap().danger);
    }

    #[test]
    fn never_clicks_a_button_that_changed() {
        let (log, end) = simple("click Bold", Fake { rename_after: Some(1), ..Default::default() }, Some(true));
        assert!(!log.iter().any(|l| l.starts_with("click")), "{log:?}");
        assert!(matches!(end, Event::Failed(_)));
    }

    #[test]
    fn stops_between_letters() {
        let ctl: Arc<Control> = Arc::default();
        let c = ctl.clone();
        let on_char: OnChar = Box::new(move |n, _| {
            if n == 3 {
                c.stop()
            }
        });
        let (log, end) = go("type abcdefgh then scroll down", Fake { on_char: Some(on_char), ..Default::default() }, ctl, |_, _| {});
        assert_eq!((log.join(""), end), ("abc".into(), Event::Stopped("Stopped.".into())));
    }

    #[test]
    fn your_typing_pauses_and_carry_on_continues() {
        for (go_on, want) in [(true, "abcdef"), (false, "ab")] {
            let ctl: Arc<Control> = Arc::default();
            let c = ctl.clone();
            let on_char: OnChar = Box::new(move |n, front| {
                if n == 2 {
                    c.user_key(false);
                    *front = BAR;
                }
            });
            let (log, _) = go("type abcdef", Fake { on_char: Some(on_char), ..Default::default() }, ctl, |e, c| {
                if *e == Event::Paused {
                    if go_on {
                        c.carry_on()
                    } else {
                        c.stop()
                    }
                }
            });
            assert_eq!(log.join(""), want);
        }
    }

    #[test]
    fn stops_if_you_switch_windows() {
        let on_char: OnChar = Box::new(|n, front| {
            if n == 2 {
                *front = Window(7)
            }
        });
        let (log, end) = simple("type abcdef", Fake { on_char: Some(on_char), ..Default::default() }, None);
        assert_eq!((log.join(""), end), ("ab".into(), Event::Failed(SWITCHED.into())));
    }

    #[test]
    fn follows_the_app_it_opened() {
        let (log, end) = simple("open notepad then type hi", Fake { opens: Window(5), ..Default::default() }, None);
        assert_eq!((log.join(" "), end), ("open notepad h i".into(), Event::Done("Typed it".into())));
        // It never came to the front, so nothing may be typed.
        let (log, end) = simple("open notepad then type hi", Fake { opens: BAR, ..Default::default() }, None);
        assert_eq!(log, ["open notepad"]);
        assert!(matches!(end, Event::Failed(_)));
    }

    #[test]
    fn leaves_administrator_windows_alone() {
        for t in ["type hi", "click Bold", "scroll down", "new tab", "click"] {
            let (log, end) = simple(t, Fake { admin: true, ..Default::default() }, Some(true));
            assert!(log.is_empty() && end == Event::Failed("admin".into()), "{t} {log:?}");
        }
    }

    #[test]
    fn escape_says_no_then_stop_and_early_answers_do_not_count() {
        let c = Control::default();
        assert!(!c.user_key(true), "Esc is left alone when nothing runs");
        c.begin();
        c.answer(true);
        assert_eq!(c.ask(Duration::from_millis(10), || {}), Err(Halt::NoAnswer));
        assert_eq!(c.ask(Duration::from_secs(5), || assert!(c.user_key(true))), Err(Halt::Declined));
        assert!(c.user_key(true));
        assert_eq!(c.checkpoint(|| {}), Err(Halt::Stopped));
        assert!(!c.begin(), "only one task at a time");
    }

    #[test]
    fn scrolls_the_whole_amount() {
        let (log, _) = simple("scroll up 300", Fake::default(), None);
        assert_eq!(log, ["scroll -120", "scroll -120", "scroll -60"]);
    }
}
