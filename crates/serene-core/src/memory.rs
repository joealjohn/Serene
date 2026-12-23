//! What Serene learned about each app: the ways that worked, and what icons without a
//! name are. Only names of buttons and menus, and keys. Never anything that was typed.
//! It's one file of plain text on this PC, a line for each thing.
use crate::command::{chord, Chord, Key};
use crate::notes::Pc;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// The choice in the settings. Off also forgets everything.
pub static LEARN: AtomicBool = AtomicBool::new(true);

/// So many successes make a way sure enough to go without asking the AI.
const SURE: u32 = 2;
const MOST_WAYS: usize = 400;
const MOST_ICONS: usize = 600;

/// One step of a way. Found again by its name, wherever it is by then.
#[derive(Clone, Debug, PartialEq)]
pub enum Move {
    Click { role: i32, name: String },
    Icon(String),
    Press(Chord),
    Pc(Pc),
}

/// The app of ways that go anywhere, such as the volume.
const ANY: &str = "*";

#[derive(Clone, Debug, PartialEq)]
struct Way {
    app: String,
    ask: String,
    times: u32,
    moves: Vec<Move>,
}

#[derive(Default)]
pub struct Memory {
    file: Option<PathBuf>,
    ways: Vec<Way>,
    /// App, what the icon looks like, and its name.
    icons: Vec<(String, String, String)>,
    /// What it did without the AI since the AI last heard from it.
    alone: Vec<String>,
    last: Option<(String, String)>,
}

/// The same request, however it's written down.
pub fn plain(request: &str) -> String {
    let t: String = request.chars().map(|c| if c.is_alphanumeric() || !c.is_ascii() { c } else { ' ' }).collect();
    t.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn line(t: &str) -> String {
    t.replace(['\t', '\n', '\r', '\u{1f}'], " ")
}

fn keys(c: &Chord) -> Option<String> {
    let key = match c.key {
        Key::Char(k) => k.to_string(),
        Key::F(n) => format!("f{n}"),
        k => format!("{k:?}").to_lowercase().replace("page", "page "),
    };
    let t = [(c.ctrl, "ctrl+"), (c.alt, "alt+"), (c.shift, "shift+"), (c.win, "win+")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &key;
    // Only if it comes back the same.
    (chord(&t) == Some(*c)).then_some(t)
}

/// Keys that could write, send or remove something are never part of a way.
pub fn harmless(c: &Chord) -> bool {
    let plain = !c.ctrl && !c.alt && !c.win;
    let bad = match c.key {
        Key::Enter | Key::Space | Key::Delete | Key::Backspace => true,
        Key::Char(k) => plain || (c.ctrl && "vxdw".contains(k.to_ascii_lowercase())),
        Key::F(4) => c.alt || c.ctrl,
        _ => false,
    };
    !bad && keys(c).is_some()
}

/// Buttons, menus, tabs, options and checkboxes with a short name. Rows, links and longer
/// names can be somebody's mail, file or friend.
pub fn nameable(role: i32, name: &str) -> bool {
    let n = name.trim();
    [50000, 50002, 50003, 50011, 50013, 50019, 50031].contains(&role) && !n.is_empty() && n.chars().count() <= 32 && n.split_whitespace().count() <= 5 && !n.contains('@') && n.chars().filter(char::is_ascii_digit).count() <= 2
}

impl Move {
    fn write(&self) -> Option<String> {
        Some(match self {
            Move::Click { role, name } => format!("click {role} {}", line(name)),
            Move::Icon(key) => format!("icon {}", line(key)),
            Move::Press(c) => format!("press {}", keys(c)?),
            Move::Pc(p) => format!("pc {}", p.write()?),
        })
    }

    /// No window has to be looked at for this.
    pub fn anywhere(&self) -> bool {
        matches!(self, Move::Pc(_)) || matches!(self, Move::Press(c) if c.key.media())
    }

    fn read(t: &str) -> Option<Self> {
        let (what, rest) = t.split_once(' ')?;
        match what {
            "click" => rest.split_once(' ').and_then(|(r, n)| Some(Move::Click { role: r.parse().ok().filter(|r| nameable(*r, n))?, name: n.into() })),
            "icon" => Some(Move::Icon(rest.into())),
            "press" => chord(rest).filter(harmless).map(Move::Press),
            "pc" => Pc::read(rest).map(Move::Pc),
            _ => None,
        }
    }
}

impl Memory {
    pub fn open(file: PathBuf) -> Self {
        let mut m = Memory { file: Some(file), ..Default::default() };
        let text = m.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        for l in text.lines() {
            match l.split('\t').collect::<Vec<_>>()[..] {
                ["way", app, times, ask, moves] => {
                    let all: Option<Vec<Move>> = moves.split('\u{1f}').map(Move::read).collect();
                    if let (Ok(times), Some(moves)) = (times.parse(), all) {
                        m.ways.push(Way { app: app.into(), ask: ask.into(), times, moves });
                    }
                }
                ["icon", app, key, name] => m.icons.push((app.into(), key.into(), name.into())),
                _ => {}
            }
        }
        m
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let mut t = String::from("What Serene learned about your apps. You can delete this file at any time.\n");
        for w in &self.ways {
            if let Some(moves) = w.moves.iter().map(Move::write).collect::<Option<Vec<_>>>() {
                t += &format!("way\t{}\t{}\t{}\t{}\n", line(&w.app), w.times, line(&w.ask), moves.join("\u{1f}"));
            }
        }
        for (app, key, name) in &self.icons {
            t += &format!("icon\t{}\t{}\t{}\n", line(app), line(key), line(name));
        }
        let new = file.with_extension("new");
        let _ = file.parent().map(std::fs::create_dir_all);
        // Beside it first, so a crash can't leave half a file.
        if std::fs::write(&new, t).is_ok() {
            let _ = std::fs::rename(new, file);
        }
    }

    pub fn forget_all(&mut self) {
        if !self.ways.is_empty() || !self.icons.is_empty() {
            (self.ways, self.icons, self.alone, self.last) = Default::default();
            if let Some(f) = &self.file {
                let _ = std::fs::remove_file(f);
            }
        }
    }

    /// It worked this way. Another way than before starts from the beginning.
    pub fn worked(&mut self, app: &str, request: &str, moves: Vec<Move>) {
        let ask = plain(request);
        if ask.is_empty() || ask.chars().count() > 60 || moves.is_empty() || moves.len() > 6 {
            return;
        }
        let app = if moves.iter().all(Move::anywhere) { ANY } else { app };
        if app.is_empty() {
            return;
        }
        let old = self.ways.iter().position(|w| w.app == app && w.ask == ask).map(|i| self.ways.remove(i));
        let times = old.filter(|w| w.moves == moves).map_or(1, |w| w.times.saturating_add(1));
        self.last = Some((app.into(), ask.clone()));
        self.ways.push(Way { app: app.into(), ask, times, moves });
        if self.ways.len() > MOST_WAYS {
            self.ways.remove(0);
        }
        self.save();
    }

    /// The way for this, if it's sure enough to go without the AI.
    pub fn sure(&self, app: &str, request: &str) -> Option<Vec<Move>> {
        let ask = plain(request);
        self.ways.iter().find(|w| (w.app == app || w.app == ANY) && w.ask == ask && w.times >= SURE).map(|w| w.moves.clone())
    }

    pub fn did_alone(&mut self, app: &str, request: &str) {
        self.last = Some((app.into(), plain(request)));
        self.alone.push(request.chars().take(60).collect());
    }

    /// What the AI has to know about that, once.
    pub fn told(&mut self) -> Option<String> {
        let all = std::mem::take(&mut self.alone);
        (!all.is_empty()).then(|| format!("(Before this, Serene did these by itself, the way they worked earlier: “{}”.)", all.join("”, “")))
    }

    pub fn forget(&mut self, app: &str, request: &str) {
        let ask = plain(request);
        self.ways.retain(|w| (w.app != app && w.app != ANY) || w.ask != ask);
        self.save();
    }

    /// They said that the last one was wrong.
    pub fn was_wrong(&mut self) {
        if let Some((app, ask)) = self.last.take() {
            self.forget(&app, &ask);
        }
    }

    /// Up to three ways in this app that have to do with the request, for the AI.
    pub fn hints(&self, app: &str, request: &str) -> Option<String> {
        let words = |t: &str| plain(t).split(' ').filter(|w| w.chars().count() > 2 && !["the", "and", "this", "that", "please", "can", "you"].contains(w)).map(String::from).collect::<Vec<_>>();
        let mine = words(request);
        let mut all: Vec<(usize, &Way)> = self.ways.iter().filter(|w| w.app == app).map(|w| (words(&w.ask).iter().filter(|x| mine.contains(x)).count(), w)).filter(|w| w.0 > 0).collect();
        all.sort_by_key(|w| std::cmp::Reverse((w.0, w.1.times)));
        let one = |w: &Way| {
            let steps: Vec<String> = w.moves.iter().map(|m| match m {
                Move::Click { name, .. } => format!("click “{name}”"),
                Move::Icon(k) => format!("click the icon “{}”", self.icon(app, k).unwrap_or("?")),
                Move::Press(c) => format!("press {}", keys(c).unwrap_or_default()),
                Move::Pc(p) => p.write().unwrap_or_default(),
            }).collect();
            format!("for “{}”: {}", w.ask, steps.join(", then "))
        };
        (!all.is_empty()).then(|| format!("This worked in this app before, {}. Go the same way if it fits.", all.iter().take(3).map(|w| one(w.1)).collect::<Vec<_>>().join("; ")))
    }

    pub fn icon(&self, app: &str, key: &str) -> Option<&str> {
        self.icons.iter().find(|(a, k, _)| a == app && same_icon(k, key)).map(|i| &i.2[..])
    }

    /// The key it was first known by, and its name.
    pub fn known_icon(&self, app: &str, key: &str) -> Option<(String, String)> {
        self.icons.iter().find(|(a, k, _)| a == app && same_icon(k, key)).map(|i| (i.1.clone(), i.2.clone()))
    }

    pub fn name_icon(&mut self, app: &str, key: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || name == "?" || name.chars().count() > 40 {
            return;
        }
        // The ways know it by its first key, so that one stays.
        let key = self.known_icon(app, key).map_or(key.to_string(), |i| i.0);
        self.icons.retain(|(a, k, _)| a != app || !same_icon(k, &key));
        self.icons.push((app.into(), key, name.into()));
        if self.icons.len() > MOST_ICONS {
            self.icons.remove(0);
        }
        self.save();
    }
}

/// Icons known by their looks can differ in a few spots, such as when one is lit up.
fn same_icon(a: &str, b: &str) -> bool {
    let looks = |k: &str| k.strip_prefix("px:").and_then(|r| r.split_once(':')).and_then(|(size, h)| Some((size.to_string(), u64::from_str_radix(h, 16).ok()?)));
    a == b || matches!((looks(a), looks(b)), (Some((s, x)), Some((t, y))) if s == t && (x ^ y).count_ones() <= 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(name: &str) -> Move {
        Move::Click { role: 50000, name: name.into() }
    }

    #[test]
    fn two_successes_make_it_sure_and_it_stays_after_a_restart() {
        let file = std::env::temp_dir().join(format!("serene-memory-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut m = Memory::open(file.clone());
        let way = vec![click("File"), click("Export…"), Move::Press(chord("ctrl+shift+s").unwrap()), Move::Icon("px:24x24:00ff".into())];
        m.worked("winword", "Export this, as PDF!", way.clone());
        assert_eq!(m.sure("winword", "export this as pdf"), None, "once can be chance");
        assert!(m.hints("winword", "export the pdf again").unwrap().contains("click “File”, then click “Export…”"));
        assert!(m.hints("excel", "export the pdf again").is_none() && m.hints("winword", "make it bold").is_none());
        m.worked("winword", "export this as pdf", way.clone());
        m.name_icon("winword", "px:24x24:00ff", "Share");
        let mut m = Memory::open(file.clone());
        assert_eq!(m.sure("winword", "Export this as PDF"), Some(way));
        assert_eq!((m.icon("winword", "px:24x24:00fe"), m.icon("winword", "px:24x24:ff00"), m.icon("excel", "px:24x24:00ff")), (Some("Share"), None, None));
        // Another way means that it isn't always the same thing.
        m.worked("winword", "export this as pdf", vec![click("Save")]);
        assert_eq!(m.sure("winword", "export this as pdf"), None);
        m.was_wrong();
        assert!(m.hints("winword", "export pdf").is_none());
        m.name_icon("a", "id:x", "y");
        m.forget_all();
        assert!(!file.exists());
    }

    #[test]
    fn only_harmless_things_can_be_part_of_a_way() {
        for (k, ok) in [("ctrl+p", true), ("f5", true), ("alt+left", true), ("playpause", true), ("enter", false), ("a", false), ("delete", false), ("ctrl+v", false), ("ctrl+enter", false), ("alt+f4", false), ("ctrl+w", false)] {
            assert_eq!(harmless(&chord(k).unwrap()), ok, "{k}");
        }
        for (role, name, ok) in [(50000, "Export", true), (50011, "Save as PDF", true), (50007, "Holiday.docx", false), (50005, "A mail from Sam", false), (50000, "Reply to sam@example.com", false), (50000, "Call 0123 456 789", false), (50000, "Are you coming to the party on Friday", false)] {
            assert_eq!(nameable(role, name), ok, "{name}");
        }
        // A file that somebody changed can't smuggle one in.
        assert!(Move::read("press enter").is_none() && Move::read("click 50007 Holiday.docx").is_none() && Move::read("open calc").is_none());
    }
}
