//! Turns a typed request into steps. A request either matches completely or not
//! at all: Serene never guesses half of one.
use crate::parts;
use crate::run::Found;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    Escape,
    Space,
    Backspace,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    F(u8),
    VolumeUp,
    VolumeDown,
    Mute,
    PlayPause,
    NextTrack,
    PreviousTrack,
}

impl Key {
    /// Windows handles these itself, whichever app is in front.
    pub fn media(self) -> bool {
        use Key::*;
        matches!(self, VolumeUp | VolumeDown | Mute | PlayPause | NextTrack | PreviousTrack)
    }
}

/// What can be done to a whole window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Minimize,
    Maximize,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: Key,
}

impl Chord {
    pub const fn new(key: Key) -> Self {
        Chord { ctrl: false, alt: false, shift: false, win: false, key }
    }
    const fn ctrl(key: Key) -> Self {
        Chord { ctrl: true, ..Chord::new(key) }
    }
    const fn alt(key: Key) -> Self {
        Chord { alt: true, ..Chord::new(key) }
    }
    const fn shift(mut self) -> Self {
        self.shift = true;
        self
    }
    /// “Ctrl + Shift + T”
    pub fn label(&self) -> String {
        let mut parts = vec![];
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Windows")] {
            if on {
                parts.push(name.to_string());
            }
        }
        parts.push(match self.key {
            Key::Char(c) => c.to_uppercase().to_string(),
            Key::F(n) => format!("F{n}"),
            Key::PageUp => "Page Up".into(),
            Key::PageDown => "Page Down".into(),
            Key::VolumeUp => "Volume Up".into(),
            Key::VolumeDown => "Volume Down".into(),
            Key::PlayPause => "Play/Pause".into(),
            Key::NextTrack => "Next Track".into(),
            Key::PreviousTrack => "Previous Track".into(),
            other => format!("{other:?}"),
        });
        parts.join(" + ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickKind {
    Single,
    Double,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Open(String),
    /// Looks something up on the web. `None` uses the default browser.
    Search { query: String, browser: Option<String> },
    /// A website, by its full address.
    Visit { name: String, address: String, browser: Option<String> },
    /// Looks something up inside a site, or asks an assistant there.
    Inside { site: crate::site::Site, query: String, browser: Option<String> },
    /// Positive scrolls down. 120 is one notch of a mouse wheel.
    Scroll(i32),
    Keys { chord: Chord, doing: &'static str, done: &'static str },
    Press(Chord),
    Frame(Frame),
    Type(String),
    Point(String),
    ClickNamed(String),
    ClickHere(ClickKind),
    Label(String),
    /// One exact control, picked from the list of what's on the screen.
    ClickItem(Found),
    PointItem(Found),
    /// An open app or window, by its name. It doesn't have to be in front.
    CloseApp(String),
}

impl Command {
    pub fn doing(&self) -> String {
        match self {
            Command::Open(n) => format!("Opening {n}"),
            Command::Search { query, .. } => format!("Searching for {query}"),
            Command::Visit { name, .. } => format!("Opening {name}"),
            Command::Inside { site, query, .. } if site.chat() => format!("Asking {}: {query}", site.name),
            Command::Inside { site, query, .. } => format!("Searching {} for {query}", site.name),
            Command::Scroll(n) if *n > 0 => "Scrolling down".into(),
            Command::Scroll(_) => "Scrolling up".into(),
            Command::Keys { doing, .. } => doing.to_string(),
            Command::Press(c) => format!("Pressing {}", c.label()),
            Command::Frame(Frame::Minimize) => "Minimizing the window".into(),
            Command::Frame(Frame::Maximize) => "Maximizing the window".into(),
            Command::Frame(Frame::Close) => "Closing the window".into(),
            Command::Type(_) => "Typing".into(),
            Command::Point(n) => format!("Looking for {n}"),
            Command::ClickNamed(n) => format!("Clicking {n}"),
            Command::ClickHere(_) => "Clicking".into(),
            Command::Label(_) => "Showing a label".into(),
            Command::ClickItem(f) => format!("Clicking {}", f.name),
            Command::PointItem(f) => format!("Pointing to {}", f.name),
            Command::CloseApp(n) => format!("Closing {n}"),
        }
    }
}

/// The examples shown by `help`.
pub const EXAMPLES: &[&str] = &[
    "open downloads",
    "open youtube in a new tab",
    "open chrome and search cute cats",
    "open chatgpt and ask for dinner ideas",
    "search youtube for guitar lessons",
    "open notepad then type Hello",
    "scroll down a bit",
    "point to Save",
    "click Save",
    "new tab",
    "press ctrl+s",
];

const MAX_STEPS: usize = 8;
const MAX_TEXT: usize = 2000;

/// `None` means Serene doesn't know this request.
pub fn parse(request: &str) -> Option<Vec<Command>> {
    let text = polite(request.trim());
    if text.is_empty() || text.chars().count() > MAX_TEXT {
        return None;
    }
    // “type cats in the search box”: the box has to be found first.
    if crate::pick::into_box(text).is_some() {
        return None;
    }
    let whole = |t: &str| exact(t).filter(|s| !s.iter().any(muddled)).or_else(|| in_parts(t));
    whole(text).or_else(|| whole(&fix_first_word(text)?)).map(joined)
}

/// The name of an app or a search that has the next instruction in it too.
fn muddled(c: &Command) -> bool {
    match c {
        Command::Open(n) => n.contains('@') || n.to_lowercase().contains(" search ") || parts::goes_on(n) || parts::pieces(&format!("open {n}")).len() > 1,
        Command::Search { query, .. } => parts::goes_on(query),
        // Somebody can ask an assistant anything.
        Command::Inside { site, query, .. } => !site.chat() && parts::goes_on(query),
        _ => false,
    }
}

/// “open my browser open gmail”: every part has to be a command, or none is.
fn in_parts(text: &str) -> Option<Vec<Command>> {
    let all = parts::pieces(text);
    if !(2..=MAX_STEPS).contains(&all.len()) {
        return None;
    }
    let steps: Vec<Command> = all.iter().map(|p| exact(p)).collect::<Option<Vec<_>>>()?.concat();
    let (mut browsing, mut fine) = (false, steps.len() <= MAX_STEPS);
    for (i, s) in steps.iter().enumerate() {
        fine &= !muddled(s);
        match s {
            Command::Open(n) => browsing = browser(n).is_some(),
            Command::Visit { .. } | Command::Inside { .. } => browsing = true,
            // In an app, “search” isn't a web search, and play could stop what it just started.
            Command::Search { .. } => fine &= i == 0 || browsing,
            Command::Keys { chord, .. } => fine &= i == 0 || !chord.key.media(),
            Command::ClickNamed(n) | Command::Point(n) => fine &= !crate::plain::points_at_something(n),
            _ => {}
        }
    }
    fine.then_some(steps)
}

/// “open Chrome, open YouTube” is one step: YouTube, in Chrome. And a new draft
/// needs no Gmail window of its own.
fn joined(steps: Vec<Command>) -> Vec<Command> {
    if steps.len() < 2 {
        return steps;
    }
    let (mut out, mut which, mut opened): (Vec<Command>, Option<String>, bool) = (vec![], None, false);
    for mut s in steps {
        if let Command::Open(n) = &s {
            let app = ["spotify", "whatsapp", "outlook", "chatgpt", "claude"].contains(&n.to_lowercase().as_str());
            if let Some(v) = visit(n, None).filter(|_| !app && opened) {
                s = v;
            }
        }
        match &mut s {
            Command::Visit { browser, .. } | Command::Search { browser, .. } | Command::Inside { browser, .. } => {
                if browser.is_none() {
                    browser.clone_from(&which);
                }
                // The browser opens with the page.
                if matches!(out.last(), Some(Command::Open(n)) if opened && self::browser(n).is_some()) {
                    out.pop();
                }
            }
            Command::Open(n) => (opened, which) = self::browser(n).map_or((false, None), |b| (true, b)),
            _ => {}
        }
        if matches!(&s, Command::Visit { address, .. } if crate::site::is_draft(address)) && matches!(out.last(), Some(Command::Visit { name, .. } | Command::Open(name)) if crate::site::known(name).is_some_and(|a| a == "https://mail.google.com")) {
            out.pop();
        }
        out.push(s);
    }
    out
}

/// Safe to repeat, and safe to run the moment it's heard.
fn simple(c: &Command) -> bool {
    match c {
        Command::Scroll(_) => true,
        // Closing, pasting and saving change things, so a misheard one shouldn't just run.
        Command::Keys { chord, .. } => !(chord.ctrl && matches!(chord.key, Key::Char('w' | 'v' | 'x' | 's' | 'p'))),
        Command::Frame(f) => *f != Frame::Close,
        _ => false,
    }
}

/// Scrolling, tabs and keys: there's no name in it that could be misheard.
pub fn no_names(request: &str) -> bool {
    parse(request).is_some_and(|s| s.iter().all(simple))
}

/// Are these words a whole command that runs without the AI? “Click” can go on
/// with “the second one”, and a search with more words, so those aren't.
pub fn whole_command(request: &str) -> bool {
    let lower = request.to_lowercase();
    let last = lower.trim_end_matches(['.', '!', '?', ',']).split_whitespace().last().unwrap_or("");
    if ["the", "a", "an", "my", "new", "and", "then", "with", "to", "in", "on", "for", "up", "another", "from", "of"].contains(&last) {
        return false;
    }
    parse(request).is_some_and(|s| {
        s.iter().all(|c| match c {
            // A question usually follows, so wait for it.
            Command::Visit { name, .. } | Command::Open(name) if crate::site::searchable(name).is_some_and(|s| s.chat()) => false,
            // “…saying I’ll be late” may follow.
            Command::Visit { address, .. } => !crate::site::is_draft(address),
            // Just “YouTube” may go on with “search for cats”.
            Command::Open(n) => n.split_whitespace().count() <= 3 && lower.split_whitespace().count() > 1,
            c => simple(c),
        })
    })
}

/// Starts like “open Spotify and play music”. Speech recognition hears these
/// best with a hint about app names. It often writes “opened” or “opens”.
pub fn names_an_app(request: &str) -> bool {
    // “open ChatGPT and search for…” goes on with ordinary words.
    if parse(request).is_some_and(|s| s.iter().any(|c| matches!(c, Command::Inside { .. } | Command::Search { .. }))) {
        return false;
    }
    // A long request has more in it than a name.
    request.split_whitespace().count() <= 7 && request.split_whitespace().next().is_some_and(|w| ["open", "opens", "opened", "launch"].contains(&w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str()))
}

/// “again”, “a little more”: the last command once more.
pub fn repeat(request: &str, last: &[Command]) -> Option<Vec<Command>> {
    let r = request.trim().trim_end_matches(['.', '!']).to_lowercase();
    let r = r.strip_suffix(" please").unwrap_or(&r);
    let c = last.first()?;
    // Turning the volume up is several presses of one key.
    if !simple(c) || last.iter().any(|l| l != c) {
        return None;
    }
    match (r, c) {
        ("again" | "do it again" | "do that again" | "one more time" | "once more" | "more" | "keep going", _) => Some(last.to_vec()),
        ("a little more" | "a bit more" | "little more" | "bit more", Command::Scroll(n)) => Some(vec![Command::Scroll(240 * n.signum())]),
        _ => None,
    }
}

/// The words a request can start with.
const VERBS: &[&str] = &["open", "launch", "start", "search", "google", "scroll", "click", "point", "press", "type", "label"];

/// “oepn chrome” → “open chrome”. Only for swapped, missing or extra letters:
/// “clock” is a different word from “click”.
fn fix_first_word(text: &str) -> Option<String> {
    let (first, rest) = text.split_once(' ')?;
    let first = first.to_lowercase();
    let mut fits = VERBS.iter().filter(|v| first.len() >= 4 && slip(&first, v));
    let verb = fits.next()?;
    fits.next().is_none().then(|| format!("{verb} {rest}"))
}

/// Is `a` the word `b` with one typing slip?
pub fn slip(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if a.len() == b.len() {
        return same + 1 < a.len() && a[same] == b[same + 1] && a[same + 1] == b[same] && a[same + 2..] == b[same + 2..];
    }
    let (long, short) = if a.len() > b.len() { (&a, &b) } else { (&b, &a) };
    long.len() == short.len() + 1 && long[same + 1..] == short[same..]
}

pub const BROWSERS: &[&str] = &["chrome", "google chrome", "edge", "microsoft edge", "firefox", "brave", "opera", "browser", "my browser", "the browser"];

fn browser(name: &str) -> Option<Option<String>> {
    let n = name.trim().to_lowercase();
    BROWSERS.contains(&n.as_str()).then(|| (!n.ends_with("browser")).then_some(n))
}

/// “search for X”, “google X”, “search X in chrome”
fn search(text: &str) -> Option<Command> {
    let rest = ["search the web for ", "search google for ", "search for ", "search up ", "search ", "google for ", "google ", "look up "]
        .iter()
        .find_map(|p| strip(text, p))?;
    let lower = rest.to_ascii_lowercase();
    for p in [" in ", " on ", " using ", " with "] {
        if let Some(i) = lower.rfind(p) {
            let end = &rest[i + p.len()..];
            if let Some(b) = browser(end) {
                return words(&rest[..i]).map(|query| Command::Search { query, browser: b });
            }
            if ["google", "the web", "the internet"].contains(&end.to_ascii_lowercase().as_str()) {
                return words(&rest[..i]).map(|query| Command::Search { query, browser: None });
            }
        }
    }
    words(rest).map(|query| Command::Search { query, browser: None })
}

/// “search youtube for X”, “open chatgpt and search X”, “find X on amazon”, “ask chatgpt X”
fn inside(text: &str) -> Option<Command> {
    const ASKS: &[&str] = &["ask it to ", "ask it about ", "ask it for ", "ask it ", "ask about ", "ask for ", "ask to ", "ask ", "tell it to ", "type "];
    // These words belong to the question.
    const KEEPS: &[&str] = &["tell me ", "write ", "explain ", "give me ", "help me ", "make me ", "create ", "translate ", "summarize ", "how ", "what ", "why "];
    const FINDS: &[&str] = &["search on it for ", "search on it ", "search in it for ", "search in it ", "search there for ", "search for ", "search up ", "search it for ", "search ", "look up ", "look for ", "find me ", "find ", "play ", "watch ", "put on "];
    const OPENS: &[&str] = &["open up ", "open ", "launch ", "start ", "go to ", "visit ", "take me to ", "go on ", "navigate to ", "use "];
    let heard = crate::site::hear(text);
    let text = heard.trim().trim_end_matches(['.', '!', '?']).trim();
    let text = text.strip_suffix(" please").unwrap_or(text);
    let after = |t: &str, any: &[&str]| any.iter().find_map(|p| strip(t, p)).map(str::to_string);
    let make = |site, query: &str, browser| {
        let query = words(query)?;
        // “search this” needs the AI to know what “this” is.
        let empty = ["this", "that", "it", "something", "for", "for this", "for that", "for it"].contains(&query.to_lowercase().as_str());
        (!empty).then_some(Command::Inside { site, query, browser })
    };
    let asked = ["ask ", "use ", "get ", "have ", "tell "].iter().find_map(|p| strip(text, p));
    if let Some((site, rest)) = asked.and_then(crate::site::leading).filter(|(s, r)| s.chat() && (strip(text, "ask ").is_some() || r.starts_with(" to "))) {
        let rest = rest.trim_start_matches([' ', ',']);
        return make(site, &after(rest, &["to ", "about ", "for "]).unwrap_or(rest.into()), None);
    }
    if let Some((site, rest)) = strip(text, "search ").and_then(crate::site::leading) {
        if let Some(query) = strip(rest.trim_start(), "for ") {
            let (query, which) = in_browser(query);
            return make(site, query, which);
        }
    }
    if let Some(rest) = after(text, FINDS) {
        let (rest, which) = in_browser(&rest);
        let lower = rest.to_ascii_lowercase();
        let (i, site) = [" on ", " in ", " using ", " with "].iter().filter_map(|p| lower.rfind(p).and_then(|i| Some((i, crate::site::searchable(&rest[i + p.len()..])?)))).max_by_key(|(i, _)| *i)?;
        return make(site, &rest[..i], which);
    }
    if let Some((site, rest)) = ["look on ", "look in ", "check "].iter().find_map(|p| strip(text, p)).and_then(crate::site::leading) {
        return make(site, strip(rest.trim_start(), "for ")?, None);
    }
    let opened = after(text, OPENS);
    let rest = opened.as_deref().unwrap_or(text);
    let lower = rest.to_ascii_lowercase();
    const JOINS: &[&str] = &[" and then ", ", then ", ", and ", " then ", " and ", ", ", " "];
    // “open chrome and go to chatgpt and ask…”
    if opened.is_some() {
        for join in JOINS {
            let Some(i) = lower.find(join) else { continue };
            let which = if ["a new tab", "new tab", "a tab"].contains(&&lower[..i]) { Some(None) } else { browser(&lower[..i]) };
            if let (Some(which), Some(Command::Inside { site, query, browser })) = (which, inside(&rest[i + join.len()..])) {
                return Some(Command::Inside { site, query, browser: browser.or(which) });
            }
        }
    }
    let (site, rest) = crate::site::leading(rest)?;
    let lower = rest.to_ascii_lowercase();
    for join in JOINS {
        for (i, _) in lower.match_indices(join) {
            let (how, next) = (&rest[..i], &rest[i + join.len()..]);
            let Some(which) = only_where(how) else { continue };
            let next = strip(next, "then ").unwrap_or(next);
            let query = after(next, FINDS).filter(|_| !(site.chat() && ["play ", "watch "].iter().any(|p| strip(next, p).is_some()))).or_else(|| after(next, ASKS).filter(|_| site.chat()))
                .or_else(|| KEEPS.iter().any(|k| *join != " " && strip(next, k).is_some()).then(|| next.to_string()).filter(|_| site.chat()));
            if let Some(query) = query {
                let (query, other) = in_browser(&query);
                return make(site, query, other.or(which));
            }
        }
    }
    None
}

/// “cats in chrome” → “cats”, Chrome
fn in_browser(text: &str) -> (&str, Option<String>) {
    let lower = text.to_ascii_lowercase();
    let found = [" in ", " on ", " using "].iter().find_map(|p| lower.rfind(p).and_then(|i| Some((i, browser(&lower[i + p.len()..])?))));
    found.map_or((text, None), |(i, b)| (text[..i].trim_end(), b))
}

/// Nothing but where to open it: “in my browser”, “in a new tab in chrome”.
fn only_where(text: &str) -> Option<Option<String>> {
    let lower = format!(" {} ", text.trim().to_ascii_lowercase());
    let left = [" in a new tab ", " in new tab ", " in another tab ", " website ", " app "].iter().fold(lower, |l, p| l.replacen(p, " ", 1));
    let left = left.trim();
    if left.is_empty() {
        return Some(None);
    }
    ["in ", "on ", "using "].iter().find_map(|p| browser(left.strip_prefix(p)?))
}

fn words(q: &str) -> Option<String> {
    let q = q.trim().trim_matches(['"', '“', '”']).trim();
    (!q.is_empty() && q.chars().count() <= 300 && !q.chars().any(char::is_control)).then(|| q.to_string())
}

/// “open chrome and search X” is one step. “open notepad and type X” is two.
fn open_and(text: &str) -> Option<Vec<Command>> {
    let rest = ["open up ", "open ", "launch ", "start "].iter().find_map(|p| strip(text, p))?;
    let lower = rest.to_ascii_lowercase();
    for join in [" and then ", ", then ", " then ", " and ", ", ", " "] {
        for (i, _) in lower.match_indices(join) {
            let (app, next) = (&rest[..i], &rest[i + join.len()..]);
            if let (Some(b), Some(Command::Search { query, .. })) = (browser(app), search(next)) {
                return Some(vec![Command::Search { query, browser: b }]);
            }
            if join != " " {
                if let (Some(app), Some(mut more)) = (name(app), exact(next)) {
                    // “search” in an app that isn't a browser isn't a web search.
                    // Play or pause could stop what the app has just started.
                    let media = more.iter().any(|c| matches!(c, Command::Keys { chord, .. } if chord.key.media()));
                    if !media && !matches!(more[0], Command::Search { .. }) {
                        let mut first = tabs(&format!("open {app}")).unwrap_or_else(|| vec![Command::Open(app)]);
                        first.append(&mut more);
                        return Some(first);
                    }
                }
            }
        }
    }
    None
}

fn visit(name: &str, browser: Option<String>) -> Option<Command> {
    Some(Command::Visit { name: name.trim().to_string(), address: crate::site::address(name)?, browser })
}

/// “open a new tab”, “open 3 tabs”, “open youtube and gmail in new tabs”
fn tabs(text: &str) -> Option<Vec<Command>> {
    let text = text.trim_end_matches(['.', '!', '?']).trim();
    let text = text.strip_suffix(" please").unwrap_or(text);
    let opens = ["open up ", "open ", "launch ", "start ", "create ", "make ", "give me "].iter().find_map(|p| strip(text, p));
    let goes = ["go to ", "visit ", "take me to "].iter().find_map(|p| strip(text, p));
    let mut rest = opens.or(goes)?;
    let (mut which, mut new_tab, mut chosen) = (None, false, false);
    // “in a new tab in chrome”, in either order.
    for _ in 0..2 {
        let lower = rest.to_ascii_lowercase();
        if let Some(e) = [" in a new tab", " in new tab", " in another tab", " in new tabs", " in a tab", " in separate tabs", " on a new tab"].iter().find(|e| lower.ends_with(*e)) {
            rest = &rest[..rest.len() - e.len()];
            new_tab = true;
        } else if let Some((i, b)) = [" in ", " on ", " using "].iter().find_map(|p| lower.rfind(p).and_then(|i| Some((i, browser(&lower[i + p.len()..])?)))) {
            rest = &rest[..i];
            (which, chosen) = (b, true);
        }
    }
    let lower = rest.trim().to_ascii_lowercase();
    if opens.is_some() && !new_tab {
        let mut words: Vec<&str> = lower.split_whitespace().filter(|w| !["new", "more", "browser", "empty", "blank"].contains(w)).collect();
        if matches!(words.pop(), Some("tab" | "tabs")) {
            let n = match words[..] {
                [] | ["a"] | ["another"] | ["one"] | ["1"] => Some(1),
                ["two"] | ["2"] => Some(2),
                ["three"] | ["3"] => Some(3),
                ["four"] | ["4"] => Some(4),
                ["five"] | ["5"] => Some(5),
                _ => None,
            };
            if let Some(n) = n {
                let one = if chosen { visit("google", which)? } else { fixed("new tab")? };
                return Some(vec![one; n]);
            }
        }
    }
    // “open a tab with youtube”, “open a new tab and search cats”
    if opens.is_some() {
        let after = ["a new ", "another new ", "another ", "a ", "new ", ""].iter().find_map(|p| strip(rest, p)?.trim_start().get(..4).filter(|t| t.eq_ignore_ascii_case("tab ")).map(|_| &rest[p.len() + 4..]));
        if let Some(after) = after {
            if let Some(Command::Search { query, browser }) = search(after.strip_prefix("and ").unwrap_or(after)) {
                return Some(vec![Command::Search { query, browser: browser.or(which) }]);
            }
            let what = ["with ", "for ", "to ", "and go to ", "and open ", "on "].iter().find_map(|p| strip(after, p))?;
            return visit(what, which.clone()).or_else(|| words(what).map(|query| Command::Search { query, browser: which })).map(|c| vec![c]);
        }
    }
    let site = |n: &str| {
        let n = n.trim();
        visit(strip(n, "the ").or(strip(n, "my ")).unwrap_or(n), which.clone())
    };
    let sites: Option<Vec<Command>> = lower.replace(" and ", ",").split(',').filter(|p| !p.trim().is_empty()).map(site).collect();
    let sites = sites.filter(|s| !s.is_empty() && s.len() <= MAX_STEPS)?;
    // “open spotify” means the app, if there is one.
    let app = sites.len() == 1 && opens.is_some() && !new_tab && !chosen && crate::site::known(&lower).is_some();
    (!app).then_some(sites)
}

fn exact(text: &str) -> Option<Vec<Command>> {
    let plain = crate::plain::say(text);
    let text = &plain[..];
    // One press changes the volume by only 2%.
    if let "volume up" | "volume down" = text {
        return Some(vec![fixed(text)?; 5]);
    }
    if let Some(names) = strip(text, "open ").and_then(crate::plain::several) {
        if names.iter().any(|n| crate::site::known(n).is_none()) {
            return Some(names.into_iter().map(Command::Open).collect());
        }
    }
    if let Some(to) = parts::email_to(text) {
        return Some(vec![Command::Visit { address: crate::site::draft(&to, "")?, name: format!("a draft to {to}"), browser: None }]);
    }
    if let Some(c) = inside(text) {
        return Some(vec![c]);
    }
    if let Some(steps) = tabs(text) {
        return Some(steps);
    }
    if let Some(steps) = open_and(text) {
        return (steps.len() <= MAX_STEPS).then_some(steps);
    }
    // Split on “then” only if every part is a command. Otherwise “type now and
    // then” would lose its last word.
    let parts = split_then(text);
    if parts.len() > 1 && parts.len() <= MAX_STEPS {
        if let Some(steps) = parts.iter().map(|p| one(&crate::plain::say(polite(p.trim())))).collect::<Option<Vec<_>>>() {
            return Some(steps);
        }
    }
    one(text).map(|c| vec![c])
}

fn split_then(text: &str) -> Vec<&str> {
    let lower = text.to_ascii_lowercase();
    let (mut parts, mut start) = (vec![], 0);
    while let Some(i) = lower[start..].find(" then ") {
        let mut part = text[start..start + i].trim_end().trim_end_matches(',');
        if part.to_ascii_lowercase().ends_with(" and") {
            part = part[..part.len() - 4].trim_end_matches(',');
        }
        parts.push(part);
        start += i + 6;
    }
    parts.push(&text[start..]);
    parts
}

fn strip<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| text[prefix.len()..].trim_start())
}

fn polite(mut text: &str) -> &str {
    loop {
        let before = text;
        for p in ["hey serene,", "hey serene ", "serene,", "can you ", "could you ", "please "] {
            if let Some(rest) = strip(text, p) {
                text = rest;
            }
        }
        if before == text {
            return text;
        }
    }
}

fn one(text: &str) -> Option<Command> {
    // What follows “type” and “label” is kept exactly as written.
    for (word, make) in [("type ", Command::Type as fn(String) -> Command), ("label ", Command::Label)] {
        if text.get(..word.len()).is_some_and(|h| h.eq_ignore_ascii_case(word)) {
            let rest = &text[word.len()..];
            let fine = !rest.trim().is_empty() && !rest.chars().any(char::is_control);
            return fine.then(|| make(rest.to_string()));
        }
    }
    let text = text.trim_end_matches(['.', '!', '?']).trim();
    let text = text.strip_suffix(" please").unwrap_or(text);
    let lower = text.to_lowercase();
    if let Some(c) = fixed(&lower).or_else(|| scroll(&lower)) {
        return Some(c);
    }
    if let Some(rest) = lower.strip_prefix("press ") {
        let rest = rest.strip_prefix("the ").unwrap_or(rest);
        return chord(rest.strip_suffix(" key").unwrap_or(rest)).map(Command::Press);
    }
    if let Some(c) = inside(text).or_else(|| search(text)) {
        return Some(c);
    }
    for p in ["point to ", "point at ", "where is ", "where's ", "where’s "] {
        if let Some(n) = strip(text, p).and_then(control_name) {
            return Some(Command::Point(n));
        }
    }
    for p in ["click on ", "click "] {
        if let Some(n) = strip(text, p).and_then(control_name) {
            return Some(Command::ClickNamed(n));
        }
    }
    for p in ["open up ", "open ", "launch ", "start "] {
        if let Some(mut n) = strip(text, p) {
            for q in ["my ", "the "] {
                n = strip(n, q).unwrap_or(n);
            }
            for s in [" app", " folder"] {
                if n.to_ascii_lowercase().ends_with(s) {
                    n = &n[..n.len() - s.len()];
                }
            }
            // No app is called “notepad and write a poem”.
            let joined = [" and ", " then ", " search "].iter().any(|j| n.to_ascii_lowercase().contains(j));
            return name(n).filter(|n| !joined && !crate::plain::points_at_something(n)).map(Command::Open);
        }
    }
    None
}

fn name(n: &str) -> Option<String> {
    let n = n.trim().trim_matches(['"', '“', '”']).trim();
    (!n.is_empty() && n.chars().count() <= 80 && !n.chars().any(char::is_control)).then(|| n.to_string())
}

/// “the Save button” → “Save”
fn control_name(n: &str) -> Option<String> {
    let mut n = n.trim();
    n = strip(n, "the ").unwrap_or(n);
    for s in [" button", " link", " tab", " box", " field", " menu"] {
        if n.to_ascii_lowercase().ends_with(s) {
            n = &n[..n.len() - s.len()];
            break;
        }
    }
    name(n)
}

fn scroll(lower: &str) -> Option<Command> {
    let rest = lower.strip_prefix("scroll ")?;
    let (sign, rest) = match (rest.strip_prefix("down"), rest.strip_prefix("up")) {
        (Some(r), _) => (1, r),
        (_, Some(r)) => (-1, r),
        _ => return None,
    };
    let amount = match rest.trim() {
        "" => 600,
        "a bit" | "a little" => 240,
        "a lot" => 1800,
        n => n.parse::<i32>().ok().filter(|n| (1..=3000).contains(n))?,
    };
    Some(Command::Scroll(sign * amount))
}

fn fixed(lower: &str) -> Option<Command> {
    use Key::*;
    let k = |chord, doing, done| Some(Command::Keys { chord, doing, done });
    if let Some(n) = lower.strip_prefix("switch to tab ").or(lower.strip_prefix("tab ")) {
        let c = n.chars().next().filter(|c| n.len() == 1 && ('1'..='8').contains(c))?;
        return k(Chord::ctrl(Char(c)), "Switching tab", "Switched tab");
    }
    match lower {
        "click" => Some(Command::ClickHere(ClickKind::Single)),
        "double click" => Some(Command::ClickHere(ClickKind::Double)),
        "right click" => Some(Command::ClickHere(ClickKind::Right)),
        "scroll to the top" | "scroll to top" => k(Chord::ctrl(Home), "Going to the top", "Went to the top"),
        "scroll to the bottom" | "scroll to bottom" => k(Chord::ctrl(End), "Going to the bottom", "Went to the bottom"),
        "page up" => k(Chord::new(PageUp), "Going up a page", "Went up a page"),
        "page down" => k(Chord::new(PageDown), "Going down a page", "Went down a page"),
        "new tab" | "open a new tab" | "open new tab" => k(Chord::ctrl(Char('t')), "Opening a tab", "Opened a tab"),
        "close tab" | "close the tab" => k(Chord::ctrl(Char('w')), "Closing the tab", "Closed the tab"),
        "reopen closed tab" => k(Chord::ctrl(Char('t')).shift(), "Reopening the tab", "Reopened the tab"),
        "next tab" | "go to the next tab" => k(Chord::ctrl(Tab), "Switching tab", "Switched tab"),
        "previous tab" => k(Chord::ctrl(Tab).shift(), "Switching tab", "Switched tab"),
        "last tab" => k(Chord::ctrl(Char('9')), "Switching tab", "Switched tab"),
        "switch apps" | "switch app" | "switch windows" => k(Chord::alt(Tab), "Switching apps", "Switched apps"),
        "go back" => k(Chord::alt(Left), "Going back", "Went back"),
        "go forward" => k(Chord::alt(Right), "Going forward", "Went forward"),
        "address bar" => k(Chord::ctrl(Char('l')), "Going to the address bar", "The address bar is ready"),
        "find on page" => k(Chord::ctrl(Char('f')), "Opening find", "Find is open"),
        "zoom in" => k(Chord::ctrl(Char('=')), "Zooming in", "Zoomed in"),
        "zoom out" => k(Chord::ctrl(Char('-')), "Zooming out", "Zoomed out"),
        "reset zoom" => k(Chord::ctrl(Char('0')), "Resetting zoom", "Zoom is back to normal"),
        "start of line" => k(Chord::new(Home), "Moving", "At the start of the line"),
        "end of line" => k(Chord::new(End), "Moving", "At the end of the line"),
        "select previous word" => k(Chord::ctrl(Left).shift(), "Selecting", "Selected a word"),
        "select next word" => k(Chord::ctrl(Right).shift(), "Selecting", "Selected a word"),
        "select to the start of the line" => k(Chord::new(Home).shift(), "Selecting", "Selected"),
        "select to the end of the line" => k(Chord::new(End).shift(), "Selecting", "Selected"),
        "select all" => k(Chord::ctrl(Char('a')), "Selecting everything", "Selected everything"),
        "copy" | "copy selection" | "copy the selection" => k(Chord::ctrl(Char('c')), "Copying", "Copied"),
        "paste" => k(Chord::ctrl(Char('v')), "Pasting", "Pasted"),
        "cut" => k(Chord::ctrl(Char('x')), "Cutting", "Cut"),
        "save" => k(Chord::ctrl(Char('s')), "Saving", "Pressed Ctrl + S to save"),
        "print" => k(Chord::ctrl(Char('p')), "Opening print", "Print is open"),
        "refresh" => k(Chord::new(F(5)), "Refreshing", "Refreshed"),
        "full screen" => k(Chord::new(F(11)), "Switching full screen", "Switched full screen"),
        "show the desktop" => k(Chord { win: true, ..Chord::new(Char('d')) }, "Showing the desktop", "Here’s your desktop"),
        "take a screenshot" => k(Chord { win: true, ..Chord::new(Char('s')).shift() }, "Opening the screenshot tool", "Drag over what you want to capture"),
        "volume up" => k(Chord::new(VolumeUp), "Turning it up", "Turned it up"),
        "volume down" => k(Chord::new(VolumeDown), "Turning it down", "Turned it down"),
        "mute" => k(Chord::new(Mute), "Switching the sound", "Switched the sound on or off"),
        "play or pause" => k(Chord::new(PlayPause), "Pressing play or pause", "Pressed play or pause"),
        "next song" => k(Chord::new(NextTrack), "Skipping", "Skipped to the next one"),
        "previous song" => k(Chord::new(PreviousTrack), "Going back", "Went to the one before"),
        "minimize window" => Some(Command::Frame(Frame::Minimize)),
        "maximize window" => Some(Command::Frame(Frame::Maximize)),
        "close window" => Some(Command::Frame(Frame::Close)),
        "undo" => k(Chord::ctrl(Char('z')), "Undoing", "Undone"),
        "redo" => k(Chord::ctrl(Char('y')), "Redoing", "Redone"),
        "bold the selection" => k(Chord::ctrl(Char('b')), "Making it bold", "Made it bold"),
        "italicize the selection" => k(Chord::ctrl(Char('i')), "Making it italic", "Made it italic"),
        "underline the selection" => k(Chord::ctrl(Char('u')), "Underlining", "Underlined"),
        _ => None,
    }
}

/// “ctrl+shift+s”, in lower case.
pub fn chord(text: &str) -> Option<Chord> {
    let mut c = Chord::new(Key::Space);
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let (last, mods) = parts.split_last()?;
    for m in mods {
        match *m {
            "ctrl" | "control" | "primary" => c.ctrl = true,
            "alt" => c.alt = true,
            "shift" => c.shift = true,
            "win" | "windows" | "meta" => c.win = true,
            _ => return None,
        }
    }
    c.key = match *last {
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "escape" | "esc" => Key::Escape,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "page up" => Key::PageUp,
        "page down" => Key::PageDown,
        "left" | "left arrow" => Key::Left,
        "right" | "right arrow" => Key::Right,
        "up" | "up arrow" => Key::Up,
        "down" | "down arrow" => Key::Down,
        "playpause" => Key::PlayPause,
        "nexttrack" => Key::NextTrack,
        "previoustrack" => Key::PreviousTrack,
        "mute" => Key::Mute,
        "volumeup" => Key::VolumeUp,
        "volumedown" => Key::VolumeDown,
        s if s.len() == 1 && (s.as_bytes()[0].is_ascii_alphanumeric() || "=-[];',./\\`".contains(s)) => Key::Char(s.chars().next()?),
        s => Key::F(s.strip_prefix('f')?.parse().ok().filter(|n| (1..=12).contains(n))?),
    };
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_by_name() {
        for t in ["open downloads", "Open my Downloads folder.", "hey Serene, can you open downloads please"] {
            let v = parse(t).unwrap();
            assert!(matches!(&v[..], [Command::Open(n)] if n.eq_ignore_ascii_case("downloads")), "{t}: {v:?}");
        }
    }

    #[test]
    fn knows_a_whole_command() {
        for t in ["Scroll down", "open Chrome.", "new tab", "Open YouTube in a new tab", "go back", "open downloads then scroll down"] {
            assert!(whole_command(t), "{t}");
        }
        for t in ["open the", "open a new", "open chrome and", "click", "click Save", "search for cheap", "type hello", "press enter", "close tab", "paste", "what is this", "open youtube in a"] {
            assert!(!whole_command(t), "{t}");
        }
        assert!(no_names("scroll down") && !no_names("open crew"));
        assert!(names_an_app("Opened Chrome") && !names_an_app("search for open shops"));
    }

    #[test]
    fn repeats_only_what_is_safe() {
        let (down, close) = (parse("scroll down").unwrap(), parse("close tab").unwrap());
        assert_eq!(repeat("Again.", &down), Some(down.clone()));
        assert_eq!(repeat("a little more", &parse("scroll up").unwrap()), Some(vec![Command::Scroll(-240)]));
        assert_eq!((repeat("again", &close), repeat("again", &[]), repeat("more tea", &down)), (None, None, None));
    }

    #[test]
    fn switches_apps() {
        assert!(matches!(parse("switch apps").as_deref(), Some([Command::Keys { chord, .. }]) if chord.label() == "Alt + Tab"));
    }

    #[test]
    fn keeps_typed_text_exactly() {
        for (t, want) in [
            ("type  Hello, World! ", " Hello, World!"),
            ("type now and then", "now and then"),
            ("type then we left", "then we left"),
            ("type héllo 你好", "héllo 你好"),
        ] {
            assert_eq!(parse(t), Some(vec![Command::Type(want.into())]));
        }
    }

    #[test]
    fn joins_steps_only_when_all_are_known() {
        assert_eq!(parse("open notepad, and then type hi then press enter").unwrap().len(), 3);
        assert_eq!(parse("open notepad then do my taxes"), None);
        assert_eq!(parse("scroll down then dance"), None);
    }

    #[test]
    fn does_several_things_in_one_breath() {
        let draft = Command::Visit { name: "a draft to sam@example.com".into(), address: "https://mail.google.com/mail/?view=cm&fs=1&to=sam%40example%2Ecom".into(), browser: None };
        for t in [
            "open browser open my gmail send an email to sam@example.com",
            "open browser, open my gmail, send an email to sam@example.com",
            "Open the browser and open my Gmail and send an email to sam@example.com.",
            "open my browser then go to gmail then write an email to sam at example dot com",
            "send an email to sam@example.com",
            "open gmail and send an email to sam@example.com",
        ] {
            assert_eq!(parse(t), Some(vec![draft.clone()]), "{t}");
            assert!(!whole_command(t), "what it says may follow: {t}");
        }
        let site = |n: &str, b: Option<&str>| visit(n, b.map(Into::into)).unwrap();
        assert_eq!(parse("open chrome open youtube open gmail"), Some(vec![site("youtube", Some("chrome")), site("gmail", Some("chrome"))]));
        assert_eq!(parse("open browser open youtube"), Some(vec![site("youtube", None)]));
        assert_eq!(parse("open calculator open notepad"), Some(vec![Command::Open("calculator".into()), Command::Open("notepad".into())]));
        assert_eq!(parse("open chrome and spotify"), Some(vec![Command::Open("chrome".into()), Command::Open("spotify".into())]));
        assert_eq!(parse("open notepad, type hello, then press enter").map(|s| s[0].clone()), Some(Command::Open("notepad".into())));
        // Anything it can't do completely is for the AI, as a whole.
        for t in [
            "open browser then open gmail then send an email to sam@example.com saying hello",
            "search for flights to Delhi and open the first result",
            "open browser search for cats and open the second one",
            "open whatsapp and message Karla hello",
            "open gmail open the latest email and reply thanks",
            "open spotify play some music",
            "open word search jazz and save it",
            "scroll down and click the first link",
        ] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn searches_the_web() {
        let s = |q: &str, b: Option<&str>| Some(vec![Command::Search { query: q.into(), browser: b.map(Into::into) }]);
        for t in ["oepn chrome search jane smith", "open chrome and search for jane smith", "open Chrome then search jane smith", "search jane smith in chrome", "serach jane smith on chrome"] {
            assert_eq!(parse(t), s("jane smith", Some("chrome")), "{t}");
        }
        assert_eq!(parse("google Best Pizza in Rome?"), s("Best Pizza in Rome", None));
        assert_eq!(parse("open my browser and search cats and dogs"), s("cats and dogs", None));
        assert_eq!(parse("open spotify and search jazz"), None, "that's not a web search");
    }

    #[test]
    fn searches_inside_a_site() {
        let go = |t: &str| match &parse(t).unwrap_or_default()[..] {
            [Command::Inside { site, query, browser }] => (site.name, query.clone(), browser.clone()),
            other => panic!("{t}: {other:?}"),
        };
        let better = "how to become a better human";
        for t in [
            "Charge HPT in my browser and search for how to become a better human",
            "open chat gpt and search how to become a better human",
            "Open ChatGPT in my browser, and search for how to become a better human.",
            "open chatgpt in a new tab and then ask it how to become a better human",
            "open my browser and go to chatgpt and search how to become a better human",
            "open a new tab and go to chatgpt and ask how to become a better human",
            "ask chatgpt how to become a better human",
            "search for how to become a better human on chatgpt",
            "search chatgpt for how to become a better human",
            "can you open ChatGPT then search for how to become a better human please",
        ] {
            assert_eq!(go(t), ("ChatGPT", better.into(), None), "{t}");
        }
        assert_eq!(go("open chatgpt in chrome and search cats"), ("ChatGPT", "cats".into(), Some("chrome".into())));
        assert_eq!(go("open chrome and open chatgpt and search cats"), ("ChatGPT", "cats".into(), Some("chrome".into())));
        assert_eq!(go("open youtube and search cats and dogs"), ("YouTube", "cats and dogs".into(), None));
        assert_eq!(go("Search YouTube for guitar lessons"), ("YouTube", "guitar lessons".into(), None));
        assert_eq!(go("search cheap running shoes on Amazon"), ("Amazon", "cheap running shoes".into(), None));
        assert_eq!(go("ask chatgpt to write a poem"), ("ChatGPT", "write a poem".into(), None));
        for t in ["open chatgpt", "open chatgpt and search this", "open chatgpt and", "search for chatgpt alternatives", "search cats in chrome", "type ask chatgpt why", "open youtube and click search", "what is chatgpt", "find my keys", "search amazon rainforest"] {
            assert!(!parse(t).unwrap_or_default().iter().any(|c| matches!(c, Command::Inside { .. })), "{t}");
        }
        // Don't cut somebody off before the question.
        assert!(!whole_command("open chatgpt") && !whole_command("open chatgpt and search for how") && whole_command("open youtube"));
        assert!(!names_an_app("open chatgpt and search for cats") && names_an_app("open spotify and play jazz"));
    }

    #[test]
    fn opens_tabs_and_sites_without_the_ai() {
        let new = parse("new tab").unwrap();
        for t in ["open a new tab", "open new tab", "open another tab", "opne a new tab", "open one more tab", "create a new tab", "open tab please"] {
            assert_eq!(parse(t).as_ref(), Some(&new), "{t}");
        }
        assert_eq!(parse("open 3 new tabs").unwrap().len(), 3);
        let go = |t: &str| -> Vec<(String, Option<String>)> {
            parse(t).unwrap_or_default().into_iter().map(|c| if let Command::Visit { address, browser, .. } = c { (address, browser) } else { panic!("{t}: {c:?}") }).collect()
        };
        let yt = || "https://www.youtube.com".to_string();
        for t in ["open youtube in a new tab", "go to youtube", "Open YouTube in new tab", "visit youtube"] {
            assert_eq!(go(t), [(yt(), None)], "{t}");
        }
        for t in ["open youtube in chrome", "open youtube in a new tab in chrome", "open youtube in chrome in a new tab"] {
            assert_eq!(go(t), [(yt(), Some("chrome".into()))], "{t}");
        }
        assert_eq!(go("open gmail and youtube in new tabs"), [("https://mail.google.com".into(), None), (yt(), None)]);
        assert_eq!(go("open example.com"), [("https://example.com".into(), None)]);
        assert_eq!(go("open a new tab in chrome"), [("https://www.google.com".into(), Some("chrome".into()))]);
        assert_eq!(go("open a tab with youtube"), [(yt(), None)]);
        assert_eq!(go("open a new tab and go to youtube"), [(yt(), None)]);
        let find = |q: &str| Some(vec![Command::Search { query: q.into(), browser: None }]);
        assert_eq!(parse("open tab for flight tickets"), find("flight tickets"));
        assert_eq!(parse("open a new tab and search cute cats"), find("cute cats"));
        assert_eq!(parse("open a new tab and type hello"), Some(vec![new[0].clone(), Command::Type("hello".into())]));
        assert_eq!(parse("open youtube"), Some(vec![Command::Open("youtube".into())]));
        for t in ["open notes.txt", "open setup.exe", "go to a.com/x?y=secret", "open the gmail tab"] {
            assert!(!parse(t).unwrap_or_default().iter().any(|c| matches!(c, Command::Visit { .. })), "{t}");
        }
    }

    #[test]
    fn forgives_small_typing_slips_only() {
        assert_eq!(parse("opne notepad"), parse("open notepad"));
        assert_eq!(parse("scrol down"), parse("scroll down"));
        assert_eq!(parse("open notepad and type salt and pepper").unwrap()[1], Command::Type("salt and pepper".into()));
        for t in ["clock Save", "opera tickets", "stop Save", "pen notepad"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn finds_control_names() {
        assert_eq!(parse("point to the Save button"), Some(vec![Command::Point("Save".into())]));
        assert_eq!(parse("click on Search"), Some(vec![Command::ClickNamed("Search".into())]));
        assert_eq!(parse("click"), Some(vec![Command::ClickHere(ClickKind::Single)]));
    }

    #[test]
    fn scroll_has_limits() {
        assert_eq!(parse("scroll up 400"), Some(vec![Command::Scroll(-400)]));
        for t in ["scroll down 9999", "scroll down 0", "scroll sideways", "scroll down -5"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn reads_shortcuts() {
        let Command::Press(c) = parse("press ctrl+shift+t").unwrap()[0].clone() else { panic!() };
        assert_eq!(c.label(), "Ctrl + Shift + T");
        for t in ["press f13", "press ctrl+", "press banana", "press é"] {
            assert_eq!(parse(t), None, "{t}");
        }
        assert!(matches!(parse("press the left arrow key").unwrap()[0], Command::Press(Chord { key: Key::Left, .. })));
    }

    #[test]
    fn every_example_works_and_odd_text_never_panics() {
        for e in EXAMPLES {
            assert!(parse(e).is_some(), "{e}");
        }
        for t in ["", " ", "é", "then", " then ", "open", "click ", "typé x", "открой", "click é", "open my", "İ then İ", "click the İ button"] {
            let _ = parse(t);
        }
        assert_eq!(parse("what's the weather"), None);
    }
}
