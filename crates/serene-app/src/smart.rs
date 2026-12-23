//! ChatGPT, Claude, Gemini or Ollama, kept between requests so it remembers what “it” means.
use serene_ai::{antigravity::Antigravity, chatgpt::ChatGpt, claude::Claude, online::{self, Online}};
use serene_core::{site, Command, Control, Halt, Pilot, Timing};
use serene_windows::{apps, secret, shell};
use std::time::{Duration, Instant};

pub const KEY: &str = "Serene Claude API key";
const GEMINI_KEY: &str = "Serene Gemini API key";

/// What the key for this AI is called in Windows Credential Manager, if it needs one.
pub fn key_name(which: usize) -> Option<&'static str> {
    match which {
        shell::CLAUDE => Some(KEY),
        shell::GEMINI => Some(GEMINI_KEY),
        _ => None,
    }
}

/// After a break, a request is about something new.
const BREAK: Duration = Duration::from_secs(20 * 60);

/// Shorter than for the local AI, because this one looks at the result anyway.
pub const TIMING: Timing = Timing {
    answer: Duration::from_millis(24_000),
    settle: Duration::from_millis(110),
    open: Duration::from_millis(8_000),
    key: Duration::from_millis(8),
    show: Duration::from_millis(120),
};

/// Tells the AI what the other speech program heard as well.
pub struct Heard<'a> {
    pub ai: &'a mut dyn Pilot,
    pub also: Option<&'a str>,
}

impl Pilot for Heard<'_> {
    fn fly(&mut self, request: &str, seen: serene_core::pilot::Seen, crew: &mut dyn serene_core::pilot::Crew, ctl: &Control) -> Result<String, Halt> {
        match self.also.take() {
            Some(a) if a.trim() != request.trim() => self.ai.fly(&format!("{request}\n(The speech program for another language heard the same sound as: “{a}”)"), seen, crew, ctl),
            _ => self.ai.fly(request, seen, crew, ctl),
        }
    }

    fn warm_up(&mut self, ctl: &Control) {
        self.ai.warm_up(ctl)
    }
}

#[derive(Default)]
pub struct Smart {
    ai: Option<(usize, Option<String>, Box<dyn Pilot>)>,
    used: Option<Instant>,
}

impl Smart {
    pub fn connect(&mut self, which: usize) {
        if let Ok(p) = self.get(which) {
            p.warm_up(&Control::default());
        }
    }

    pub fn get(&mut self, which: usize) -> Result<&mut dyn Pilot, Halt> {
        // For Ollama, the model stands in its place: another one is another conversation.
        let key = if which == shell::OLLAMA { Some(online::ollama_model()) } else { key_name(which).and_then(secret::load) };
        let stale = self.used.is_none_or(|t| t.elapsed() > BREAK);
        if stale || self.ai.as_ref().is_none_or(|(w, k, _)| *w != which || *k != key) {
            let new: Box<dyn Pilot> = match which {
                shell::CLAUDE => Box::new(Claude::new(key.clone())?),
                shell::GEMINI => Box::new(Online::gemini(key.clone())?),
                shell::OLLAMA => Box::new(Online::ollama(key.clone().unwrap_or_default())?),
                shell::ANTIGRAVITY => Box::new(Antigravity::default()),
                _ => Box::new(ChatGpt::default()),
            };
            self.ai = Some((which, key, new));
        }
        self.used = Some(Instant::now());
        Ok(self.ai.as_mut().unwrap().2.as_mut())
    }
}

/// What's still done at once on this PC when a smarter AI is chosen. Anything
/// that depends on what's on the screen goes to the AI.
pub fn at_once(steps: &[Command], request: &str) -> bool {
    !steps.is_empty()
        && steps.iter().all(|s| match s {
            Command::ClickNamed(_) | Command::ClickItem(_) | Command::Point(_) | Command::PointItem(_) => false,
            // “Open the second one” and “pull up the reviews” are about the page.
            Command::Open(name) => {
                let r = format!(" {} ", request.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " "));
                // Other folders have to be found on the screen.
                site::address(name).is_some() || apps::is_folder(name) || ![" folder ", " file ", " the ", " this ", " that ", " these ", " it ", " one ", " pull ", " show ", " bring "].iter().any(|w| r.contains(w))
            }
            // “type hello and save it”
            Command::Type(text) => !serene_core::parts::goes_on(text),
            // On a shop's page, “search for a camera” means in that shop.
            Command::Search { browser, .. } => browser.is_some() || site::says_where(request),
            _ => true,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The AI gets both, and only once.
    #[test]
    fn passes_on_what_the_other_program_heard() {
        use serene_core::pilot::{Crew, Seen};
        struct Echo(Vec<String>);
        impl Pilot for Echo {
            fn fly(&mut self, r: &str, _: Seen, _: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
                self.0.push(r.into());
                Ok(String::new())
            }
        }
        struct Nobody;
        impl Crew for Nobody {
            fn act(&mut self, _: &[serene_core::pilot::Step], _: bool) -> Result<Seen, Halt> {
                unreachable!()
            }
            fn say(&mut self, _: &str) {}
        }
        let mut e = Echo(vec![]);
        for also in [Some("പത്തനംതിട്ട"), Some("weather"), None] {
            let mut h = Heard { ai: &mut e, also };
            h.fly("weather", Seen::default(), &mut Nobody, &Control::default()).unwrap();
        }
        assert!(e.0[0].starts_with("weather\n") && e.0[0].contains("“പത്തനംതിട്ട”"));
        assert_eq!(e.0[1..], ["weather", "weather"]);
    }

    #[test]
    fn only_plain_commands_skip_the_ai() {
        let quick = |t: &str| serene_core::parse(t).is_some_and(|s| at_once(&s, t));
        for t in ["scroll down", "open chrome", "open downloads", "open my downloads folder", "new tab", "type hello there", "press enter", "google cats", "open youtube and search for cats", "open browser open my gmail send an email to sam@example.com", "open calculator open notepad"] {
            assert!(quick(t), "{t}");
        }
        for t in ["click the blue one", "search for a pink camera", "where is the save button", "can you pull up the reviews", "open the second one", "open projects folder", "open the invoices folder", "open that", "show me the reviews", "let's add one to the cart", "can you show me my cart", "now play it by yourself until you pass 100", "type hello and save it", "open gmail and send an email to sam@example.com saying hi"] {
            assert!(!quick(t), "{t}");
        }
    }
}
