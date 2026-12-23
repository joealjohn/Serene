//! Does knowing what's on the screen help with names? Reads recordings, uses no
//! microphone, and everything stays on this PC.
//! names_check <list.json>, a list of [recording, names on the screen, what was said].
use serene_ai::whisper::Whisper;
use serene_core::{heard, listen, Control};
use serde_json::Value;
use std::time::Instant;

fn plain(t: &str) -> String {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn samples(path: &str) -> Vec<i16> {
    let b = std::fs::read(path).expect(path);
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}

fn main() {
    let list: Value = serde_json::from_slice(&std::fs::read(std::env::args().nth(1).expect("a list")).unwrap()).unwrap();
    let ctl = Control::default();
    assert!(ctl.begin());
    let (mut quick, mut careful) = (Whisper::find().expect("the speech files"), Whisper::careful().expect("the careful model"));
    if std::env::var("SERENE_CARD").is_ok_and(|v| v == "0") {
        serene_ai::whisper::no_card();
    }
    println!("graphics card: {} {}", quick.settle(&ctl).unwrap(), careful.settle(&ctl).unwrap());
    let (mut right, mut total) = ([0; 2], 0);
    for row in list.as_array().unwrap() {
        let all = samples(row[0].as_str().unwrap());
        let mut ear = listen::Listener::default();
        for b in all.chunks_exact(listen::BLOCK) {
            if ear.push(b) == listen::Ear::Finished {
                break;
            }
        }
        let sound = if ear.spoke() { ear.sound } else { all };
        let names: Vec<String> = row[1].as_array().unwrap().iter().map(|n| n.as_str().unwrap().into()).collect();
        let want = row[2].as_str().unwrap();
        let mut got = vec![];
        for screen in [&[][..], &names[..]] {
            let since = Instant::now();
            let first = quick.quick(&sound, screen, &ctl).unwrap().unwrap_or_default();
            let first = heard::mend(&first, screen);
            let last = careful.plain(&sound, &heard::near(&first, screen, 6), &ctl).unwrap().unwrap_or_default();
            got.push((heard::mend(&last, screen), since.elapsed().as_millis()));
        }
        total += 1;
        for (n, g) in right.iter_mut().zip(&got) {
            *n += (plain(&g.0) == plain(want)) as usize;
        }
        println!("{want}\n   without the screen: {} ({} ms)\n   with the screen:    {} ({} ms)", got[0].0, got[0].1, got[1].0, got[1].1);
    }
    println!("exact: {} of {total} without the screen, {} with it", right[0], right[1]);
}
