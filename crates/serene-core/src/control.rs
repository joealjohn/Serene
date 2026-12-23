//! Shared between the running task, the bar and the keyboard watcher, so Stop
//! works no matter what the task is doing.
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Running,
    Asking,
    Paused,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Halt {
    Stopped,
    Declined,
    NoAnswer,
    Failed(String),
}

struct State {
    phase: Phase,
    stop: bool,
    answer: Option<bool>,
    /// Somebody is talking, so nothing is done until it's clear what they said.
    held: bool,
    /// A seeing AI is at work, and can take in what else is said.
    listens: bool,
    added: Vec<String>,
}

pub struct Control {
    state: Mutex<State>,
    changed: Condvar,
}

impl Default for Control {
    fn default() -> Self {
        Control { state: Mutex::new(State { phase: Phase::Idle, stop: false, answer: None, held: false, listens: false, added: vec![] }), changed: Condvar::new() }
    }
}

fn left(until: Instant) -> Option<Duration> {
    until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())
}

impl Control {
    fn set(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.lock().unwrap());
        self.changed.notify_all();
    }

    pub fn phase(&self) -> Phase {
        self.state.lock().unwrap().phase
    }

    /// False if a task is already running.
    pub fn begin(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.phase != Phase::Idle {
            return false;
        }
        *s = State { phase: Phase::Running, stop: false, answer: None, held: false, listens: false, added: vec![] };
        true
    }

    pub fn end(&self) {
        self.set(|s| s.phase = Phase::Idle);
    }

    pub fn stop(&self) {
        self.set(|s| s.stop = s.phase != Phase::Idle);
    }

    /// Waits before the next action, until [`Control::release`].
    pub fn hold(&self) {
        self.set(|s| s.held = s.phase == Phase::Running);
    }

    /// More words for the task that's running. `false` if it can't use them.
    pub fn add(&self, words: &str) -> bool {
        let mut s = self.state.lock().unwrap();
        let takes = s.listens && !s.stop && s.phase != Phase::Idle;
        if takes {
            s.added.push(words.trim().into());
        }
        takes
    }

    pub fn has_added(&self) -> bool {
        !self.state.lock().unwrap().added.is_empty()
    }

    /// Everything that was added since the last time.
    pub fn take_added(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().added)
    }

    /// From here on words can be added.
    pub fn listen(&self) {
        self.state.lock().unwrap().listens = true;
    }

    /// The task is done unless something was added. In one go, so no word gets lost.
    pub fn close(&self) -> Vec<String> {
        let mut s = self.state.lock().unwrap();
        s.listens = !s.added.is_empty();
        std::mem::take(&mut s.added)
    }

    pub fn release(&self) {
        self.set(|s| s.held = false);
    }

    pub fn carry_on(&self) {
        self.set(|s| {
            if s.phase == Phase::Paused {
                s.phase = Phase::Running
            }
        });
    }

    /// Counts only while a question is open, so an early click can't answer the next one.
    pub fn answer(&self, yes: bool) {
        self.set(|s| {
            if s.phase == Phase::Asking && s.answer.is_none() {
                s.answer = Some(yes)
            }
        });
    }

    /// A key the person pressed themselves. Returns true if Serene used it up.
    pub fn user_key(&self, escape: bool) -> bool {
        let mut used = false;
        self.set(|s| match (s.phase, escape) {
            (Phase::Idle, _) => {}
            (Phase::Asking, true) => {
                // Esc always wins, even over a yes that came a moment earlier.
                s.answer = Some(false);
                used = true;
            }
            (_, true) => {
                s.stop = true;
                used = true;
            }
            (Phase::Running, false) => s.phase = Phase::Paused,
            _ => {}
        });
        used
    }

    /// Called before every single action. Waits while paused. `true` means it had to wait.
    pub fn checkpoint(&self, paused: impl FnOnce()) -> Result<bool, Halt> {
        {
            let s = self.state.lock().unwrap();
            if s.stop {
                return Err(Halt::Stopped);
            }
            if s.phase != Phase::Paused && !s.held {
                return Ok(false);
            }
        }
        if self.phase() == Phase::Paused {
            paused();
        }
        let mut s = self.state.lock().unwrap();
        while (s.phase == Phase::Paused || s.held) && !s.stop {
            s = self.changed.wait(s).unwrap();
        }
        if s.stop {
            Err(Halt::Stopped)
        } else {
            Ok(true)
        }
    }

    /// Sleeps, but wakes at once for Stop.
    pub fn wait(&self, time: Duration) -> Result<(), Halt> {
        let until = Instant::now() + time;
        let mut s = self.state.lock().unwrap();
        loop {
            if s.stop {
                return Err(Halt::Stopped);
            }
            let Some(t) = left(until) else { return Ok(()) };
            s = self.changed.wait_timeout(s, t).unwrap().0;
        }
    }

    /// Silence is a no.
    pub fn ask(&self, limit: Duration, show: impl FnOnce()) -> Result<(), Halt> {
        {
            let mut s = self.state.lock().unwrap();
            if s.stop {
                return Err(Halt::Stopped);
            }
            s.phase = Phase::Asking;
            s.answer = None;
        }
        show();
        let until = Instant::now() + limit;
        let mut s = self.state.lock().unwrap();
        let result = loop {
            if s.stop {
                break Err(Halt::Stopped);
            }
            match s.answer {
                Some(true) => break Ok(()),
                Some(false) => break Err(Halt::Declined),
                None => {}
            }
            let Some(t) = left(until) else { break Err(Halt::NoAnswer) };
            s = self.changed.wait_timeout(s, t).unwrap().0;
        };
        s.phase = Phase::Running;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn waits_while_somebody_talks() {
        let c = Arc::new(Control::default());
        c.hold();
        assert!(c.begin());
        // Holding counts only for a task that's running.
        assert_eq!(c.checkpoint(|| panic!("not paused")), Ok(false));
        c.hold();
        let other = c.clone();
        let t = std::thread::spawn(move || other.checkpoint(|| panic!("not paused")));
        std::thread::sleep(Duration::from_millis(40));
        assert!(!t.is_finished());
        c.release();
        assert_eq!(t.join().unwrap(), Ok(true));
        // Stop and Esc still work meanwhile.
        c.hold();
        assert!(c.user_key(true));
        assert_eq!(c.checkpoint(|| {}), Err(Halt::Stopped));
        c.end();
        assert!(c.begin());
        assert_eq!(c.checkpoint(|| {}), Ok(false));
    }
}
