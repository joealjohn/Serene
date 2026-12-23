//! How well short pieces of sound tell voices apart. Never uses the microphone.
//! focus_check <folder of the owner's recordings, or -> : numbers only, no words.
use serene_ai::{tonic::Tonic, voiceid::*};
use std::time::Instant;

const TEXTS: [&str; 3] = ["Open the calendar and show me what I have on Friday afternoon.", "Play the next song and turn the volume down a little.", "Send a message to Maya that I will be late tonight."];

fn down(s: &[i16], rate: u32) -> Vec<i16> {
    let k = rate as f32 / 16_000.0;
    let n = (s.len() as f32 / k) as usize;
    (0..n).map(|i| { let (a, b) = ((i as f32 * k) as usize, (((i + 1) as f32 * k) as usize).min(s.len())); let p = &s[a..b.max(a + 1)]; (p.iter().map(|v| *v as i32).sum::<i32>() / p.len() as i32) as i16 }).collect()
}

fn main() {
    let mut e = Ears::load().unwrap();
    let mut people: Vec<(String, Vec<Vec<i16>>, Vec<Vec<i16>>)> = vec![];
    for (n, folder) in std::env::args().skip(1).enumerate() {
    let mut own: Vec<Vec<i16>> = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|x| x == "wav") && !p.file_name().unwrap().to_string_lossy().contains('-')).map(|p| std::fs::read(p).unwrap()[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()).collect();
    if own.len() > 5 {
        let mut rest = own.split_off(3);
        rest.truncate(8);
        people.push((if n == 0 { "owner".into() } else { folder.clone() }, own, rest));
    }
    }
    let mut t = Tonic::load().unwrap();
    let rate = t.rate;
    for v in 0..4 {
        let mut say = |x: &str| t.say(x, false, v).ok().map(|s| down(&s, rate));
        let (a, b): (Vec<_>, Vec<_>) = (LINES.iter().filter_map(|l| say(l)).collect(), TEXTS.iter().filter_map(|l| say(l)).collect());
        if a.len() == 3 {
            people.push((format!("voice {v}"), a, b));
        }
    }
    println!("{} people: {:?}", people.len(), people.iter().map(|p| &p.0[..]).map(|n| n.rsplit('/').next().unwrap()).collect::<Vec<_>>());
    let banks: Vec<Vec<Vec<f32>>> = people.iter().map(|p| { let mut b: Vec<_> = p.1.iter().filter_map(|s| e.print_of(s)).collect(); b.push(average(&b)); b }).collect();
    for ms in [700usize, 1000, 1300] {
        let n = ms * 16;
        let (mut same, mut other, mut took, mut runs) = (vec![], vec![], 0.0, 0);
        for (i, p) in people.iter().enumerate() {
            for s in &p.2 {
                for w in s.windows(n).step_by(4800) {
                    let since = Instant::now();
                    let Some(v) = e.print_of_part(w) else { continue };
                    took += since.elapsed().as_secs_f32() * 1000.0;
                    runs += 1;
                    for (j, b) in banks.iter().enumerate() {
                        if i == j { same.push((closest(b, &v), i)) } else { other.push((closest(b, &v), i * 100 + j)) }
                    }
                }
            }
        }
        same.sort_by(|a, b| a.0.total_cmp(&b.0));
        other.sort_by(|a, b| a.0.total_cmp(&b.0));
        let q = |v: &[(f32, usize)], p: f32| v[((v.len() - 1) as f32 * p) as usize].0;
        let own: Vec<_> = same.iter().filter(|s| people[s.1].0 == "owner").copied().collect();
        let vs: Vec<_> = other.iter().filter(|o| people[o.1 % 100].0 == "owner").copied().collect();
        println!("{ms} ms: same 5% {:.2} 10% {:.2} half {:.2} | others half {:.2} 90% {:.2} 95% {:.2} 99% {:.2} | {:.1} ms each, {runs} pieces", q(&same, 0.05), q(&same, 0.1), q(&same, 0.5), q(&other, 0.5), q(&other, 0.9), q(&other, 0.95), q(&other, 0.99), took / runs as f32);
        if !own.is_empty() {
            println!("     real owner: 5% {:.2} 10% {:.2} half {:.2} | others against them 95% {:.2} 99% {:.2}", q(&own, 0.05), q(&own, 0.1), q(&own, 0.5), q(&vs, 0.95), q(&vs, 0.99));
        }
        for cut in [0.2f32, 0.25, 0.3, 0.35] {
            let miss = same.iter().filter(|s| s.0 < cut).count() as f32 / same.len() as f32;
            let wrong = other.iter().filter(|s| s.0 >= cut).count() as f32 / other.len() as f32;
            print!("     at {cut}: owner lost {:.0} %, others let in {:.0} %;", miss * 100.0, wrong * 100.0);
        }
        println!();
    }
}
