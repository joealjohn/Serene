//! The few choices Serene remembers.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ask_always: bool,
    pub shortcut: usize,
    /// The local AI download was offered once already.
    pub offered: bool,
    /// Turn the microphone on as soon as the bar opens.
    pub listen: bool,
    /// 0 is the local one. The others see the screen, so they need a yes first.
    pub ai: usize,
    /// Nothing means the same as in Windows.
    pub smooth: Option<bool>,
    /// Picked before Serene could tell languages apart. Only counts without the files
    /// for all of them.
    pub malayalam: bool,
    /// The smarter AIs never get a picture, even when they ask.
    pub no_pictures: bool,
    /// Answers are read out loud, in the language they're in.
    pub talk: bool,
    /// Only what starts with this word is meant for Serene.
    pub wake: bool,
    pub wake_word: String,
    /// Only the voice it learned counts.
    pub only_me: bool,
    /// Which of English, Malayalam and Hindi they speak. It listens and answers only in those.
    pub languages: [bool; 3],
    /// The voice for English, Malayalam and Hindi answers. Empty is the usual one.
    pub voices: [String; 3],
    /// Which of Ollama's models works the PC.
    pub ollama: String,
    /// It remembers what worked in each app. Off forgets all of it.
    pub learn: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { ask_always: false, shortcut: 0, offered: false, listen: true, ai: 0, smooth: None, malayalam: false, no_pictures: false, talk: false, wake: false, wake_word: "Serene".into(), only_me: false, languages: [true; 3], voices: Default::default(), ollama: String::new(), learn: true }
    }
}

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Serene").join("settings.json"))
}

impl Settings {
    /// 2 is all languages, whichever is spoken, and needs nobody to choose. Until its
    /// files are here, it's English (0), or Malayalam (1) for whoever had that.
    pub fn tongue(&self) -> usize {
        use serene_ai::malayalam::{both, folder};
        let [english, malayalam, hindi] = self.languages;
        if !malayalam && !hindi {
            return 0;
        }
        if both().is_some() { 2 } else { (malayalam && folder().is_some() && (self.malayalam || !english)) as usize }
    }

    /// The languages as bits: 1 English, 2 Malayalam, 4 Hindi.
    pub fn spoken(&self) -> u8 {
        let mask = self.languages.iter().enumerate().fold(0, |m, (i, on)| m | (*on as u8) << i);
        if mask == 0 { 7 } else { mask }
    }

    /// A missing or damaged file means the defaults, which are the careful ones.
    pub fn load() -> Self {
        let read = || serde_json::from_slice(&std::fs::read(file()?).ok()?).ok();
        let mut s: Settings = read().unwrap_or_default();
        if s.shortcut >= serene_windows::shell::SHORTCUTS.len() {
            s.shortcut = 0;
        }
        if s.ai >= serene_windows::shell::AIS.len() {
            s.ai = 0;
        }
        // Its old name was its wake word.
        if s.wake_word == serene_windows::renamed::OLD {
            s.wake_word = "Serene".into();
        }
        s
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = file().ok_or(std::io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        // Write beside it first, so a crash can't leave half a file.
        let new = path.with_extension("new");
        std::fs::write(&new, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(new, path)
    }
}
