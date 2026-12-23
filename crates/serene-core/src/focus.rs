//! Keeps the parts of a recording that the owner said, when somebody else or a TV talks
//! before, after or in between. It looks at pieces of 1.3 seconds, each told apart by its
//! voice. Two people at the same moment can't be pulled apart this way.
use crate::listen::{loudness, BLOCK};
use std::ops::Range;

/// How long a piece is, and how far the next one starts after it, in blocks of 20 ms.
pub const WINDOW: usize = 65;
pub const HOP: usize = 20;
/// Of a real person at their laptop, 95 % of the pieces come to 0.41 or more, and 99 % of
/// other people's stay under 0.25.
const ME: f32 = 0.36;
const OTHER: f32 = 0.28;

/// A piece, by the block it starts at, and how much it sounds like the owner. Nothing if
/// hardly anybody talks in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub at: usize,
    pub like: Option<f32>,
}

/// Whether there's enough voice in this piece to tell whose it is. `peak` is the loudest
/// block of the whole recording.
pub fn enough(piece: &[i16], peak: f32) -> bool {
    piece.chunks_exact(BLOCK).filter(|b| loudness(b) > (peak * 0.06).max(130.0)).count() * 10 >= WINDOW * 6
}

fn other(l: &Look) -> bool {
    l.like.is_some_and(|s| s < OTHER)
}

fn me(l: &Look) -> bool {
    l.like.is_some_and(|s| s >= ME)
}

/// The owner said something, and by now only somebody else talks. So the request is over,
/// even if the room never gets quiet.
pub fn left(looks: &[Look]) -> bool {
    let voices: Vec<&Look> = looks.iter().filter(|l| l.like.is_some()).collect();
    voices.iter().any(|l| me(l)) && voices.iter().rev().take_while(|l| other(l)).count() >= 2
}

/// The quietest tenth of a second near this block, so no word is cut in half.
fn gap(sound: &[i16], near: usize) -> usize {
    let n = sound.len() / BLOCK;
    let (from, to) = (near.saturating_sub(15), (near + 15).min(n.saturating_sub(5)));
    (from..to).map(|b| (b + 2, loudness(&sound[b * BLOCK..(b + 5) * BLOCK]))).min_by(|a, b| a.1.total_cmp(&b.1)).map_or(near.min(n), |g| g.0)
}

/// The owner's parts, as places in the sound. Nothing if all of it can stay, or if the
/// owner isn't in it at all: whether that counts is decided elsewhere.
pub fn mine(looks: &[Look], sound: &[i16]) -> Option<Vec<Range<usize>>> {
    let voices: Vec<&Look> = looks.iter().filter(|l| l.like.is_some()).collect();
    if !voices.iter().any(|l| me(l)) {
        return None;
    }
    let end = sound.len();
    let (mut out, mut from, mut i) = (vec![], 0, 0);
    while i < voices.len() {
        let run = voices[i..].iter().take_while(|l| other(l)).count();
        // One odd piece can be a cough or a laugh of the owner.
        if run < 2 {
            i += run.max(1);
            continue;
        }
        // A piece counts as somebody else's when about two thirds of it are.
        let start = if i == 0 { 0 } else { gap(sound, (voices[i].at + WINDOW * 35 / 100).saturating_sub(HOP / 2)) * BLOCK };
        let stop = if i + run == voices.len() { end } else { gap(sound, voices[i + run - 1].at + WINDOW * 65 / 100 + HOP / 2) * BLOCK };
        if start > from {
            out.push(from..start);
        }
        from = stop.max(from);
        i += run;
    }
    if from < end {
        out.push(from..end);
    }
    (out != [0..end] && !out.is_empty()).then_some(out)
}

pub fn only(sound: &[i16], parts: &[Range<usize>]) -> Vec<i16> {
    parts.iter().flat_map(|r| &sound[r.start.min(sound.len())..r.end.min(sound.len())]).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds of talk by the owner (`true`) or somebody else, with a short gap between.
    /// Returns the looks, the sound, and where the owner's parts really are.
    fn scene(parts: &[(bool, f32)]) -> (Vec<Look>, Vec<i16>, Vec<Range<usize>>) {
        let (mut who, mut sound, mut real) = (vec![], vec![], vec![]);
        for (mine, secs) in parts {
            let from = sound.len();
            for _ in 0..(secs * 50.0) as usize {
                who.push(*mine as u8 as f32);
                sound.extend((0..BLOCK).map(|i| if i % 2 == 0 { 3000 } else { -3000 }));
            }
            if *mine {
                real.push(from..sound.len());
            }
            for _ in 0..6 {
                who.push(*mine as u8 as f32);
                sound.extend([0i16; BLOCK]);
            }
        }
        let looks = (0..).map(|k| k * HOP).take_while(|at| at + WINDOW <= who.len()).map(|at| {
            let part = who[at..at + WINDOW].iter().sum::<f32>() / WINDOW as f32;
            Look { at, like: Some(0.1 + 0.5 * part) }
        });
        (looks.collect(), sound, real)
    }

    #[test]
    fn keeps_only_what_the_owner_said() {
        for parts in [
            vec![(true, 2.5), (false, 4.0)],
            vec![(false, 3.0), (true, 2.0)],
            vec![(false, 3.0), (true, 2.2), (false, 3.0)],
            vec![(true, 2.5), (false, 3.0), (true, 2.5)],
        ] {
            let (looks, sound, real) = scene(&parts);
            let got = mine(&looks, &sound).unwrap_or_else(|| panic!("{parts:?} {looks:?}"));
            assert_eq!(got.len(), real.len(), "{parts:?}");
            for (g, r) in got.iter().zip(&real) {
                assert!(g.start <= r.start && g.end >= r.end, "{parts:?} lost some: {g:?} {r:?}");
                assert!(r.start - g.start <= 20 * BLOCK && g.end - r.end <= 20 * BLOCK, "{parts:?} kept too much: {g:?} {r:?}");
            }
            assert!(only(&sound, &got).len() < sound.len());
        }
    }

    #[test]
    fn leaves_everything_else_alone() {
        for parts in [vec![(true, 6.0)], vec![(false, 6.0)], vec![(true, 1.0)]] {
            let (looks, sound, _) = scene(&parts);
            assert_eq!(mine(&looks, &sound), None, "{parts:?}");
            assert!(!left(&looks));
        }
        // One odd piece in the middle, and pieces nobody can be sure about.
        let odd = |v: &[f32]| v.iter().enumerate().map(|(i, s)| Look { at: i * HOP, like: Some(*s) }).collect::<Vec<_>>();
        assert_eq!(mine(&odd(&[0.5, 0.2, 0.5, 0.32, 0.31, 0.5]), &vec![3000; 200 * BLOCK]), None);
        assert_eq!(mine(&[], &[]), None);
    }

    #[test]
    fn a_tv_that_goes_on_doesnt_keep_it_waiting() {
        let (looks, ..) = scene(&[(true, 2.0), (false, 6.0)]);
        let first = (0..=looks.len()).find(|n| left(&looks[..*n])).unwrap();
        // The end of the piece that decides it.
        let at = (looks[first - 1].at + WINDOW) as f32 / 50.0;
        assert!(at > 2.5 && at < 4.0, "{at}");
        let (looks, ..) = scene(&[(true, 2.0), (false, 1.0), (true, 2.0)]);
        assert!(!left(&looks));
    }

    #[test]
    fn silence_says_nothing_about_who_it_was() {
        let talk = vec![3000i16; WINDOW * BLOCK];
        let mut half = talk.clone();
        half[20 * BLOCK..].fill(10);
        assert!(enough(&talk, 3000.0) && !enough(&half, 3000.0));
    }
}
