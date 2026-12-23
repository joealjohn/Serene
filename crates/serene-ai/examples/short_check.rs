//! How well very short sounds (0.4 to 0.8 s of voice) tell the owner apart.
//! short_check <folder of the owner> <folders of others>. Numbers only.
use serene_ai::voiceid::*;
fn read(f: &str) -> Vec<Vec<i16>> {
    let mut all: Vec<_> = std::fs::read_dir(f).unwrap().flatten().map(|p| p.path()).filter(|p| p.extension().is_some_and(|x| x == "wav") && !p.file_name().unwrap().to_string_lossy().contains('-')).collect();
    all.sort();
    all.iter().map(|p| std::fs::read(p).unwrap()[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()).collect()
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut e = Ears::load().unwrap();
    let own = read(&a[0]);
    let mut bank: Vec<_> = own[..3].iter().filter_map(|s| e.print_of(s)).collect();
    bank.push(average(&bank));
    let others: Vec<Vec<i16>> = a[1..].iter().flat_map(|f| read(f).into_iter().take(10)).collect();
    for ms in [400usize, 550, 750] {
        let mut row = vec![];
        for (name, set) in [("owner", &own[3..]), ("others", &others[..])] {
            let mut s = vec![];
            for c in set {
                // Starts where the voice does, and quiet around it, as a real short request.
                let peak = c.iter().map(|v| v.unsigned_abs()).max().unwrap_or(1) / 6;
                let from = c.iter().position(|v| v.unsigned_abs() > peak).unwrap_or(0);
                for at in [from, from + 6400] {
                    let Some(w) = c.get(at..at + ms * 16) else { continue };
                    if let Some(p) = e.print_of_part(&[&vec![0i16; 1600][..], w, &vec![0i16; 4000]].concat()) { s.push(closest(&bank, &p)); }
                }
            }
            s.sort_by(f32::total_cmp);
            let q = |p: f32| s[((s.len() - 1) as f32 * p) as usize];
            row.push(format!("{name} ({}) 5% {:.2} 10% {:.2} 25% {:.2} half {:.2} 75% {:.2} 90% {:.2} 95% {:.2}", s.len(), q(0.05), q(0.1), q(0.25), q(0.5), q(0.75), q(0.9), q(0.95)));
        }
        println!("{ms} ms\n  {}\n  {}", row[0], row[1]);
    }
}
