use super::*;
use crate::assist::View;
use crate::command::Frame;
use crate::run::Try;

const APP: Window = Window(1);

#[derive(Default)]
struct Fake {
    /// A window that was closed: no picture of it can be taken.
    gone: Option<Window>,
    /// What's on top once the window in front is closed.
    top: Option<Window>,
    /// Their pages are slow, so the new tabs don't have their names yet.
    slow: bool,
    /// Tabs that show up a few looks after their site was opened.
    coming: Vec<(u32, String)>,
    /// How far down the page goes each time somebody looks.
    slides: (i32, usize),
    /// The keyboard is on a button.
    button: bool,
    /// Windows can press things here, wherever they are.
    direct: bool,
    /// What the screen looks like at the button, look after look.
    looks_like: Vec<u8>,
    front: Window,
    log: Vec<String>,
    name: String,
    moved: bool,
    terminal: bool,
    password: bool,
    editor: bool,
    browser: bool,
    files: bool,
    focus: String,
    shots: u8,
    still: bool,
    renames: bool,
    looks: usize,
    role: i32,
    blind: bool,
    view: View,
    moves: usize,
    /// The person goes to another app after each picture.
    wanders: bool,
    others: Vec<(Window, String)>,
    /// A new window that Windows left in the back.
    late: Option<Window>,
    tabs: Vec<(Found, bool)>,
    /// This tab asks before it closes.
    stuck: i32,
    memory: Option<crate::memory::Memory>,
}

impl Desktop for Fake {
    fn foreground(&mut self) -> Window {
        self.front
    }
    fn is_ours(&mut self, _: Window) -> bool {
        false
    }
    fn activate(&mut self, _: Window) -> Try<()> {
        Ok(())
    }
    fn check(&mut self, _: Window) -> Try<()> {
        Ok(())
    }
    fn open(&mut self, n: &str) -> Try<String> {
        self.log.push(format!("open {n}"));
        Ok(n.into())
    }
    fn find(&mut self, _: Window, _: &str) -> Try<Found> {
        Err("no".into())
    }
    fn pointer(&mut self) -> (i32, i32) {
        (0, 0)
    }
    fn at(&mut self, _: Window, _: i32, _: i32) -> Try<Option<Found>> {
        self.looks += 1;
        if self.blind {
            return Ok(None);
        }
        let name = if self.renames && self.looks > 1 { "Pay".into() } else { self.name.clone() };
        Ok(Some(Found { name, role: self.role, ..Default::default() }))
    }
    fn glimpse(&mut self, _: Rect) -> Vec<u8> {
        let now = if self.looks_like.len() > 1 { self.looks_like.remove(0) } else { self.looks_like.first().copied().unwrap_or(0) };
        vec![now; 4]
    }
    fn mark(&mut self, _: &Found) {}
    fn click(&mut self, _: Window, f: &Found) -> Try<()> {
        self.log.push(format!("press {}", f.name));
        Ok(())
    }
    fn click_at(&mut self, x: i32, y: i32, k: ClickKind) -> Try<()> {
        self.log.push(format!("click {x},{y} {k:?}"));
        Ok(())
    }
    fn scroll(&mut self, _: Window, n: i32) -> Try<()> {
        self.log.push(format!("scroll {n}"));
        Ok(())
    }
    fn press(&mut self, c: Chord) -> Try<()> {
        self.log.push(format!("press {}", c.label()));
        if c.ctrl && c.key == Key::Char('w') {
            let stuck = self.stuck;
            self.tabs.retain(|t| !t.1 || t.0.id == [stuck]);
            if let Some(t) = self.tabs.first_mut().filter(|_| stuck == 0) {
                t.1 = true;
            }
        }
        Ok(())
    }
    fn frame(&mut self, w: Window, f: Frame) -> Try<()> {
        self.log.push(format!("{f:?} {}", w.0));
        self.others.retain(|o| o.0 != w);
        Ok(())
    }
    fn window_called(&mut self, name: &str) -> Option<(Window, String)> {
        self.others.iter().find(|o| o.1 == name).cloned()
    }
    fn app_names(&mut self) -> Vec<String> {
        vec!["Settings".into(), "ChatGPT".into()]
    }
    fn raise_new(&mut self) -> bool {
        self.log.push("raise".into());
        self.late.take().map(|w| self.front = w).is_some()
    }
    fn type_char(&mut self, c: char) -> Try<()> {
        self.log.push(format!("type {c}"));
        Ok(())
    }
    fn label(&mut self, _: &str) {}
    fn search(&mut self, _: &str, _: Option<&str>) -> Try<String> {
        Err("no".into())
    }
    fn visit(&mut self, a: &str, _: Option<&str>) -> Try<String> {
        self.log.push(format!("visit {a}"));
        if self.browser {
            self.coming.push((8, if self.slow { "Untitled".into() } else { format!("Shop online - {a}") }));
        }
        Ok("Your browser".into())
    }
    fn top_window(&mut self) -> Option<Window> {
        self.top
    }
    fn is_browser(&mut self, _: Window) -> bool {
        self.browser
    }
    fn tabs(&mut self, _: Window) -> Vec<(Found, bool)> {
        for c in self.coming.iter_mut() {
            c.0 = c.0.saturating_sub(1);
        }
        let n = self.tabs.len() as i32;
        let (here, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.coming).into_iter().partition(|c| c.0 == 0);
        self.coming = later;
        self.tabs.extend(here.into_iter().enumerate().map(|(i, c)| (Found { id: vec![n + i as i32 + 1], name: c.1, ..Default::default() }, false)));
        self.tabs.clone()
    }
    fn show_tab(&mut self, _: Window, f: &Found) -> bool {
        self.tabs.iter_mut().for_each(|t| t.1 = t.0.id == f.id);
        self.tabs.iter().any(|t| t.1)
    }
    fn has_tabs(&mut self, _: Window) -> bool {
        false
    }
    fn again(&mut self, _: Window, f: &Found) -> Try<Found> {
        if self.direct { Ok(f.clone()) } else { Err("no".into()) }
    }
    fn view(&mut self, _: Window) -> Try<View> {
        let now = self.view.clone();
        for i in &mut self.view.items {
            i.found.rect.y += if self.slides.1 > 0 { self.slides.0 } else { 0 };
        }
        self.slides.1 = self.slides.1.saturating_sub(1);
        Ok(now)
    }
    fn picture(&mut self, _: Window) -> Try<Picture> {
        Err("no".into())
    }
    fn is_terminal(&mut self, _: Window) -> bool {
        self.terminal
    }
    fn screen(&mut self, w: Window) -> Try<Rect> {
        if self.gone == Some(w) {
            return Err("I couldn’t look at that window.".into());
        }
        if self.wanders {
            self.front = Window(99);
        }
        self.shots += !self.still as u8;
        self.view.title = format!("Page {}", self.shots);
        Ok(Rect { x: 100, y: 0, w: 1000, h: 500 })
    }
    fn shown(&mut self) -> Try<Picture> {
        self.log.push("picture".into());
        Ok(Picture { png: vec![self.shots], area: Rect { x: 100, y: 0, w: 1000, h: 500 } })
    }
    fn changed(&mut self, _: i32, _: i32) -> bool {
        self.moved
    }
    fn moving(&mut self, _: bool) -> bool {
        self.moves = self.moves.saturating_sub(1);
        self.moves > 0
    }
    fn drag(&mut self, a: (i32, i32), b: (i32, i32)) -> Try<()> {
        self.log.push(format!("drag {a:?} {b:?}"));
        Ok(())
    }
    fn copy(&mut self, r: Rect) -> Try<()> {
        self.log.push(format!("copy {},{} {}x{}", r.x, r.y, r.w, r.h));
        Ok(())
    }
    fn memory(&mut self) -> Option<&mut crate::memory::Memory> {
        self.memory.as_mut()
    }
    fn pc(&mut self, p: &Pc) -> Try<String> {
        self.log.push(format!("{p:?}"));
        Ok("That’s done.".into())
    }
    fn focused(&mut self) -> Option<String> {
        Some(self.focus.clone())
    }
    fn on_button(&mut self) -> bool {
        self.button
    }
    fn in_password(&mut self) -> bool {
        self.password
    }
    fn is_editor(&mut self, _: Window) -> bool {
        self.editor
    }
    fn holds_files(&mut self, _: Window) -> bool {
        self.files
    }
}

/// Plays back batches and keeps what it was told.
/// The batches to try, and what it was told.
struct Script(Vec<Vec<Step>>, Vec<Seen>);

/// Somebody goes on talking while the AI thinks.
struct Chatty(Vec<(&'static str, Vec<Step>)>, Vec<Seen>, Vec<String>);

impl Pilot for Chatty {
    fn fly(&mut self, request: &str, seen: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        self.2.push(request.lines().next().unwrap().into());
        self.1.push(seen);
        if self.2.len() > 1 {
            return Ok("And that too".into());
        }
        for (words, steps) in std::mem::take(&mut self.0) {
            if !words.is_empty() {
                assert!(ctl.add(words));
            }
            if !steps.is_empty() {
                self.1.push(crew.act(&steps, false)?);
            }
        }
        Ok("Finished".into())
    }
}

impl Pilot for Script {
    fn fly(&mut self, _: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        self.1.push(seen);
        for steps in &self.0 {
            let seen = crew.act(steps, false)?;
            self.1.push(seen);
        }
        Ok("Finished".into())
    }
}

fn step(act: Act, effect: Effect) -> Step {
    Step { act, at: Some((0.5, 0.5)), size: Some((0.1, 0.1)), effect }
}

fn click() -> Step {
    step(Act::Click(ClickKind::Single), Effect::None)
}

fn press(key: Key) -> Step {
    step(Act::Press(Chord::new(key)), Effect::None)
}

/// Returns what was asked, what the AI was told, and how it ended.
fn fly(desk: &mut Fake, batches: Vec<Vec<Step>>, yes: bool) -> (Vec<Question>, Vec<Seen>, Event) {
    fly_with(desk, batches, yes, true)
}

fn fly_with(desk: &mut Fake, batches: Vec<Vec<Step>>, yes: bool, pictures: bool) -> (Vec<Question>, Vec<Seen>, Event) {
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(10), open: ms(60), key: ms(0), show: ms(1) };
    desk.front = APP;
    let ctl = Control::default();
    assert!(ctl.begin());
    let (mut asked, mut last) = (vec![], Event::Paused);
    let mut ai = Script(batches, vec![]);
    pilot("do it please", APP, desk, &mut ai, &ctl, AskMode::WhenItMatters, time, pictures, &mut |e| match e {
        Event::Ask(q) => {
            asked.push(q);
            ctl.answer(yes);
        }
        e => last = e,
    });
    (asked, ai.1, last)
}

/// A page with one button, around the spot that `click` means.
fn page_with(name: &str) -> View {
    let found = Found { id: vec![7], name: name.into(), role: 50000, rect: Rect { x: 560, y: 235, w: 80, h: 30 } };
    View { items: vec![crate::assist::Item { kind: "button", found }], ..Default::default() }
}

#[test]
fn a_click_follows_what_it_is_for() {
    let go = |d: &mut Fake| fly(d, vec![vec![click()]], true);
    // The page moves down while the AI thinks, and again while the spot is shown.
    let mut d = Fake { name: "Subscribe".into(), role: 50000, view: page_with("Subscribe"), slides: (20, 2), moved: true, ..Default::default() };
    assert!(go(&mut d).1[1].ok);
    assert_eq!(d.log, ["click 600,290 Single"]);
    // Where things jump, Windows presses it. Where they don't, the mouse does.
    for (slides, want) in [((20, 2), "press Subscribe"), ((0, 0), "click 600,250 Single")] {
        let mut d = Fake { name: "Subscribe".into(), role: 50000, view: page_with("Subscribe"), slides, direct: true, ..Default::default() };
        assert!(go(&mut d).1[1].ok);
        assert_eq!(d.log, [want]);
    }
    // It's gone, or something else lies there now: nothing is clicked.
    let mut d = Fake { name: "Subscribe".into(), role: 50000, view: page_with("Subscribe"), slides: (900, 9), moved: true, ..Default::default() };
    assert!(!go(&mut d).1[1].ok && d.log.is_empty(), "{:?}", d.log);
    let mut d = Fake { name: "Buy".into(), role: 50000, view: page_with("Subscribe"), moved: true, ..Default::default() };
    assert!(!go(&mut d).1[1].ok && d.log.is_empty(), "{:?}", d.log);
    // The screen changed there, although the browser still tells the old place.
    let mut d = Fake { name: "Subscribe".into(), role: 50000, view: page_with("Subscribe"), looks_like: vec![0, 99, 200, 200], ..Default::default() };
    assert!(go(&mut d).1[1].ok);
    assert_eq!((d.log.len(), d.looks_like.len()), (1, 1), "it waited until the screen held still");
    // One that matters still asks, and only once although it moves.
    let mut d = Fake { name: "Delete".into(), role: 50000, view: page_with("Delete"), slides: (20, 2), moved: true, ..Default::default() };
    assert_eq!((go(&mut d).0.len(), d.log.len()), (1, 1));
    assert!(crate::run::alike("Like 10", "like 11") && !crate::run::alike("Like 10", "Dislike") && !crate::run::alike("1", "2"));
}

#[test]
fn clicks_where_the_ai_points() {
    let mut d = Fake { name: "Reviews".into(), ..Default::default() };
    let (asked, told, end) = fly(&mut d, vec![vec![click()]], true);
    assert_eq!(d.log, ["click 600,250 Single"]);
    assert!(asked.is_empty() && told[1].text.starts_with("Done") && !told[1].same);
    assert_eq!(end, Event::Done("Finished".into()));
}

#[test]
fn asks_before_paying_whatever_the_ai_says() {
    for (name, effect) in [("Place order", Effect::None), ("Next", Effect::Pay), ("", Effect::Pay)] {
        let mut d = Fake { name: name.into(), ..Default::default() };
        let (asked, _, end) = fly(&mut d, vec![vec![click()].into_iter().map(|s| Step { effect, ..s }).collect()], false);
        assert!(asked.len() == 1 && asked[0].danger, "{name}");
        assert!(d.log.is_empty() && matches!(end, Event::Stopped(_)), "{name}");
    }
}

#[test]
fn asks_when_it_cannot_tell() {
    let asks = |mut d: Fake| !fly(&mut d, vec![vec![click()]], true).0.is_empty();
    assert!(asks(Fake { blind: true, ..Default::default() }));
    assert!(!asks(Fake { role: 50000, ..Default::default() }), "the AI says if it deletes or pays");
    // A drawing, and a headline that only mentions sending.
    assert!(!asks(Fake::default()));
    assert!(!asks(Fake { name: "How to send a letter to a friend".into(), ..Default::default() }));
}

#[test]
fn keeps_the_more_serious_question() {
    let mut d = Fake { name: "Pay now".into(), ..Default::default() };
    let (asked, ..) = fly(&mut d, vec![vec![Step { effect: Effect::Send, ..click() }]], true);
    assert!(asked[0].danger);
    assert_eq!(d.log.len(), 1);
}

#[test]
fn a_changed_screen_is_not_clicked() {
    let mut d = Fake { name: "Next".into(), moved: true, ..Default::default() };
    let (_, told, _) = fly(&mut d, vec![vec![click(), press(Key::Tab)]], true);
    assert!(d.log.is_empty());
    assert!(told[1].text.contains("changed") && told[1].text.contains("not done"));
    // The button became another one just before the click.
    let mut d = Fake { name: "Next".into(), renames: true, ..Default::default() };
    fly(&mut d, vec![vec![click()]], true);
    assert!(d.log.is_empty());
}

#[test]
fn never_types_in_terminals_or_password_boxes() {
    for (terminal, password) in [(true, false), (false, true)] {
        let mut d = Fake { terminal, password, ..Default::default() };
        let (_, told, _) = fly(&mut d, vec![vec![step(Act::Type("hi".into()), Effect::None)]], true);
        assert!(d.log.is_empty() && told[1].text.contains("didn’t work"));
    }
    let mut d = Fake { terminal: true, ..Default::default() };
    fly(&mut d, vec![vec![press(Key::Up)]], true);
    assert!(d.log.is_empty());
}

#[test]
fn enter_asks_unless_it_only_writes_or_searches() {
    let asks = |mut d: Fake| !fly(&mut d, vec![vec![press(Key::Enter)]], true).0.is_empty();
    assert!(!asks(Fake { focus: "Message".into(), browser: true, ..Default::default() }), "told to send");
    assert!(!asks(Fake { focus: "Search JB Hi-Fi".into(), browser: true, ..Default::default() }));
    // The Start menu's search box can run programs.
    assert!(asks(Fake { focus: "Search box".into(), ..Default::default() }));
    assert!(!asks(Fake { editor: true, ..Default::default() }));
    // On a button, that button decides.
    assert!(!asks(Fake { focus: "Next page".into(), button: true, ..Default::default() }));
    assert!(!asks(Fake { focus: "Send".into(), button: true, ..Default::default() }));
    assert!(asks(Fake { focus: "Delete chat".into(), button: true, ..Default::default() }));
}

#[test]
fn several_lines_stay_one_message() {
    let poem = || vec![vec![step(Act::Type("a\nb".into()), Effect::None)]];
    let mut d = Fake { editor: true, ..Default::default() };
    assert!(fly(&mut d, poem(), true).0.is_empty());
    assert_eq!(d.log.len(), 3);
    let mut d = Fake::default();
    assert!(fly(&mut d, poem(), true).0.is_empty());
    assert!(d.log.len() == 3 && d.log[1].to_lowercase().contains("shift"), "{:?}", d.log);
}

#[test]
fn drags_draws_and_copies() {
    let drag = || vec![vec![step(Act::Drag((0.6, 0.6)), Effect::None)]];
    let mut d = Fake::default();
    assert!(fly(&mut d, drag(), true).0.is_empty());
    assert_eq!(d.log, ["drag (600, 250) (700, 300)"]);
    // In a folder that moves a file, and Ctrl+Z brings it back.
    let mut d = Fake { files: true, ..Default::default() };
    assert!(fly(&mut d, drag(), true).0.is_empty() && d.log.len() == 1);
    let mut d = Fake::default();
    fly(&mut d, vec![vec![step(Act::Copy, Effect::None)]], true);
    assert_eq!(d.log, ["copy 600,250 100x50"]);
}

#[test]
fn sends_a_picture_only_when_asked() {
    let look = || vec![step(Act::Look, Effect::None)];
    let mut d = Fake::default();
    let (_, told, _) = fly(&mut d, vec![vec![step(Act::Wait, Effect::None)], look(), vec![press(Key::Tab)]], true);
    assert_eq!(told.iter().map(|t| t.picture.is_some()).collect::<Vec<_>>(), [false, false, true, false]);
    assert_eq!(d.log.iter().filter(|l| *l == "picture").count(), 1, "none is even made otherwise");
    // Switched off, it's told so, and nothing is made.
    let mut d = Fake::default();
    let (_, told, _) = fly_with(&mut d, vec![look()], true, false);
    assert!(d.log.is_empty() && !told[1].ok && told[1].picture.is_none() && told[1].text.contains("switched pictures off"), "{}", told[1].text);
}

#[test]
fn repeats_no_list_that_stayed_the_same() {
    let item = crate::Item { kind: "button", found: Found { name: "Buy".into(), rect: Rect { x: 200, y: 100, w: 100, h: 50 }, ..Default::default() } };
    let at = |y| Rect { x: 200, y, w: 80, h: 20 };
    let texts = vec![("Pink camera".to_string(), at(50)), ("Buy".into(), at(110)), ("$139".into(), at(200)), ("$139".into(), at(230)), ("Below".into(), at(900))];
    let mut d = Fake { still: true, view: View { items: vec![item], texts, ..Default::default() }, ..Default::default() };
    let (_, told, _) = fly(&mut d, vec![vec![step(Act::Wait, Effect::None)]], true);
    let words: Vec<_> = told[0].texts.iter().map(|t| t.0.as_str()).collect();
    assert_eq!(words, ["Pink camera", "$139"], "not what a button says, nor twice, nor off the window");
    assert!(told[1].same && told[1].things.is_empty() && told[1].texts.is_empty());
    assert_eq!(told[0].size, (1000.0, 500.0));
}

#[test]
fn stops_after_too_many_rounds() {
    let mut d = Fake::default();
    let (_, _, end) = fly(&mut d, vec![vec![press(Key::Up)]; 40], true);
    assert_eq!(d.log.len(), MOST_ROUNDS);
    assert!(matches!(end, Event::Failed(_)));
}

#[test]
fn lists_what_is_on_the_screen() {
    let item = |name: &str, x, y| crate::Item { kind: "button", found: Found { name: name.into(), rect: Rect { x, y, w: 100, h: 50 }, ..Default::default() } };
    // The screen starts at 100, 0 and is 1000 by 500.
    let items = vec![item("Reload", 100, 0), item("Add to cart", 550, 225), item(" ", 300, 300), item("Below", 300, 900)];
    let view = View { items, page: Some(Rect { x: 100, y: 100, w: 1000, h: 400 }), ..Default::default() };
    let mut d = Fake { view, ..Default::default() };
    let (_, told, _) = fly(&mut d, vec![], true);
    let names: Vec<_> = told[0].things.iter().map(|t| (t.name.as_str(), t.at)).collect();
    assert_eq!(names, [("Add to cart", (0.5, 0.5)), ("Reload", (0.05, 0.05))]);
}

#[test]
fn waits_for_the_page_but_not_for_ever() {
    let mut d = Fake { moves: 3, ..Default::default() };
    fly(&mut d, vec![vec![click()]], true);
    assert_eq!(d.moves, 0);
    let mut d = Fake { moves: 1_000_000, ..Default::default() };
    let began = std::time::Instant::now();
    fly(&mut d, vec![vec![click()]], true);
    assert!(began.elapsed() < Duration::from_millis(600) && d.moves > 0);
}

#[test]
fn music_stops_even_behind_another_window() {
    let mut d = Fake { wanders: true, ..Default::default() };
    let (_, told, _) = fly(&mut d, vec![vec![press(Key::Space)], vec![press(Key::PlayPause)]], true);
    assert_eq!(d.log.len(), 1, "only the media key: {:?}", d.log);
    assert!(told[1].text.starts_with("Nothing was done") && told[2].ok);
}

fn with_tabs(stuck: i32) -> Fake {
    let tab = |(i, n): (usize, &&str)| (Found { id: vec![i as i32 + 1], name: n.to_string(), ..Default::default() }, i == 1);
    Fake { browser: true, stuck, tabs: ["Mail", "Amazon", "News", "Amazon", "Maps"].iter().enumerate().map(tab).collect(), ..Default::default() }
}

#[test]
fn closes_exactly_the_tabs_it_was_told_to() {
    let mut d = with_tabs(0);
    let (asked, told, _) = fly(&mut d, vec![vec![step(Act::CloseTabs(vec![5, 1, 3, 3]), Effect::None)]], true);
    let left: Vec<_> = d.tabs.iter().map(|t| (t.0.id[0], t.1)).collect();
    assert_eq!(left, [(2, true), (4, false)], "the one that was showing shows again");
    assert!(asked.is_empty(), "tabs come back with Ctrl+Shift+T");
    assert_eq!((told[0].tabs.len(), told[1].tabs.len()), (5, 2));
    assert!(told[1].ok);
}

/// Says it's done right after its steps were held back.
struct Lazy(Vec<String>);

impl Pilot for Lazy {
    fn fly(&mut self, request: &str, _: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        self.0.push(request.lines().next().unwrap().into());
        if self.0.len() == 1 {
            assert!(ctl.add("but not Amazon"));
        }
        let which = if self.0.len() == 1 { vec![1, 2, 3, 4, 5] } else { vec![1, 3, 5] };
        crew.act(&[step(Act::CloseTabs(which), Effect::None)], false)?;
        Ok("Closed them".into())
    }
}

#[test]
fn a_name_is_an_app_first_and_an_address_is_a_website() {
    let open = |n: &str| vec![step(Act::Open(n.into()), Effect::None)];
    let mut d = Fake::default();
    fly(&mut d, vec![open("Claude"), open("claude.ai"), open("WhatsApp"), open("https://web.whatsapp.com")], true);
    assert_eq!(d.log, ["open Claude", "visit https://claude.ai", "open WhatsApp", "visit https://web.whatsapp.com"]);
}

/// Does one step for each request, and says it's done.
struct Once(Vec<(String, String)>);

impl Pilot for Once {
    fn fly(&mut self, request: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        self.0.push((request.lines().next().unwrap().into(), seen.text));
        crew.act(&[press(Key::Tab)], false)?;
        Ok("Done".into())
    }
}

#[test]
fn talking_during_the_last_step_repeats_nothing() {
    let (mut d, ctl, mut ai) = (Fake { front: APP, ..Default::default() }, Control::default(), Once(vec![]));
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(10), open: ms(60), key: ms(0), show: ms(1) };
    assert!(ctl.begin());
    let mut said = false;
    pilot("go on", APP, &mut d, &mut ai, &ctl, AskMode::WhenItMatters, time, true, &mut |e| {
        if matches!(&e, Event::Step { text, .. } if text.starts_with("Pressing")) && !std::mem::replace(&mut said, true) {
            assert!(ctl.add("somebody else talking"));
        }
    });
    assert_eq!(ai.0.len(), 1, "{:?}", ai.0);
    assert_eq!(d.log, ["press Tab"]);
}

#[test]
fn says_which_names_sound_like_the_words() {
    let (mut d, ctl, mut ai) = (Fake { front: APP, ..Default::default() }, Control::default(), Once(vec![]));
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(10), open: ms(60), key: ms(0), show: ms(1) };
    assert!(ctl.begin());
    pilot("ചാജിബിറ്റ് ക്ലോസ് ചെയ്യും", APP, &mut d, &mut ai, &ctl, AskMode::WhenItMatters, time, true, &mut |_| {});
    assert_eq!(ai.0[0].0, "ചാജിബിറ്റ് (sounds like “ChatGPT”) ക്ലോസ് ചെയ്യും");
}

#[test]
fn closes_a_window_without_opening_it() {
    let close = |n: &str| vec![step(Act::CloseWindow(n.into()), Effect::None)];
    let mut d = Fake { others: vec![(Window(7), "ChatGPT".into())], ..Default::default() };
    let (asked, told, _) = fly(&mut d, vec![close("ChatGPT"), close("ChatGPT")], true);
    assert!(asked.is_empty());
    assert_eq!(d.log, ["Close 7"]);
    // What runs in a terminal ends without a word.
    let mut t = Fake { others: vec![(Window(7), "PowerShell".into())], terminal: true, ..Default::default() };
    let (asked, ..) = fly(&mut t, vec![close("PowerShell")], false);
    assert!(asked.len() == 1 && asked[0].danger && t.log.is_empty());
    assert!(told[1].ok && !told[2].ok && told[2].text.contains("nothing to close"));
}

#[test]
fn after_closing_the_window_in_front_it_looks_at_the_next_one() {
    // Closed, and Windows put Serene's bar in front: what's on top now is what counts.
    let mut d = Fake { gone: Some(APP), top: Some(Window(5)), ..Default::default() };
    d.front = Window(0);
    let (_, told, _) = fly(&mut d, vec![vec![]], true);
    assert!(told.iter().all(|t| t.ok), "{:?}", told.iter().map(|t| &t.text).collect::<Vec<_>>());
    // Nothing open at all is an answer too.
    let mut e = Fake { gone: Some(APP), top: None, ..Default::default() };
    e.front = Window(0);
    let (_, told, _) = fly(&mut e, vec![vec![]], true);
    assert!(told.iter().all(|t| t.ok) && told.iter().any(|t| t.text.contains("no other window is open")), "{:?}", told.iter().map(|t| &t.text).collect::<Vec<_>>());
}

#[test]
fn waits_for_websites_to_become_tabs() {
    let open = |n: &str| step(Act::Open(n.into()), Effect::None);
    let mut d = Fake { browser: true, ..Default::default() };
    let (_, told, _) = fly(&mut d, vec![vec![open("amazon.in"), open("www.flipkart.com")]], true);
    let names: Vec<&String> = told[1].tabs.iter().map(|t| &t.0).collect();
    assert!(names.iter().any(|n| n.contains("amazon")) && names.iter().any(|n| n.contains("flipkart")), "{names:?}");
    // A page without its name yet doesn't hold everything up.
    let mut d = Fake { browser: true, slow: true, ..Default::default() };
    let since = std::time::Instant::now();
    let (_, told, _) = fly(&mut d, vec![vec![open("amazon.in"), open("www.flipkart.com")]], true);
    assert!(told[1].tabs.len() == 2 && told[1].text.contains("still be loading"), "{:?}", told[1].text);
    assert!(since.elapsed() < Duration::from_secs(3), "{:?}", since.elapsed());
    assert_eq!((super::site_word("https://www.amazon.in/s?k=milk"), super::site_word("Claude")), (Some("amazon".into()), None));
}

#[test]
fn closing_a_website_closes_its_tab_not_the_browser() {
    let close = |n: &str| vec![step(Act::CloseWindow(n.into()), Effect::None)];
    let mut d = with_tabs(0);
    // As a browser calls its window: the tab in front, then its own name.
    d.others = vec![(Window(7), "Inbox - Mail - Brave".into())];
    let (_, told, _) = fly(&mut d, vec![close("Mail")], true);
    assert!(told[1].ok, "{:?}", told[1].text);
    assert!(!d.log.iter().any(|l| l.starts_with("Close")), "the browser stays: {:?}", d.log);
    assert_eq!(d.tabs.len(), 4);
    assert!(d.tabs.iter().all(|t| t.0.name != "Mail"));
    // Its own name still closes the browser.
    let mut b = with_tabs(0);
    b.others = vec![(Window(7), "Brave".into())];
    fly(&mut b, vec![close("Brave")], true);
    assert_eq!(b.log.iter().filter(|l| l.starts_with("Close")).count(), 1);
    assert_eq!(b.tabs.len(), 5);
}

#[test]
fn a_window_left_in_the_back_gets_help() {
    let mut d = Fake { late: Some(Window(9)), ..Default::default() };
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(5), open: ms(4000), key: ms(0), show: ms(1) };
    d.front = APP;
    let (ctl, mut ai) = (Control::default(), Script(vec![vec![step(Act::Open("Settings".into()), Effect::None)]], vec![]));
    assert!(ctl.begin());
    let began = std::time::Instant::now();
    pilot("open it", APP, &mut d, &mut ai, &ctl, AskMode::WhenItMatters, time, true, &mut |_| {});
    assert!(began.elapsed() < ms(1200), "not the full wait: {:?}", began.elapsed());
    assert_eq!(d.front, Window(9));
}

#[test]
fn done_without_doing_anything_does_not_count() {
    let mut d = with_tabs(0);
    d.front = APP;
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(10), open: ms(60), key: ms(0), show: ms(1) };
    let (ctl, mut ai) = (Control::default(), Lazy(vec![]));
    assert!(ctl.begin());
    pilot("close every tab", APP, &mut d, &mut ai, &ctl, AskMode::WhenItMatters, time, true, &mut |e| if let Event::Ask(_) = e { ctl.answer(true) });
    assert_eq!(ai.0, ["close every tab", "close every tab but not Amazon"]);
    assert_eq!(d.tabs.len(), 2);
}

#[test]
fn never_closes_what_should_stay() {
    let others = |k: &[&str]| step(Act::CloseOthers(k.iter().map(|k| k.to_string()).collect()), Effect::None);
    let close = |n: &[usize]| step(Act::CloseTabs(n.to_vec()), Effect::None);
    let mut d = with_tabs(0);
    // Both Amazon tabs stay, and later it changes its mind about one.
    let (asked, told, _) = fly(&mut d, vec![vec![others(&["ama zon"])], vec![close(&[2])]], true);
    assert!(asked.is_empty());
    assert_eq!(d.tabs.len(), 2);
    assert!(told[1].ok && !told[2].ok && told[2].text.contains("wants to keep"), "{}", told[2].text);
    // A word that fits no tab closes nothing at all.
    for k in [&["Reddit"][..], &["Mail", "Reddit"], &[]] {
        let mut d = with_tabs(0);
        let (asked, told, _) = fly(&mut d, vec![vec![others(k)]], true);
        assert!(asked.is_empty() && !told[1].ok && d.tabs.len() == 5, "{k:?} {}", told[1].text);
    }
    assert!(keeps(&["YouTube".into()], "Funny cats - YouTube") && !keeps(&["".into()], "Mail") && !keeps(&[], "Mail"));
}

#[test]
fn keeps_tabs_after_a_wrong_number() {
    let mut d = with_tabs(0);
    let (asked, told, _) = fly(&mut d, vec![vec![step(Act::CloseTabs(vec![1, 9]), Effect::None)]], true);
    assert!(asked.is_empty() && !told[1].ok && d.tabs.len() == 5);
}

#[test]
fn says_so_when_a_tab_stays_open() {
    let mut d = with_tabs(3);
    let (_, told, _) = fly(&mut d, vec![vec![step(Act::CloseTabs(vec![1, 3, 5]), Effect::None)]], true);
    assert!(told[1].text.contains("1 of 3 tabs closed, but “News” stays open"), "{}", told[1].text);
    assert!(d.tabs.iter().any(|t| t.0.id == [5]));
}

#[test]
fn the_rest_of_the_sentence_comes_before_anything_is_done() {
    let mut d = with_tabs(0);
    d.front = APP;
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(10), open: ms(60), key: ms(0), show: ms(1) };
    let ctl = Control::default();
    assert!(ctl.begin() && !ctl.add("too early"));
    let all = step(Act::CloseTabs(vec![1, 2, 3, 4, 5]), Effect::None);
    let others = step(Act::CloseTabs(vec![1, 3, 5]), Effect::None);
    let mut ai = Chatty(vec![("just keep Amazon open", vec![all]), ("", vec![others]), ("then scroll down", vec![])], vec![], vec![]);
    let (mut asked, mut last) = (vec![], Event::Paused);
    pilot("close all tabs", APP, &mut d, &mut ai, &ctl, AskMode::WhenItMatters, time, true, &mut |e| match e {
        Event::Ask(q) => {
            asked.push(q.title);
            ctl.answer(true);
        }
        e => last = e,
    });
    assert!(asked.is_empty());
    assert!(ai.1[1].text.contains(HELD) && ai.1[1].text.contains("“just keep Amazon open”") && !ai.1[1].ok);
    assert_eq!(d.tabs.len(), 2);
    assert_eq!(ai.2, ["close all tabs", "then scroll down"], "words after the last step are the next request");
    assert_eq!(last, Event::Done("And that too".into()));
    assert!(!ctl.add("too late"));
}

/// Does its steps without a word, and counts how often it was asked.
struct Quiet(Vec<Step>, Vec<Seen>);

impl Pilot for Quiet {
    fn fly(&mut self, _: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        self.1.push(seen);
        crew.act(&self.0.clone(), true)?;
        Ok(String::new())
    }
}

/// Returns what the AI was told, or nothing if it wasn't asked.
fn ask_for(d: &mut Fake, request: &str, steps: Vec<Step>) -> Option<Seen> {
    let ms = Duration::from_millis;
    let time = Timing { answer: ms(400), settle: ms(2), open: ms(20), key: ms(0), show: ms(1) };
    d.front = APP;
    let ctl = Control::default();
    assert!(ctl.begin());
    let mut ai = Quiet(steps, vec![]);
    pilot(request, APP, d, &mut ai, &ctl, AskMode::WhenItMatters, time, true, &mut |e| {
        if let Event::Ask(_) = e {
            ctl.answer(true);
        }
    });
    ai.1.pop()
}

fn learner(app: &str, name: &str, role: i32) -> Fake {
    let mut view = page_with(name);
    view.app = app.into();
    view.items[0].found.role = role;
    Fake { still: true, view, name: name.into(), role, memory: Some(Default::default()), ..Default::default() }
}

fn on(d: &Fake, act: Act) -> Step {
    let r = d.view.items[0].found.rect;
    Step { act, at: Some((((r.x + r.w / 2 - 100) as f32) / 1000.0, ((r.y + r.h / 2) as f32) / 500.0)), size: None, effect: Effect::None }
}

fn always() -> Step {
    Step { act: Act::Always, at: None, size: None, effect: Effect::None }
}

#[test]
fn the_third_time_goes_without_the_ai() {
    let mut d = learner("paint", "Export", 50000);
    let steps = vec![on(&d, Act::Click(ClickKind::Single)), always()];
    assert!(ask_for(&mut d, "export this", steps.clone()).is_some());
    let told = ask_for(&mut d, "Export this!", steps.clone()).unwrap();
    assert!(told.text.contains("click “Export”"), "{}", told.text);
    d.log.clear();
    assert!(ask_for(&mut d, "export this", vec![]).is_none(), "it knows the way by now");
    assert_eq!(d.log.len(), 1, "{:?}", d.log);
    // The button is gone: the AI takes over, and the old way is forgotten.
    d.view.items[0].found.name = "Share".into();
    d.name = "Share".into();
    d.log.clear();
    assert!(ask_for(&mut d, "export this", vec![step(Act::Wait, Effect::None)]).is_some());
    assert!(d.log.is_empty(), "{:?}", d.log);
    assert!(d.memory.as_ref().unwrap().hints("paint", "export this").is_none());
    // In another app nothing of this counts.
    let mut other = learner("excel", "Export", 50000);
    other.memory = d.memory.take();
    assert!(ask_for(&mut other, "export this", vec![step(Act::Wait, Effect::None)]).is_some());
}

#[test]
fn the_volume_is_there_at_once_in_every_app() {
    let mut d = learner("paint", "Export", 50000);
    let pc = |p: Pc| vec![Step { act: Act::Pc(p), at: None, size: None, effect: Effect::None }, always()];
    for _ in 0..2 {
        assert!(ask_for(&mut d, "ശബ്ദം 40 ആക്കുക", pc(Pc::Volume(crate::notes::Level::To(40)))).is_some());
    }
    d.view.app = "WhatsApp".into();
    d.gone = Some(APP);
    d.log.clear();
    assert!(ask_for(&mut d, "ശബ്ദം 40 ആക്കുക", vec![]).is_none(), "and no window is looked at");
    assert_eq!(d.log, ["Volume(To(40))"]);
    // A reminder is a new one every time.
    let mut d = learner("paint", "Export", 50000);
    for _ in 0..3 {
        assert!(ask_for(&mut d, "remind me in ten minutes", pc(Pc::Remind { when: "+10".into(), every: Default::default(), text: "x".into() })).is_some());
    }
}

#[test]
fn what_must_never_be_learned() {
    let single = Act::Click(ClickKind::Single);
    let with = |effect: Effect, s: Step| Step { effect, ..s };
    // App, name, kind, and what comes with it.
    let cases: Vec<(&str, &str, &str, i32, Vec<Step>)> = vec![
        ("not said to be the same", "paint", "Export", 50000, vec![]),
        ("a file in a list", "paint", "Holiday.docx", 50007, vec![always()]),
        ("a link", "paint", "Sam’s party", 50005, vec![always()]),
        ("a chat", "WhatsApp", "Export", 50000, vec![always()]),
        ("typed words", "paint", "Export", 50000, vec![step(Act::Type("secret".into()), Effect::None), always()]),
        ("enter", "paint", "Export", 50000, vec![press(Key::Enter), always()]),
        ("a deletion", "paint", "Delete", 50000, vec![always()]),
        ("something sent", "paint", "Export", 50000, vec![with(Effect::Send, press(Key::F(5))), always()]),
    ];
    for (what, app, name, role, more) in cases {
        let mut d = learner(app, name, role);
        let mut steps = vec![on(&d, single.clone())];
        steps.extend(more);
        for _ in 0..3 {
            assert!(ask_for(&mut d, "do that thing", steps.clone()).is_some(), "{what}");
        }
        assert!(d.memory.as_ref().unwrap().hints(app, "do that thing").is_none(), "{what}");
    }
}

#[test]
fn an_icon_that_lights_up_is_still_the_same_one() {
    let mut d = learner("paint", "Export", 50000);
    d.name = String::new();
    d.view.items.clear();
    let at = |act: Act| Step { act, at: Some((0.5, 0.5)), size: None, effect: Effect::None };
    let steps = vec![at(Act::Click(ClickKind::Single)), at(Act::Called("Share".into())), always()];
    for (key, asks) in [("00ff00ff00ff00ff", true), ("00ff00ff00ff00fe", true), ("00ff00ff00ff00fc", false)] {
        d.view.icons = vec![Icon { key: format!("px:6x6:{key}"), name: String::new(), rect: Rect { x: 580, y: 230, w: 40, h: 40 } }];
        assert_eq!(ask_for(&mut d, "share it", steps.clone()).is_some(), asks, "{key}");
    }
}

#[test]
fn an_icon_gets_its_name_once() {
    let mut d = learner("paint", "Export", 50000);
    d.name = String::new();
    d.view.items.clear();
    d.view.icons = vec![Icon { key: "px:6x6:00ff00ff00ff00ff".into(), name: String::new(), rect: Rect { x: 580, y: 230, w: 40, h: 40 } }];
    let at = |act: Act| Step { act, at: Some((0.5, 0.5)), size: None, effect: Effect::None };
    let seen = ask_for(&mut d, "attach something", vec![at(Act::Click(ClickKind::Single)), at(Act::Called("Attach file".into()))]).unwrap();
    assert_eq!((seen.things[0].kind, &seen.things[0].name[..]), ("icon", "?"));
    let seen = ask_for(&mut d, "attach another", vec![step(Act::Wait, Effect::None)]).unwrap();
    assert_eq!(&seen.things[0].name, "Attach file");
    // What it's called can be a reason to ask, even if the app says nothing.
    d.memory.as_mut().unwrap().name_icon("paint", "px:6x6:00ff00ff00ff00ff", "Delete");
    let (asked, ..) = fly(&mut d, vec![vec![at(Act::Click(ClickKind::Single))]], false);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].title.contains("Delete"));
}
