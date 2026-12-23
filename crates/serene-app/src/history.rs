//! The last requests and what was done about them, in a file on this PC only.
//! It shows what went wrong when something did. Typed text is never in it.
use serene_core::Event;
use std::fs::{create_dir_all, read_to_string, write, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const MOST: u64 = 60_000;

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Serene").join("history.txt"))
}

pub fn note(line: &str) {
    if cfg!(test) {
        return;
    }
    let Some(path) = file() else { return };
    // Only the newer half stays when it gets long.
    if path.metadata().is_ok_and(|m| m.len() > MOST) {
        if let Ok(all) = read_to_string(&path) {
            let lines: Vec<&str> = all.lines().collect();
            let _ = write(&path, lines[lines.len() / 2..].join("\n") + "\n");
        }
    }
    let _ = path.parent().map(create_dir_all);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {line}", serene_windows::clock());
    }
}

pub fn event(e: &Event) {
    match e {
        Event::Step { text, .. } => note(&format!("  {text}")),
        Event::Ask(q) => note(&format!("  asks: {}", q.title)),
        Event::Paused => note("  paused"),
        Event::Done(t) if t.is_empty() => note("  done"),
        Event::Done(t) => note(&format!("  done: {t}")),
        Event::Stopped(t) => note(&format!("  stopped: {t}")),
        Event::Failed(t) => note(&format!("  failed: {t}")),
    }
}
