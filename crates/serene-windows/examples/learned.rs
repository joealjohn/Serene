//! Learns on a real window, with an AI that follows a script. Give it the test window's script.
use serene_core::memory::Memory;
use serene_core::pilot::{pilot, Pilot};
use serene_core::*;
use serene_windows::{Marks, WinDesktop};
use std::time::{Duration, Instant};

struct Script {
    icon: bool,
    asked: usize,
    seen: Vec<Thing>,
}

impl Pilot for Script {
    fn fly(&mut self, _: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        self.asked += 1;
        self.seen = seen.things.clone();
        let hit = seen.things.iter().find(|t| if self.icon { t.kind == "icon" } else { t.name == "Export" });
        let Some(t) = hit else { return Err(Halt::Failed(format!("not in the list: {:?}", seen.things))) };
        let one = |act| Step { act, at: Some(t.at), size: None, effect: Effect::None };
        let mut steps = vec![one(Act::Click(ClickKind::Single))];
        steps.extend(self.icon.then(|| one(Act::Called("Share".into()))));
        steps.push(one(Act::Always));
        crew.act(&steps, true)?;
        Ok(String::new())
    }
}

fn main() {
    serene_windows::init();
    let mut child = std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File", &std::env::args().nth(1).unwrap()]).spawn().unwrap();
    let file = std::env::temp_dir().join("serene-learned-test.txt");
    let _ = std::fs::remove_file(&file);
    let mut d = WinDesktop::new(Marks::start());
    d.learn_in(file.clone());
    let mut w = None;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(200));
        w = d.window_called("Serene learning test").map(|w| w.0);
        if w.is_some() {
            break;
        }
    }
    let mut bad = 0;
    let mut check = |what: &str, ok: bool| {
        println!("{} {what}", if ok { "ok  " } else { "FAIL" });
        bad += !ok as usize;
    };
    if let Some(w) = w {
        d.to_front(w);
        std::thread::sleep(Duration::from_millis(500));
        for (words, icon) in [("export this", false), ("share it with the icon", true)] {
            for turn in 1..=3 {
                let ctl = Control::default();
                ctl.begin();
                let mut ai = Script { icon, asked: 0, seen: vec![] };
                let (since, mut end) = (Instant::now(), None);
                pilot(words, w, &mut d, &mut ai, &ctl, AskMode::WhenItMatters, Timing::default(), true, &mut |e| end = Some(e));
                let ms = since.elapsed().as_millis();
                check(&format!("“{words}” time {turn}: AI asked {} times, {ms} ms, {end:?}", ai.asked), ai.asked == (turn < 3) as usize && matches!(end, Some(Event::Done(_))));
                if icon && turn < 3 {
                    let name = ai.seen.iter().find(|t| t.kind == "icon").map(|t| t.name.clone());
                    check(&format!("the icon is called {name:?}"), name.as_deref() == Some(if turn == 1 { "?" } else { "Share" }));
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let v = d.view(w).unwrap_or_default();
        let count = v.texts.iter().map(|t| t.0.clone()).find(|t| t.starts_with("export "));
        check(&format!("the window counted {count:?}"), count.as_deref() == Some("export 3 icon 3"));
    } else {
        check("the test window opened", false);
    }
    let _ = child.kill();
    let kept = Memory::open(file.clone());
    check("it's still known after a restart", kept.sure("powershell", "export this").is_some());
    let _ = std::fs::remove_file(file);
    println!("{bad} failed");
}
