//! Decides when somebody starts and stops talking. Sound comes in as 20 ms
//! blocks at 16,000 samples a second.

pub const RATE: u32 = 16_000;
pub const BLOCK: usize = RATE as usize / 50;
/// Kept from before the first loud block, so the first word isn't cut off.
const BEFORE: usize = 18;
/// A pause this long ends any request, even “search for…”.
pub const LONGEST: usize = 60;
/// This long when it isn't known yet what was said.
pub const PAUSE: usize = 35;
/// This long when the words are known and sound finished.
pub const KNOWN_PAUSE: usize = 25;
/// A pause this long ends a request that's already a whole command.
pub const SHORT_PAUSE: usize = 13;
const MOST: usize = 30 * 50;
const PATIENCE: usize = 12 * 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ear {
    Waiting,
    Talking,
    Finished,
    /// Nobody said anything.
    Nothing,
}

#[derive(Default)]
pub struct Listener {
    pub sound: Vec<i16>,
    active: bool,
    loud: usize,
    quiet: usize,
    talked: usize,
    blocks: usize,
    floor: f32,
    peak: i32,
    /// Blocks in a row that are surely somebody talking, and whether there were enough.
    clear: usize,
    sure: bool,
    /// The quietest it got lately, for when steady noise starts.
    lowest: f32,
}

/// Louder than this is somebody talking to the PC, not a sound in the room.
const CLEAR: f32 = 380.0;

pub fn loudness(block: &[i16]) -> f32 {
    (block.iter().map(|s| (*s as f32).powi(2)).sum::<f32>() / block.len().max(1) as f32).sqrt()
}

impl Listener {
    pub fn push(&mut self, block: &[i16]) -> Ear {
        let level = loudness(block);
        self.blocks += 1;
        self.peak = self.peak.max(block.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0));
        // Follows a fan or a street, so steady noise doesn't count as talking.
        if self.blocks == 1 {
            self.floor = level.min(400.0);
        } else if !self.active {
            self.floor += (level - self.floor) * if level < self.floor { 0.3 } else { 0.02 };
        }
        let loud = level > (self.floor * 2.5).clamp(130.0, 2500.0);
        self.loud = if loud { self.loud + 1 } else { 0 };
        self.clear = if loud && level > CLEAR { self.clear + 1 } else { 0 };
        self.sure |= self.clear >= 4;
        self.lowest = if self.loud <= 1 { level } else { self.lowest.min(level) };
        self.sound.extend_from_slice(block);
        if !self.active {
            let keep = BEFORE * BLOCK;
            if self.loud >= 4 {
                self.active = true;
            } else if self.sound.len() > keep {
                self.sound.drain(..self.sound.len() - keep);
            }
            return match self.active {
                true => Ear::Talking,
                false if self.blocks >= PATIENCE => Ear::Nothing,
                false => Ear::Waiting,
            };
        }
        // Late in a pause, a click or a cough isn't somebody going on.
        let talking = loud && (self.quiet < 15 || self.loud >= 4);
        self.quiet = if talking { 0 } else { self.quiet + 1 };
        self.talked += talking as usize;
        if self.quiet >= LONGEST || self.sound.len() >= MOST * BLOCK {
            Ear::Finished
        } else {
            Ear::Talking
        }
    }

    /// Ready for the next request, with the microphone still on.
    pub fn next(&mut self) {
        // Noise that never stopped is how the room sounds now.
        if self.quiet < SHORT_PAUSE {
            self.floor = self.lowest;
        }
        // Only the pause is kept, never a word that was already used.
        let keep = self.quiet.min(BEFORE) * BLOCK;
        self.sound.drain(..self.sound.len().saturating_sub(keep));
        (self.active, self.sure) = (false, false);
        (self.loud, self.clear, self.quiet, self.talked) = (0, 0, 0, 0);
    }

    /// Clearly somebody talking, so it may interrupt what's going on.
    pub fn sure(&self) -> bool {
        self.active && self.sure
    }

    /// Blocks since the last word. 0 while somebody is talking.
    pub fn pause(&self) -> usize {
        self.quiet
    }

    /// Goes up whenever there's more to hear.
    pub fn talked(&self) -> usize {
        self.talked
    }

    pub fn spoke(&self) -> bool {
        self.active
    }

    /// Not one sound, not even a hiss: the microphone is off.
    pub fn silent(&self) -> bool {
        self.peak <= 1
    }
}

/// Whisper writes things like “[Music]” or “Thank you.” for silence. Those
/// aren't requests.
pub fn clean(text: &str) -> Option<String> {
    let (mut out, mut inside) = (String::new(), 0i32);
    for c in text.chars() {
        match c {
            '[' | '(' => inside += 1,
            ']' | ')' => inside = (inside - 1).max(0),
            '*' | '♪' => {}
            c if inside == 0 => out.push(if c.is_whitespace() { ' ' } else { c }),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let out = out.trim_start_matches(['-', '.', ',']).trim();
    let low = out.to_lowercase();
    let low = low.trim_end_matches(['.', '!', '?', ',']);
    let made_up = ["", "you", "thank you", "thanks for watching", "thank you for watching", "bye", "the end", "subtitles by the amara.org community", "so"];
    (!made_up.contains(&low) && low.chars().any(char::is_alphanumeric)).then(|| {
        // Whisper ends everything with a full stop. Nobody says one.
        match out.strip_suffix('.') {
            Some(o) if !o.ends_with('.') => crate::site::hear(o),
            _ => crate::site::hear(out),
        }
    })
}

/// Makes a quiet voice louder. Whisper hears quiet speech badly.
pub fn louder(sound: &[i16]) -> Vec<i16> {
    let mut sizes: Vec<i32> = sound.iter().map(|s| (*s as i32).abs()).collect();
    sizes.sort_unstable();
    // Near the top, not the very top, so one click doesn't decide.
    let top = sizes.get(sizes.len().saturating_sub(1 + sizes.len() / 200)).copied().unwrap_or(0).max(1);
    let gain = (14_000.0 / top as f32).clamp(1.0, 20.0);
    sound.iter().map(|s| (*s as f32 * gain).clamp(-32_000.0, 32_000.0) as i16).collect()
}

/// 16-bit mono WAV.
pub fn wav(sound: &[i16]) -> Vec<u8> {
    let n = sound.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + n as usize);
    w.extend(b"RIFF");
    w.extend((n + 36).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 2).to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend(n.to_le_bytes());
    sound.iter().for_each(|s| w.extend(s.to_le_bytes()));
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(volume: f32) -> Vec<i16> {
        (0..BLOCK).map(|i| ((i as f32 * 0.35).sin() * volume) as i16).collect()
    }

    /// Plays (blocks, volume) pairs and says how it ended, and after how many blocks.
    fn play(parts: &[(usize, f32)]) -> (Ear, usize, Listener) {
        let (mut l, mut n, mut e) = (Listener::default(), 0, Ear::Waiting);
        for (blocks, volume) in parts {
            for _ in 0..*blocks {
                n += 1;
                e = l.push(&tone(*volume));
                if matches!(e, Ear::Finished | Ear::Nothing) {
                    return (e, n, l);
                }
            }
        }
        (e, n, l)
    }

    #[test]
    fn ends_after_a_pause_and_not_before() {
        // Talks, thinks for half a second, talks again, then stops.
        let (e, n, l) = play(&[(30, 60.0), (40, 6000.0), (25, 60.0), (40, 6000.0), (100, 60.0)]);
        assert_eq!((e, n), (Ear::Finished, 135 + LONGEST));
        assert!(l.sound.len() / BLOCK >= 105 + LONGEST, "keeps a little from before the first word");
    }

    #[test]
    fn knows_when_somebody_goes_on() {
        let l = play(&[(30, 60.0), (40, 6000.0), (20, 60.0)]).2;
        let (pause, talked) = (l.pause(), l.talked());
        assert!(pause == 20 && talked > 30);
        // A click late in the pause isn't talking. More words are.
        let l = play(&[(30, 60.0), (40, 6000.0), (20, 60.0), (2, 9000.0), (5, 60.0)]).2;
        assert_eq!((l.pause(), l.talked()), (27, talked));
        assert!(play(&[(30, 60.0), (40, 6000.0), (20, 60.0), (10, 6000.0)]).2.talked() > talked);
    }

    #[test]
    fn ignores_clicks_and_steady_noise() {
        assert_eq!(play(&[(20, 60.0), (2, 9000.0), (700, 60.0)]).0, Ear::Nothing);
        assert_eq!(play(&[(700, 500.0)]).0, Ear::Nothing);
        let (e, ..) = play(&[(50, 400.0), (40, 8000.0), (100, 400.0)]);
        assert_eq!(e, Ear::Finished, "still hears somebody over a fan");
        assert!(play(&[(500, 0.0)]).2.silent() && !play(&[(500, 60.0)]).2.silent());
    }

    #[test]
    fn hears_a_quiet_voice_and_makes_it_louder() {
        let (e, _, l) = play(&[(30, 20.0), (40, 300.0), (100, 20.0)]);
        assert_eq!(e, Ear::Finished);
        let up = louder(&l.sound).iter().map(|s| s.abs()).max().unwrap();
        assert!((5_000..=32_000).contains(&up), "{up}");
        assert_eq!(louder(&[20_000; 400]), [20_000; 400], "leaves a loud voice alone");
        assert!(louder(&[]).is_empty());
    }

    /// Plays everything through one open microphone and gives how long each request was.
    fn stay(parts: &[(usize, f32)]) -> (Vec<usize>, Listener) {
        let (mut l, mut all) = (Listener::default(), vec![]);
        for (blocks, volume) in parts {
            for _ in 0..*blocks {
                if l.push(&tone(*volume)) == Ear::Finished {
                    all.push(l.talked());
                    l.next();
                }
            }
        }
        (all, l)
    }

    #[test]
    fn hears_one_request_after_another() {
        // A minute of quiet in between changes nothing.
        let (all, l) = stay(&[(30, 60.0), (40, 6000.0), (3000, 60.0), (50, 6000.0), (60, 60.0), (30, 6000.0), (60, 60.0)]);
        assert_eq!(all.len(), 3, "{all:?}");
        assert!(all[1] >= 45 && all[2] <= 35, "{all:?}");
        assert!(!l.spoke() && l.sound.len() <= BEFORE * BLOCK);
    }

    #[test]
    fn gets_used_to_noise_that_starts_later() {
        let (all, mut l) = stay(&[(50, 60.0), (3200, 900.0)]);
        assert!(all.len() <= 2, "{all:?}");
        assert!(!l.spoke(), "it's the room now");
        for _ in 0..40 {
            l.push(&tone(8000.0));
        }
        assert!(l.sure(), "still hears somebody over it");
    }

    #[test]
    fn only_clear_speech_interrupts() {
        assert!(play(&[(30, 20.0), (40, 6000.0)]).2.sure());
        let quiet = play(&[(30, 20.0), (40, 300.0)]).2;
        assert!(quiet.spoke() && !quiet.sure());
        assert!(!play(&[(30, 20.0), (2, 9000.0), (20, 20.0)]).2.sure(), "a click");
    }

    #[test]
    fn never_listens_for_ever() {
        assert!(play(&[(10, 60.0), (9000, 9000.0)]).1 <= MOST + BEFORE);
    }

    #[test]
    fn drops_what_nobody_said() {
        for t in ["", " [BLANK_AUDIO]\n", "(wind blowing)", " Thank you.", "you", "♪ ♪", "..."] {
            assert_eq!(clean(t), None, "{t:?}");
        }
        assert_eq!(clean(" Open Chrome,\n search cats. [Music]").as_deref(), Some("Open Chrome, search cats"));
        assert_eq!(clean("Thank you note to Sam").as_deref(), Some("Thank you note to Sam"));
    }
}
