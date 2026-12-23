//! Compares what was heard with the names on the screen. “Open in voices” with
//! an Invoices folder in view means that folder. Only sounds are compared, so
//! nothing here needs a list of names or an AI.
use crate::{parse, Command};

/// Words people use to give commands. On their own they're never a name.
const PLAIN: &[&str] = &[
    "about", "after", "again", "before", "below", "bring", "choose", "click", "close", "could", "delete", "double", "enter", "first", "folder", "forward", "google", "later", "minimize", "maximize",
    "please", "point", "press", "right", "scroll", "search", "second", "select", "send", "show", "start", "switch", "their", "there", "these", "third", "those", "under", "weather", "where", "which",
    "whether", "window", "would", "write",
];
/// Requests that are about something on the screen.
const VERBS: &[&str] = &["double click on", "double click", "right click on", "right click", "click on", "click", "open up", "open", "press on", "press", "select", "choose", "go to", "go into", "point to", "point at", "show me", "tap on", "tap"];
const KINDS: &[&str] = &["folder", "button", "tab", "link", "file", "menu", "icon", "option", "page"];

/// Opening one of these has nothing to do with what's on the screen.
const APPS: &[&str] = &["brave", "browser", "calculator", "calendar", "camera", "chat gpt", "chatgpt", "chrome", "claude", "edge", "excel", "gmail", "notepad", "outlook", "paint", "photos", "settings", "spotify", "teams", "whatsapp", "word", "youtube"];
/// The next word is somebody's name.
const PEOPLE: &[&str] = &["ask", "call", "email", "message", "reply", "tell", "text", "chat"];
/// A name may follow, or ordinary words.
const SEARCHES: &[&str] = &["search", "find", "called", "named", "contact"];

/// Roughly how it sounds: one letter per sound.
fn sounds(text: &str) -> Vec<char> {
    let t: Vec<char> = text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let mut out: Vec<char> = vec![];
    let mut i = 0;
    while i < t.len() {
        let (c, next) = (t[i], t.get(i + 1).copied().unwrap_or(' '));
        let (s, used): (&[char], usize) = match (c, next) {
            ('p', 'h') => (&['f'], 2),
            ('g', 'h') if i > 0 => (&[], 2),
            ('w', 'r') if i == 0 => (&['r'], 2),
            ('k', 'n') if i == 0 => (&['n'], 2),
            ('w', 'h') => (&['w'], 2),
            ('e', 'y') => (&['i'], 2),
            ('c', 'k') => (&['k'], 2),
            ('s', 'h') | ('c', 'h') => (&['x'], 2),
            ('c', 'e' | 'i' | 'y') => (&['s'], 1),
            ('c' | 'q', _) => (&['k'], 1),
            ('x', _) => (&['k', 's'], 1),
            ('z', _) => (&['s'], 1),
            ('y', _) if i > 0 => (&['i'], 1),
            _ => (std::slice::from_ref(&t[i]), 1),
        };
        for s in s {
            if out.last() != Some(s) || s.is_numeric() {
                out.push(*s);
            }
        }
        i += used;
    }
    out
}

fn vowel(c: char) -> bool {
    "aeiou".contains(c)
}

/// What it costs to take one sound for another.
fn swap(a: char, b: char) -> f32 {
    const CLOSE: [&str; 7] = ["bp", "dt", "gk", "fvw", "sx", "mn", "lr"];
    if a == b {
        0.0
    } else if vowel(a) && vowel(b) {
        0.3
    } else if CLOSE.iter().any(|g| g.contains(a) && g.contains(b)) {
        0.45
    } else {
        1.0
    }
}

/// From 0 to 1. 1 means they sound the same.
fn alike(a: &[char], b: &[char]) -> f32 {
    let most = a.len().max(b.len());
    if most == 0 {
        return 0.0;
    }
    let gap = |c: char| if vowel(c) || c == 'h' { 0.5 } else { 1.0 };
    let mut row = vec![0.0f32];
    for c in b {
        row.push(row.last().unwrap() + gap(*c));
    }
    for x in a {
        let mut corner = row[0];
        row[0] += gap(*x);
        for (j, y) in b.iter().enumerate() {
            let best = (corner + swap(*x, *y)).min(row[j] + gap(*y)).min(row[j + 1] + gap(*x));
            corner = std::mem::replace(&mut row[j + 1], best);
        }
    }
    (1.0 - row[b.len()] / most as f32).max(0.0)
}

fn plain(t: &str) -> String {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Words that will be typed or sent are the person's own.
fn dictated(text: &str) -> bool {
    let first = plain(text);
    let first = first.split(' ').next().unwrap_or("");
    ["type", "write", "say", "tell", "reply", "email", "message", "text", "send", "dictate"].contains(&first)
        || plain(text).split(' ').any(|w| ["type", "write", "reply", "draft", "compose", "dictate"].contains(&w))
        || parse(text).is_some_and(|s| s.iter().any(|c| matches!(c, Command::Type(_))))
}

/// The names that sound most like something in the request, best first.
pub fn near<'a>(text: &str, names: &'a [String], most: usize) -> Vec<&'a str> {
    let words: Vec<String> = plain(text).split(' ').map(String::from).collect();
    let mut parts = vec![];
    for n in 1..=3 {
        parts.extend(words.windows(n).map(|w| w.concat()).filter(|w| w.len() > 3 && !PLAIN.contains(&w.as_str())).map(|w| sounds(&w)));
    }
    let mut all: Vec<(f32, &str)> = vec![];
    for name in names {
        let whole = plain(name);
        let pieces = std::iter::once(whole.replace(' ', "")).chain(whole.split(' ').filter(|w| w.len() > 3).map(String::from));
        let best = pieces.map(|p| sounds(&p)).flat_map(|p| parts.iter().map(move |q| alike(&p, q)).collect::<Vec<_>>()).fold(0.0, f32::max);
        if best > 0.55 && !all.iter().any(|a| a.1 == name) {
            all.push((best, name));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().take(most).map(|a| a.1).collect()
}

/// The request, with a misheard name put right if one on the screen clearly fits.
pub fn mend(text: &str, names: &[String]) -> String {
    // An address has to stay exactly as it was said.
    if names.is_empty() || text.contains('@') {
        return text.into();
    }
    let text = people(text, names);
    if dictated(&text) {
        return text;
    }
    named(&text, names).unwrap_or_else(|| homophones(&text, names))
}

/// “Search for Garla”, with Karla in the list of chats.
fn people(text: &str, names: &[String]) -> String {
    let mut words: Vec<String> = text.split_whitespace().map(String::from).collect();
    let low: Vec<String> = words.iter().map(|w| plain(w)).collect();
    let mut known: Vec<(Vec<char>, &str)> = vec![];
    for w in names.iter().flat_map(|n| n.split(|c: char| !c.is_alphanumeric())) {
        // Names start with a capital letter.
        if w.chars().count() >= 4 && w.starts_with(char::is_uppercase) && !known.iter().any(|k| k.1.eq_ignore_ascii_case(w)) {
            known.push((sounds(w), w));
        }
    }
    // “Miranair” is Meera Nair, said quickly.
    for n in names.iter().filter(|n| (2..=3).contains(&n.split_whitespace().count()) && n.split_whitespace().all(|w| w.starts_with(char::is_uppercase))) {
        known.push((sounds(n), n.trim()));
    }
    let small = |w: &str| ["for", "to", "with", "the", "a", "an", "name", "person", "contact", "called", "named", "my", "chat", "of", "up"].contains(&w);
    let Some(verb) = low.iter().position(|w| PEOPLE.contains(&w.as_str()) || SEARCHES.contains(&w.as_str())) else { return text.into() };
    let person = PEOPLE.contains(&low[verb].as_str());
    let Some(at) = (verb + 1..low.len()).find(|i| !small(&low[*i])) else { return text.into() };
    let least = if person { 4 } else { 5 };
    // “a nand” is one name, so the “a” may belong to it.
    let before = at - (["a", "an"].contains(&low[at - 1].as_str()) as usize);
    for (at, n) in [(before, at + 1 - before), (at, 2), (at, 1)] {
        let Some(part) = low.get(at..at + n) else { continue };
        let said = part.concat();
        let heard_right = part.iter().any(|w| known.iter().any(|k| k.1.eq_ignore_ascii_case(w)));
        if heard_right || said.len() < least || PLAIN.contains(&said.as_str()) {
            continue;
        }
        let key = sounds(&said);
        let mut fits: Vec<(f32, &str)> = known.iter().map(|k| (alike(&key, &k.0), k.1)).collect();
        fits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let Some(&(best, name)) = fits.first() else { continue };
        let next = fits.get(1).map_or(0.0, |f| f.0);
        // “flights” isn't a mistake for “Flight”.
        let plural = |a: &str, b: &str| a.strip_suffix('s') == Some(b);
        let same = name.to_lowercase();
        if best >= 0.88 && best - next >= 0.04 && !plural(&said, &same) && !plural(&same, &said) {
            let last = &words[at + n - 1];
            let tail = last[last.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..].to_string();
            words.splice(at..at + n, [format!("{name}{tail}")]);
            return words.join(" ");
        }
    }
    text.into()
}

/// “Open in voices folder”: everything after the verb is one name.
fn named(text: &str, names: &[String]) -> Option<String> {
    let end = text.trim_end_matches(|c: char| !c.is_alphanumeric());
    let (body, tail) = text.split_at(end.len());
    let lower = body.to_lowercase();
    // Cutting by length is only safe when lowering changed no lengths.
    if lower.len() != body.len() {
        return None;
    }
    let verb = VERBS.iter().find(|v| lower.starts_with(&format!("{v} ")))?;
    let mut from = verb.len() + 1;
    for small in ["the ", "my "] {
        if lower[from..].starts_with(small) {
            from += small.len();
        }
    }
    let kind = KINDS.iter().find(|k| lower[from..].ends_with(&format!(" {k}")));
    let to = body.len() - kind.map_or(0, |k| k.len() + 1);
    let said = plain(body.get(from..to)?);
    // More than a name, an app or a website is something else.
    if said.is_empty() || said.split(' ').count() > 5 || APPS.contains(&said.as_str()) || crate::site::address(&said).is_some() {
        return None;
    }
    let mut all: Vec<(f32, &str)> = vec![];
    let key = sounds(&said);
    for name in names {
        let p = plain(name);
        // It was heard right, or close enough for the search to find it.
        if p == said || format!(" {p} ").contains(&format!(" {said} ")) {
            return Some(text.into());
        }
        if !all.iter().any(|a| plain(a.1) == p) {
            all.push((alike(&key, &sounds(&p)), name));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, name) = *all.first()?;
    let next = all.get(1).map_or(0.0, |a| a.0);
    // One wrong sound in a short word makes it another word.
    let enough = if key.len() < 5 { 0.88 } else { 0.74 };
    (best >= enough && best - next >= 0.08).then(|| format!("{}{}{}{tail}", &body[..from], name.trim(), &body[to..]))
}

/// “Add the pink in stacks to the cart”: words that sound just like one on the screen.
fn homophones(text: &str, names: &[String]) -> String {
    let mut known: Vec<(Vec<char>, &str)> = vec![];
    for w in names.iter().flat_map(|n| n.split(|c: char| !c.is_alphanumeric())).filter(|w| w.chars().count() >= 5 && !w.chars().all(char::is_numeric)) {
        if !known.iter().any(|k| k.1.eq_ignore_ascii_case(w)) {
            known.push((sounds(w), w));
        }
    }
    let mut words: Vec<String> = text.split_whitespace().map(String::from).collect();
    let on_screen = |w: &str| known.iter().any(|k| k.1.eq_ignore_ascii_case(w));
    for n in [3, 2, 1] {
        let mut i = 0;
        while i + n <= words.len() {
            let said = plain(&words[i..i + n].join(" "));
            let one = said.replace(' ', "");
            let skip = one.len() < 5 || said.split(' ').any(|w| on_screen(w)) || (n == 1 && PLAIN.contains(&one.as_str()));
            let key = sounds(&one);
            let fits: Vec<&str> = if skip { vec![] } else { known.iter().filter(|k| alike(&key, &k.0) >= 0.94).map(|k| k.1).collect() };
            if let [w] = fits[..] {
                let last = &words[i + n - 1];
                let tail = last[last.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..].to_string();
                words.splice(i..i + n, [format!("{w}{tail}")]);
            }
            i += 1;
        }
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(t: &str) -> Vec<String> {
        t.split('|').map(String::from).collect()
    }

    const FOLDERS: &str = "Accounts|Birthday|Camera roll|Drafts|Estimates|Family|Garden|Holiday|Invoices|Jobs|Kitchen|Letters|New|Sort|View|Address bar";
    const SHOP: &str = "Search products|Cart (0)|Instant film|Instax Mini 13 Blossom Pink|Add to cart|Instax Wide 400 Lilac Purple|Help";

    #[test]
    fn puts_misheard_names_right() {
        let n = names(FOLDERS);
        for (heard, want) in [
            ("Open in voices.", "Open Invoices."),
            ("open the in voice is folder", "open the Invoices folder"),
            ("Open the kitchin folder", "Open the Kitchen folder"),
            ("click on a counts", "click on Accounts"),
            ("Open camera role", "Open Camera roll"),
            ("open the ladders folder", "open the Letters folder"),
        ] {
            assert_eq!(mend(heard, &n), want);
        }
        assert_eq!(mend("add the pink in stacks to the cart", &names(SHOP)), "add the pink Instax to the cart");
        assert_eq!(mend("What does the in stacks wide cost?", &names(SHOP)), "What does the Instax wide cost?");
    }

    #[test]
    fn knows_people_in_the_list() {
        let n = names("Chats|Calls|Karla 10:32 ok see you|Anand|Meera Nair|Flight deals|Search or start a new chat|Nora|Lights");
        for (heard, want) in [
            ("Search for Garla.", "Search for Karla."),
            ("search for a name called Garla", "search for a name called Karla"),
            ("search for kar la", "search for Karla"),
            ("message Garla hello there", "message Karla hello there"),
            ("open WhatsApp and search for Karla", "open WhatsApp and search for Karla"),
            ("open chat with a nand", "open chat with Anand"),
            ("call Mira", "call Meera"),
            ("open the chat with Miranair", "open the chat with Meera Nair"),
            ("open the chat with Meera Nair", "open the chat with Meera Nair"),
            // The rest of a message stays as it was said.
            ("tell Garla the lites are on", "tell Karla the lites are on"),
            ("search for flights", "search for flights"),
            ("search for cheap rice", "search for cheap rice"),
            ("find a good dentist nearby", "find a good dentist nearby"),
            ("search for Virat Kohli", "search for Virat Kohli"),
        ] {
            assert_eq!(mend(heard, &n), want);
        }
    }

    #[test]
    fn leaves_everything_else_alone() {
        let n = names(&format!("{FOLDERS}|{SHOP}|Right|Their|Crone|Cutts"));
        for t in [
            // Heard right already.
            "Open Invoices", "open the letters folder", "add it to the cart", "click add to cart",
            // Not on the screen.
            "open chrome", "open youtube", "open the projects folder", "scroll down", "search for cheap flights", "open notepad", "click the second one", "go back",
            // Somebody's own words.
            "type in voices are echoing", "open notepad and write in voices", "write in voices", "tell Sam in voices", "write an email to their boss",
        ] {
            assert_eq!(mend(t, &n), t);
        }
        // Two fit equally well, so nobody can tell.
        assert_eq!(mend("open the lettas folder", &names("Letters|Lettirs")), "open the lettas folder");
        assert_eq!(mend("open in voices", &[]), "open in voices");
    }

    #[test]
    fn picks_names_worth_mentioning() {
        let n = names(FOLDERS);
        assert_eq!(near("open in voices", &n, 3).first(), Some(&"Invoices"));
        assert!(near("scroll down", &n, 5).is_empty());
    }
}
