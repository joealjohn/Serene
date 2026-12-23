//! Decides when Serene has to ask first.
use crate::command::{Command, Key};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AskMode {
    /// Only before what could delete, pay, run or agree to something. What somebody told
    /// it to send is sent. Closing doesn't ask:
    /// tabs come back with Ctrl+Shift+T, and apps ask about unsaved work themselves.
    #[default]
    WhenItMatters,
    /// Before every click and keystroke.
    Always,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub detail: String,
    pub yes: String,
    pub no: String,
    /// Paying and deleting. Shown in red, and never accepted by voice.
    pub danger: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Risk {
    None,
    Agree,
    Pay,
    Delete,
    Unknown,
}

const PAY: &[&str] = &["pay", "buy", "purchase", "order", "donate", "transfer", "upgrade", "bid"];
const DELETE: &[&str] = &[
    "delete", "remove", "erase", "discard", "uninstall", "empty", "clear", "format", "reset", "trash", "overwrite", "replace", "don", "wipe",
];
/// Sending isn't here: whoever says “send it” has decided that already.
const AGREE: &[&str] = &["confirm", "accept", "agree", "allow", "ok", "yes", "install", "run"];

fn risk_of(name: &str) -> Risk {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    // “Proceed to buy” only shows the next page. The step that orders comes later.
    let next = lower.starts_with("proceed to") && !["pay", "place", "order"].iter().any(|w| words.contains(w));
    if has(PAY) && !next {
        Risk::Pay
    } else if has(DELETE) {
        Risk::Delete
    } else if has(AGREE) {
        Risk::Agree
    } else if words.is_empty() || lower.chars().any(|c| c.is_alphabetic() && !c.is_ascii()) {
        // Serene can't read it well enough to know, so it asks.
        Risk::Unknown
    } else {
        Risk::None
    }
}

/// The name has letters Serene has no words for. An AI can read it.
pub fn unreadable(name: &str) -> bool {
    !name.trim().is_empty() && risk_of(name) == Risk::Unknown
}

fn ask(title: String, detail: &str, yes: &str, no: &str, danger: bool) -> Option<Question> {
    Some(Question { title, detail: detail.into(), yes: yes.into(), no: no.into(), danger })
}

/// Does this close a tab, a window or an app?
pub fn closes(step: &Command) -> bool {
    match step {
        Command::Frame(f) => *f == crate::command::Frame::Close,
        Command::Press(c) | Command::Keys { chord: c, .. } => (c.ctrl && matches!(c.key, Key::Char('w' | 'q') | Key::F(4))) || (c.alt && c.key == Key::F(4)),
        _ => false,
    }
}

/// `control` is the name of the button about to be clicked, when there is one.
pub fn review(step: &Command, control: Option<&str>, mode: AskMode) -> Option<Question> {
    let always = mode == AskMode::Always;
    match step {
        Command::ClickNamed(_) | Command::ClickHere(_) | Command::ClickItem(_) => {
            let name = control.unwrap_or("").trim();
            let title = if name.is_empty() { "Click here?".into() } else { format!("Click “{name}”?") };
            match risk_of(name) {
                Risk::Pay => ask(title, "This could cost you money.", "Click it", "Don’t click", true),
                Risk::Delete => ask(title, "This could delete or lose something.", "Click it", "Don’t click", true),
                Risk::Agree => ask(title, "This could agree to something or run it.", "Allow", "Don’t click", false),
                Risk::Unknown => ask(title, "Serene can’t tell what this does.", "Allow", "Don’t click", false),
                Risk::None if always => ask(title, "", "Allow", "Don’t click", false),
                Risk::None => None,
            }
        }
        Command::Frame(_) if always => ask(format!("{}?", step.doing()), "", "Allow", "Don’t do it", false),
        Command::Press(c) => {
            let title = format!("Press {}?", c.label());
            match c.key {
                Key::Delete => ask(title, "This could delete something.", "Press it", "Don’t press", true),
                Key::Char('r' | 'x' | 'l') if c.win => ask(title, "This opens a Windows menu or locks your PC.", "Allow", "Don’t press", false),
                _ if always => ask(title, "", "Allow", "Don’t press", false),
                _ => None,
            }
        }
        Command::Type(t) if t.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) => {
            ask("Type several lines?".into(), "Each new line presses Enter, which could send something.", "Allow", "Don’t type", false)
        }
        Command::Type(t) if always => ask("Type this?".into(), &format!("“{t}”"), "Allow", "Don’t type", false),
        Command::Keys { chord, .. } if always => ask(format!("Press {}?", chord.label()), "", "Allow", "Don’t press", false),
        _ => None,
    }
}

/// What somebody said to an open question. “Allow” counts only as the whole
/// sentence, and never for paying or deleting. Saying no is easier on purpose.
pub fn spoken_answer(said: &str, q: &Question) -> Option<bool> {
    let bare = |t: &str| {
        let t: String = t.to_lowercase().chars().filter(|c| !matches!(c, '\'' | '’')).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let said = bare(said);
    if said == bare(&q.no) || ["no", "cancel", "stop", "dont", "no thanks", "dont do it", "नहीं", "मत करो", "रहने दो", "रुको", "कैंसल", "വേണ്ട", "അരുത്", "നോ", "ക്യാൻസൽ", "സ്റ്റോപ്പ്", "നിർത്ത്"].iter().any(|n| said == bare(n)) {
        return Some(false);
    }
    let send = q.yes == "Send" && ["send it", "yes send it", "സെൻഡ്", "സെൻഡ് ചെയ്യ്", "സെൻഡ് ചെയ്യൂ", "അയക്ക്", "അയയ്ക്ക്", "അയച്ചോ", "അയച്ചോളൂ"].iter().any(|y| said == bare(y));
    (!q.danger && (send || said == bare(&q.yes) || ["allow", "अलाउ", "कर दो", "ठीक है", "അലോ", "അലൗ", "സമ്മതം", "ചെയ്തോ", "ചെയ്തോളൂ"].iter().any(|y| said == bare(y)))).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn q(text: &str, control: &str, mode: AskMode) -> Option<Question> {
        review(&parse(text).unwrap()[0], Some(control), mode)
    }

    #[test]
    fn hears_yes_only_as_a_whole_answer() {
        let send = q("click x", "Install", AskMode::WhenItMatters).unwrap();
        for (said, want) in [("Allow.", Some(true)), ("allow the music", None), ("No!", Some(false)), ("Don’t click", Some(false)), ("yes", None), ("", None), ("സമ്മതം.", Some(true)), ("വേണ്ട", Some(false)), ("അമ്മയ്ക്ക് വേണ്ട", None)] {
            assert_eq!(spoken_answer(said, &send), want, "{said}");
        }
        let pay = q("click x", "Pay now", AskMode::WhenItMatters).unwrap();
        assert_eq!((spoken_answer("allow", &pay), spoken_answer("click it", &pay), spoken_answer("stop", &pay)), (None, None, Some(false)));
    }

    #[test]
    fn asks_when_it_matters() {
        let m = AskMode::WhenItMatters;
        assert!(q("click x", "Pay now", m).unwrap().danger);
        assert!(q("click x", "Delete file", m).unwrap().danger);
        for t in ["Send", "Post", "Reply", "Share", "Submit", "Continue"] {
            assert!(q("click x", t, m).is_none() && q("click x", t, AskMode::Always).is_some(), "{t}");
        }
        assert!(!q("click x", "Install", m).unwrap().danger && q("click x", "OK", m).is_some());
        assert!(q("click x", "削除", m).is_some(), "names it can't read");
        assert!(q("click", "", m).is_some(), "nothing known under the pointer");
        assert!(q("click x", "Bold", m).is_none());
        for (t, asks) in [("Checkout", false), ("Proceed to checkout", false), ("Proceed to Buy (3 items)", false), ("Proceed to pay", true), ("Place order", true), ("Pay ₹214", true), ("Buy now", true)] {
            assert_eq!(q("click x", t, m).is_some(), asks, "{t}");
        }
        assert!(q("click x", "Payload", m).is_none(), "“pay” must be a whole word");
        assert!(q("press enter", "", m).is_none() && q("press ctrl+enter", "", m).is_none() && q("press enter", "", AskMode::Always).is_some());
        assert!(q("press delete", "", m).unwrap().danger);
        for t in ["press ctrl+w", "press ctrl+q", "press ctrl+shift+w", "close tab", "press alt+f4", "close window"] {
            assert!(q(t, "", m).is_none() && closes(&parse(t).unwrap()[0]) && q(t, "", AskMode::Always).is_some(), "{t}");
        }
        assert!(q("click x", "Subscribe", m).is_none() && q("click x", "Subscribe and pay", m).unwrap().danger);
        assert!(unreadable("മലയാളം") && !unreadable("Delete പോകൂ") && !unreadable("Bold") && !unreadable(""));
        assert!(q("press win+r", "", m).is_some());
        assert!(review(&Command::Type("a\nb".into()), None, m).is_some());
        assert!(q("press ctrl+s", "", m).is_none() && q("type hi", "", m).is_none());
    }

    #[test]
    fn always_asks_before_input_but_not_before_looking() {
        let a = AskMode::Always;
        for t in ["click x", "type hi", "press ctrl+s", "new tab"] {
            assert!(q(t, "Bold", a).is_some(), "{t}");
        }
        for t in ["open downloads", "scroll down", "point to x", "label x"] {
            assert!(q(t, "Bold", a).is_none(), "{t}");
        }
    }
}
