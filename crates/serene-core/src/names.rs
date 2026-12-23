//! Compares names of people and groups the way a person would: decorated letters
//! read as normal ones, a letter heard wrong still fits, and Malayalam is compared
//! by its sound.
use crate::spoken::{apart, native as malayalam, of_malayalam, of_name};

const SMALL: &str = "ᴀaʙbᴄcᴅdᴇeꜰfɢgʜhɪiᴊjᴋkʟlᴍmɴnᴏoᴘpꞯqǫqʀrꜱsᴛtᴜuᴠvᴡwʏyᴢzғfℎhℯeℊgℴo";
const LARGE: &str = "ℬBℰEℱFℋHℐIℒLℳMℛRℂCℍHℕNℙPℚQℝRℤZℭCℌHℑIℜRℨZ";

/// The normal letter behind a decorated one.
fn normal(c: char) -> Option<char> {
    let n = c as u32;
    let latin = |i: u32| char::from(if i < 26 { b'A' + i as u8 } else { b'a' + (i - 26) as u8 });
    match n {
        0x1D400..=0x1D6A3 => Some(latin((n - 0x1D400) % 52)),
        0x1D7CE..=0x1D7FF => char::from_digit((n - 0x1D7CE) % 10, 10),
        0xFF10..=0xFF19 | 0xFF21..=0xFF3A | 0xFF41..=0xFF5A => char::from_u32(n - 0xFEE0),
        0x24B6..=0x24E9 => Some(latin(n - 0x24B6)),
        0x1F130..=0x1F149 => Some(latin(n - 0x1F130)),
        0x1F150..=0x1F169 => Some(latin(n - 0x1F150)),
        0x1F170..=0x1F189 => Some(latin(n - 0x1F170)),
        _ if c.is_ascii() => None,
        _ => [SMALL, LARGE].iter().find_map(|t| {
            let t: Vec<char> = t.chars().collect();
            t.chunks_exact(2).find(|p| p[0] == c).map(|p| p[1])
        }),
    }
}

/// “™ Exᴘʟᴏʀᴇʀᴢ” → “TM Explorerz”. Other names stay as they are.
pub fn readable(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '™' => out += "TM",
            _ => out.push(normal(c).unwrap_or(c)),
        }
    }
    out
}

/// A letter of the alphabet as it's said, in Malayalam or Hindi writing.
pub fn letter_name(w: &str) -> Option<char> {
    Some(match w {
        "ए" => 'a',
        "बी" => 'b',
        "सी" => 'c',
        "डी" => 'd',
        "ई" | "इ" => 'e',
        "एफ" => 'f',
        "जी" => 'g',
        "एच" => 'h',
        "आई" | "आइ" => 'i',
        "जे" => 'j',
        "के" => 'k',
        "एल" => 'l',
        "एम" => 'm',
        "एन" => 'n',
        "ओ" => 'o',
        "पी" => 'p',
        "क्यू" => 'q',
        "आर" => 'r',
        "एस" => 's',
        "टी" => 't',
        "यू" => 'u',
        "वी" => 'v',
        "डब्ल्यू" | "डबल्यू" => 'w',
        "एक्स" => 'x',
        "वाई" | "वाय" => 'y',
        "जेड" | "ज़ेड" => 'z',
        "എ" | "ഏ" => 'a',
        "ബി" => 'b',
        "സി" => 'c',
        "ഡി" => 'd',
        "ഇ" | "ഈ" => 'e',
        "എഫ്" => 'f',
        "ജി" => 'g',
        "എച്ച്" | "എച്" | "ഹെച്ച്" => 'h',
        "ഐ" => 'i',
        "ജെ" | "ജേ" => 'j',
        "കെ" | "കേ" => 'k',
        "എൽ" | "എല്" => 'l',
        "എം" => 'm',
        "എൻ" | "എന്" => 'n',
        "ഒ" | "ഓ" => 'o',
        "പി" => 'p',
        "ക്യു" | "ക്യൂ" => 'q',
        "ആർ" | "ആര്" => 'r',
        "എസ്" => 's',
        "ടി" => 't',
        "യു" | "യൂ" => 'u',
        "വി" => 'v',
        "ഡബ്ല്യു" | "ഡബ്ല്യൂ" | "ഡബ്ലിയു" => 'w',
        "എക്സ്" => 'x',
        "വൈ" => 'y',
        "ഇസഡ്" | "സെഡ്" | "സെറ്റ്" => 'z',
        _ => return None,
    })
}

/// Lower case words. Letters said one by one become one word: ഇ.എം.ഐ is “emi”.
fn words(t: &str) -> Vec<String> {
    let t = readable(t).to_lowercase();
    let inside = |c: char| c.is_alphanumeric() || malayalam(c) || matches!(c, '\u{200c}' | '\u{200d}');
    let mut out: Vec<String> = vec![];
    let mut spelled = false;
    for w in t.split(|c| !inside(c)).filter(|w| !w.is_empty()) {
        let one = letter_name(w).map(String::from).or_else(|| (w.chars().count() == 1 && w.is_ascii()).then(|| w.to_string()));
        match (one, spelled) {
            (Some(l), true) => out.last_mut().unwrap().push_str(&l),
            (one, _) => {
                spelled = one.is_some();
                out.push(one.unwrap_or_else(|| w.into()));
            }
        }
    }
    out
}

fn close(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let part = |x: &[char], y: &[char]| 1.0 - apart(x, y) as f32 / x.len().max(y.len()).max(1) as f32;
    let sound = |t: &str| if t.chars().any(malayalam) { of_malayalam(t) } else { of_name(t) };
    let (p, q) = (sound(a), sound(b));
    // Vowels are missing in a sound, so it never counts as much as the letters.
    let heard = if p.len().min(q.len()) < 2 { 0.0 } else { part(&p, &q) * if p.len().min(q.len()) == 2 { 0.8 } else { 0.95 } };
    let score = match a.chars().any(malayalam) != b.chars().any(malayalam) {
        true => heard,
        false => {
            let begins = x.len().min(y.len()) >= 4 && (a.starts_with(b) || b.starts_with(a));
            part(&x, &y).max(heard * 0.85).max(if begins { 0.85 } else { 0.0 })
        }
    };
    if score < 0.6 { 0.0 } else { score }
}

/// How well this name fits what they said, from 0 to 1.
pub fn likeness(said: &str, name: &str) -> f32 {
    let (want, have) = (words(said), words(name));
    if want.is_empty() || have.is_empty() {
        return 0.0;
    }
    if want == have {
        return 1.0;
    }
    // Two letters are heard wrong all the time, so they count little.
    let weight = |w: &String| match w.chars().count() {
        0..3 => 1.0,
        n => n as f32,
    };
    let all: f32 = want.iter().map(weight).sum();
    let fits: f32 = want.iter().map(|w| weight(w) * have.iter().map(|h| close(w, h)).fold(0.0, f32::max)).sum();
    let extra = have.len().saturating_sub(want.len()) as f32;
    (fits / all - (extra * 0.02).min(0.1)).clamp(0.0, 0.99)
}

/// The one name that is meant. `Err` has the closest ones, the best first.
pub fn the_one(said: &str, names: &[String]) -> Result<usize, Vec<usize>> {
    let mut all: Vec<(usize, f32)> = names.iter().enumerate().map(|(i, n)| (i, likeness(said, n))).filter(|(_, s)| *s >= 0.5).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    match &all[..] {
        [(i, s), rest @ ..] if *s >= 0.7 => {
            let other = rest.iter().find(|(o, _)| words(&names[*o]) != words(&names[*i]));
            if *s == 1.0 || other.is_none_or(|(_, o)| s - o >= 0.08) {
                return Ok(*i);
            }
        }
        _ => {}
    }
    Err(all.into_iter().map(|(i, _)| i).take(5).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_decorated_letters() {
        assert_eq!(readable("™ Exᴘʟᴏʀᴇʀᴢ"), "TM Explorerz");
        assert_eq!(readable("𝓢𝓪𝓶 𝐖𝐨𝐫𝐤 Ｆｕｎ ⓒⓛⓤⓑ 𝟗"), "Sam Work Fun club 9");
        assert_eq!(readable("വിഷ്ണു 🎉 Zoë"), "വിഷ്ണു 🎉 Zoë");
    }

    #[test]
    fn finds_the_group_that_was_meant() {
        let all: Vec<String> = ["Maya", "™ Exᴘʟᴏʀᴇʀᴢ ♂️", "Office Team", "Rajesh Nair", "Ratheesh K", "Vishnu MCA", "Vishnu Work", "Family", "Sam", "Sam Work", "College Friends 2024"].map(String::from).to_vec();
        let one = |t: &str| the_one(t, &all).ok().map(|i| all[i].as_str());
        for (said, want) in [
            ("explorers", "™ Exᴘʟᴏʀᴇʀᴢ ♂️"), ("EM Explorers", "™ Exᴘʟᴏʀᴇʀᴢ ♂️"), ("ടി.എം. എക്സ്പ്ലോറേഴ്സ്", "™ Exᴘʟᴏʀᴇʀᴢ ♂️"), ("office team", "Office Team"), ("Rajesh", "Rajesh Nair"), ("രാജേഷ്", "Rajesh Nair"),
            ("രതീഷ്", "Ratheesh K"), ("Vishnu MCA", "Vishnu MCA"), ("വിഷ്ണു എം.സി.എ", "Vishnu MCA"), ("ഫാമിലി", "Family"), ("Sam", "Sam"), ("sam work", "Sam Work"), ("college friends", "College Friends 2024"),
            ("राजेश", "Rajesh Nair"), ("फैमिली", "Family"), ("ऑफिस टीम", "Office Team"),
        ] {
            assert_eq!(one(said), Some(want), "{said}: {:?}", all.iter().map(|n| (n, likeness(said, n))).filter(|n| n.1 > 0.0).collect::<Vec<_>>());
        }
        // Two fit, or nobody does. Then nobody gets the message.
        for said in ["Vishnu", "വിഷ്ണു", "Rahul", "work", ""] {
            assert_eq!(one(said), None, "{said}");
        }
    }
}
