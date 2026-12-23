//! What Serene does through Windows itself instead of clicking, and what it was asked to
//! remember: facts and reminders. Those are in one file of plain text on this PC.
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    To(u8),
    By(i8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pc {
    Volume(Level),
    Brightness(Level),
    Lock,
    /// Battery, memory, disk and processor.
    Status,
    /// For this place.
    Weather(String),
    Remind { when: String, every: Every, text: String },
    /// The reminders that are still to come.
    Reminders,
    Unremind(String),
    Remember(String),
    Forget(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Every {
    #[default]
    Once,
    Day,
    Week,
}

impl Level {
    /// “40”, “+10” or “-10”
    pub fn read(t: &str) -> Option<Self> {
        let t = t.trim().trim_end_matches('%').trim();
        let n: i32 = t.trim_start_matches('+').parse().ok()?;
        match t.starts_with(['+', '-']) {
            true if (1..=100).contains(&n.abs()) => Some(Level::By(n as i8)),
            false if (0..=100).contains(&n) => Some(Level::To(n as u8)),
            _ => None,
        }
    }

    pub fn write(self) -> String {
        match self {
            Level::To(n) => n.to_string(),
            Level::By(n) => format!("{n:+}"),
        }
    }

    pub fn from(self, now: u8) -> u8 {
        match self {
            Level::To(n) => n.min(100),
            Level::By(n) => (now as i32 + n as i32).clamp(0, 100) as u8,
        }
    }
}

impl Pc {
    /// It gives the AI something to read, so the request isn't over with it.
    pub fn tells(&self) -> bool {
        matches!(self, Pc::Status | Pc::Weather(_) | Pc::Reminders)
    }

    /// For the memory of what worked. Only what does the same every time.
    pub(crate) fn write(&self) -> Option<String> {
        Some(match self {
            Pc::Volume(l) => format!("volume {}", l.write()),
            Pc::Brightness(l) => format!("brightness {}", l.write()),
            Pc::Lock => "lock".into(),
            _ => return None,
        })
    }

    pub(crate) fn read(t: &str) -> Option<Self> {
        match t.split_once(' ') {
            None => (t == "lock").then_some(Pc::Lock),
            Some(("volume", l)) => Level::read(l).map(Pc::Volume),
            Some(("brightness", l)) => Level::read(l).map(Pc::Brightness),
            _ => None,
        }
    }
}

/// Days since 1970 and back again, after Howard Hinnant's well-known way.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn date(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// Seconds since 1970 of “2026-12-24 07:00” or “2026-12-24 07:00:30”, on the clock of this PC.
fn seconds(t: &str) -> Option<i64> {
    let n: Vec<i64> = t.trim().split(['-', ' ', ':', 'T']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let (&[y, m, d, h, min], s) = (n.get(..5)?.try_into().ok().as_ref()?, n.get(5).copied().unwrap_or(0));
    let there = days(y, m, d);
    let real = n.len() <= 6 && (2000..3000).contains(&y) && date(there) == (y, m, d) && (0..24).contains(&h) && (0..60).contains(&min) && (0..60).contains(&s);
    real.then(|| there * 86400 + h * 3600 + min * 60 + s)
}

fn written(t: i64) -> String {
    let (y, m, d) = date(t.div_euclid(86400));
    let s = t.rem_euclid(86400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// “Wednesday, 2026-12-23 18:05”
pub fn said(now: &str) -> String {
    const NAMES: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    let day = seconds(now).map(|s| NAMES[s.div_euclid(86400).rem_euclid(7) as usize]).unwrap_or("Today");
    format!("{day}, {}", now.get(..16).unwrap_or(now))
}

#[derive(Clone, Debug, PartialEq)]
struct Reminder {
    at: String,
    every: Every,
    text: String,
}

#[derive(Default)]
pub struct Notes {
    file: Option<PathBuf>,
    facts: Vec<String>,
    reminders: Vec<Reminder>,
}

fn clean(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

/// Passwords, codes and card numbers are never kept.
fn secret(t: &str) -> bool {
    let low = t.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
    t.chars().filter(|c| c.is_numeric()).count() >= 12 || ["password", "passcode", "passwort", "pin", "otp", "cvv", "cvc", "പാസ്‌വേഡ്", "पासवर्ड"].iter().any(|s| words.contains(s) || (!s.is_ascii() && low.contains(s)))
}

impl Notes {
    pub fn open(file: PathBuf) -> Self {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let mut n = Notes { file: Some(file), ..Default::default() };
        for l in text.lines() {
            match l.splitn(4, '\t').collect::<Vec<_>>()[..] {
                ["fact", t] => n.facts.push(t.into()),
                ["remind", at, every, t] if seconds(at).is_some() => {
                    let every = match every { "day" => Every::Day, "week" => Every::Week, _ => Every::Once };
                    n.reminders.push(Reminder { at: at.into(), every, text: t.into() })
                }
                _ => {}
            }
        }
        n
    }

    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        let mut t = String::from("What you asked Serene to remember. Only on this PC.\n");
        for f in &self.facts {
            t += &format!("fact\t{f}\n");
        }
        for r in &self.reminders {
            t += &format!("remind\t{}\t{}\t{}\n", r.at, match r.every { Every::Once => "once", Every::Day => "day", Every::Week => "week" }, r.text);
        }
        let new = file.with_extension("new");
        let _ = file.parent().map(std::fs::create_dir_all);
        std::fs::write(&new, t).and_then(|_| std::fs::rename(new, file)).map_err(|_| "it couldn’t be saved on this PC".into())
    }

    /// For the AI, with every request.
    pub fn told(&self, now: &str) -> String {
        let mut t = format!("(It is {}.", said(now));
        if !self.facts.is_empty() {
            t += &format!(" They asked you to remember: {}.", self.facts.iter().map(|f| format!("“{f}”")).collect::<Vec<_>>().join(", "));
        }
        t + ")"
    }

    pub fn remember(&mut self, fact: &str) -> Result<String, String> {
        let f = clean(fact);
        if f.is_empty() {
            return Err("there is nothing to remember".into());
        }
        if secret(&f) {
            return Err("Serene never keeps passwords, codes or card numbers. Tell the person".into());
        }
        self.facts.retain(|o| *o != f);
        self.facts.push(f);
        if self.facts.len() > 40 {
            self.facts.remove(0);
        }
        self.save()?;
        Ok("It’s remembered.".into())
    }

    pub fn forget(&mut self, what: &str) -> Result<String, String> {
        let w = clean(what).to_lowercase();
        let before = self.facts.len();
        self.facts.retain(|f| w.is_empty() || !f.to_lowercase().contains(&w));
        if self.facts.len() == before {
            return Err("nothing remembered has these words in it. Use words from the list of what they asked to remember".into());
        }
        self.save()?;
        Ok("It’s forgotten.".into())
    }

    /// `when` is a time, or “+20” for in 20 minutes.
    pub fn remind(&mut self, when: &str, every: Every, text: &str, now: &str) -> Result<String, String> {
        let start = seconds(now).ok_or("the clock of this PC can’t be read")?;
        let at = match when.trim().strip_prefix('+') {
            Some(n) => n.trim().parse::<i64>().ok().filter(|n| (1..=527_040).contains(n)).map(|n| start + n * 60),
            None => seconds(when),
        };
        let at = at.ok_or("when has to be like 2026-12-24 07:00, or +20 for in 20 minutes")?;
        if at <= start {
            return Err(format!("that time is over already. It is {}", said(now)));
        }
        let text = clean(text);
        if text.is_empty() {
            return Err("text is missing: what to remind them of".into());
        }
        if self.reminders.len() >= 100 {
            return Err("there are 100 reminders already".into());
        }
        let r = Reminder { at: written(at), every, text };
        let told = format!("The reminder is set for {}.", said(&r.at));
        if !self.reminders.contains(&r) {
            self.reminders.push(r);
            self.reminders.sort_by(|a, b| a.at.cmp(&b.at));
        }
        self.save()?;
        Ok(told)
    }

    pub fn reminders(&self) -> String {
        if self.reminders.is_empty() {
            return "There are no reminders.".into();
        }
        let one = |r: &Reminder| format!("{}{}: “{}”", said(&r.at), match r.every { Every::Once => "", Every::Day => ", every day", Every::Week => ", every week" }, r.text);
        format!("The reminders: {}.", self.reminders.iter().map(one).collect::<Vec<_>>().join("; "))
    }

    pub fn unremind(&mut self, what: &str) -> Result<String, String> {
        let w = clean(what).to_lowercase();
        let hits = self.reminders.iter().filter(|r| !w.is_empty() && r.text.to_lowercase().contains(&w)).count();
        if hits != 1 {
            return Err(format!("{} reminders have these words in them. {}", if hits == 0 { "no".into() } else { hits.to_string() }, self.reminders()));
        }
        self.reminders.retain(|r| !r.text.to_lowercase().contains(&w));
        self.save()?;
        Ok("The reminder is gone.".into())
    }

    /// What has to be said now. One that was missed while the PC was off comes late, once.
    pub fn due(&mut self, now: &str) -> Vec<String> {
        let Some(t) = seconds(now) else { return vec![] };
        let (due, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.reminders).into_iter().partition(|r| seconds(&r.at).is_none_or(|at| at <= t));
        self.reminders = left;
        if due.is_empty() {
            return vec![];
        }
        let mut out = vec![];
        for r in due {
            let at = seconds(&r.at).unwrap_or(t);
            out.push(if t - at > 300 { format!("{} (that was for {})", r.text, said(&r.at)) } else { r.text.clone() });
            let step = match r.every { Every::Once => continue, Every::Day => 86400, Every::Week => 7 * 86400 };
            self.reminders.push(Reminder { at: written(at + ((t - at) / step + 1) * step), ..r });
        }
        self.reminders.sort_by(|a, b| a.at.cmp(&b.at));
        let _ = self.save();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-31 23:50:10";

    #[test]
    fn reminders_come_when_they_should() {
        let file = std::env::temp_dir().join(format!("serene-notes-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut n = Notes::open(file.clone());
        assert_eq!(n.remind("+20", Every::Once, "check the oven", NOW).unwrap(), "The reminder is set for Friday, 2027-01-01 00:10.");
        n.remind("2027-01-01 07:00", Every::Day, "take a walk", NOW).unwrap();
        for bad in ["2026-12-31 23:00", "2027-02-30 10:00", "soon", "+0", "2027-01-01 25:00", ""] {
            assert!(n.remind(bad, Every::Once, "x", NOW).is_err(), "{bad}");
        }
        assert!(n.due("2027-01-01 00:10:09").is_empty());
        // Also after a restart.
        let mut n = Notes::open(file.clone());
        assert_eq!(n.due("2027-01-01 00:10:10"), ["check the oven"]);
        assert!(n.due("2027-01-01 00:10:20").is_empty(), "only once");
        assert_eq!(n.due("2027-01-03 08:00:00"), ["take a walk (that was for Friday, 2027-01-01 07:00)"]);
        assert!(n.reminders().contains("Monday, 2027-01-04 07:00, every day: “take a walk”"), "{}", n.reminders());
        assert!(n.unremind("swim").is_err());
        n.unremind("Walk").unwrap();
        assert_eq!(n.reminders(), "There are no reminders.");
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn remembers_facts_but_never_secrets() {
        let mut n = Notes::default();
        n.remember("I park on level 3").unwrap();
        for s in ["my password is hunter2", "card 4111 1111 1111 1111", "the PIN is 1234", "എന്റെ പാസ്‌വേഡ് abc"] {
            assert!(n.remember(s).is_err(), "{s}");
        }
        n.remember("my pink shopping list is on the fridge").unwrap();
        assert!(n.told(NOW).starts_with("(It is Thursday, 2026-12-31 23:50. They asked you to remember: “I park on level 3”"), "{}", n.told(NOW));
        assert!(n.forget("bicycle").is_err());
        n.forget("level 3").unwrap();
        assert!(!n.told(NOW).contains("level"));
    }

    #[test]
    fn levels() {
        assert_eq!((Level::read("40%"), Level::read("+10"), Level::read("-15"), Level::read("140"), Level::read("loud")), (Some(Level::To(40)), Some(Level::By(10)), Some(Level::By(-15)), None, None));
        assert_eq!((Level::By(-15).from(10), Level::By(20).from(90)), (0, 100));
        for p in [Pc::Volume(Level::To(40)), Pc::Brightness(Level::By(-10)), Pc::Lock] {
            assert_eq!(Pc::read(&p.write().unwrap()), Some(p));
        }
    }
}
