//! Requests with several parts, such as “open my browser open Gmail send an
//! email to Sam”, and what it means when somebody goes on talking meanwhile.

/// Where a new part can start after “and”, “then” or a comma.
const STARTS: &[&str] = &[
    "open", "launch", "start", "go to", "go back", "visit", "click", "double click", "right click", "scroll", "press", "type", "write", "search", "google", "look up", "find", "send", "email", "mail", "message", "reply", "compose", "draft", "play", "pause", "close",
    "minimize", "maximize", "copy", "paste", "save", "delete", "select", "create", "make", "add", "take", "turn", "tell", "ask", "read", "summarize", "download", "switch", "show", "set", "call", "check", "put", "fill", "move", "rename", "buy", "order", "book",
];
/// Clear enough to start a new part with nothing in front of it.
const CLEAR: &[&str] = &["open", "launch", "go to", "search for", "send a", "send an", "send email", "compose a", "compose an", "click on", "scroll down", "scroll up", "play some", "play my"];
/// After one of these, “open” belongs to what came before: “how to open”.
const NOT_AFTER: &[&str] = &["to", "for", "the", "a", "an", "how", "is", "in", "on", "with", "of", "my", "and", "or", "can", "not", "don't", "called", "named", "about"];
/// What follows is somebody's own words, whatever they are.
const QUOTES: &[&str] = &["type", "write", "say", "label", "tell", "ask", "message", "text", "reply", "dictate"];
/// Nobody searches for these, so they're the next thing to do.
const NEXT: &[&str] = &["open", "click", "press", "save", "send", "scroll", "close", "play the", "read", "summarize", "tell me", "copy", "download the", "go to", "show me", "email", "message", "type", "turn"];
const MOVES: &[&str] = &["open", "launch", "start", "go", "visit", "scroll", "opened", "opens"];

fn bare(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Every word, and where it starts.
fn words(text: &str) -> Vec<(usize, &str)> {
    text.split_whitespace().map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w)).collect()
}

fn begins(rest: &[(usize, &str)], any: &[&str]) -> bool {
    any.iter().any(|p| {
        let p: Vec<&str> = p.split(' ').collect();
        rest.len() >= p.len() && p.iter().zip(rest).all(|(a, (_, b))| *a == bare(b))
    })
}

fn joins(w: &str) -> bool {
    w.ends_with([',', ';', '.', '!']) || ["and", "then", "also", "&"].contains(&bare(w).as_str()) || w == "&"
}

/// Cuts a request where the next instruction starts. Words to type or send are
/// never cut, because they can say anything.
pub fn pieces(text: &str) -> Vec<&str> {
    let w = words(text);
    let (mut cuts, mut first) = (vec![], 0);
    for i in 1..w.len() {
        let now = &w[first..i];
        if now.iter().take(3).any(|(_, w)| QUOTES.contains(&bare(w).as_str())) {
            break;
        }
        let before = w[i - 1].1;
        let moving = now.iter().take(4).any(|(_, w)| MOVES.contains(&bare(w).as_str()));
        let new = if joins(before) { begins(&w[i..], STARTS) } else { moving && !NOT_AFTER.contains(&bare(before).as_str()) && begins(&w[i..], CLEAR) };
        // “open and close” has nothing in its first part.
        if new && now.iter().any(|(_, w)| !joins(w) || w.len() > 4) {
            cuts.push((first, i));
            first = i;
        }
    }
    cuts.push((first, w.len()));
    cuts.iter()
        .filter(|(a, b)| a < b)
        .map(|&(a, mut b)| {
            while b > a + 1 && ["and", "then", "also", "&"].contains(&w[b - 1].1.trim_matches(',').to_lowercase().as_str()) && b < w.len() {
                b -= 1;
            }
            let end = w[b - 1].0 + w[b - 1].1.len();
            let part = &text[w[a].0..end];
            if b < w.len() { part.trim_end_matches([',', ';', '.', '!']) } else { part }
        })
        .collect()
}

/// Is there another instruction at the end of this name, search or text?
pub fn goes_on(text: &str) -> bool {
    let w = words(text);
    (1..w.len()).any(|i| joins(w[i - 1].1) && begins(&w[i..], NEXT))
}

/// An email address as it's said or written: “sam at gmail dot com”.
pub fn email_address(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(['.', '!', '?', ',']).to_lowercase();
    let spoken = !text.contains('@');
    let mut out = String::new();
    for w in text.split_whitespace() {
        let w = match w {
            "at" if spoken => "@",
            "dot" => ".",
            "underscore" => "_",
            "dash" | "hyphen" => "-",
            w => w,
        };
        // Two plain words in a row aren't an address: “sam john@example.com”.
        let sign = |c: Option<char>| c.is_some_and(|c| "@._-+".contains(c));
        if !out.is_empty() && !sign(out.chars().last()) && !sign(w.chars().next()) && !w.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        out += w;
    }
    valid(&out).then_some(out)
}

pub fn valid(address: &str) -> bool {
    let Some((name, place)) = address.split_once('@') else { return false };
    let parts: Vec<&str> = place.split('.').collect();
    let plain = |p: &&str| !p.is_empty() && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (1..=64).contains(&name.len())
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        && place.len() < 100
        && parts.len() > 1
        && parts.iter().all(plain)
        && parts.last().is_some_and(|e| e.len() > 1 && e.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// “send an email to sam@example.com”, and nothing about what it should say.
pub fn email_to(text: &str) -> Option<String> {
    let lower = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let mut t = lower.as_str();
    for p in ["send ", "write ", "compose ", "draft ", "create ", "start "] {
        t = t.strip_prefix(p).unwrap_or(t);
    }
    for p in ["an ", "a ", "new "] {
        t = t.strip_prefix(p).unwrap_or(t);
    }
    let t = ["email ", "e-mail ", "mail "].iter().find_map(|p| t.strip_prefix(p))?;
    let t = t.strip_prefix("to ").unwrap_or(t);
    let t = [" from my gmail", " from gmail", " in my gmail", " in gmail", " on gmail", " using gmail", " with gmail"].iter().find_map(|e| t.strip_suffix(e)).unwrap_or(t);
    email_address(t)
}

/// Nobody ends a request like this, so there's more to come: “search for”.
pub fn unfinished(text: &str) -> bool {
    let w: Vec<String> = text.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    let Some(last) = w.last().map(String::as_str) else { return false };
    let one = ["open", "search", "google", "type", "write", "find", "click", "ask", "tell", "message", "send", "play", "launch", "email"];
    let always = ["the", "a", "an", "my", "and", "then", "with", "to", "for", "from", "of", "about", "called", "named", "or", "near", "by", "into", "that", "saying", "is", "under", "between", "your", "his", "her", "their"];
    let before = w.len().checked_sub(2).map_or("", |i| w[i].as_str());
    always.contains(&last) || (w.len() == 1 && one.contains(&last)) || (["in", "on", "at"].contains(&last) && !["log", "sign", "turn", "switch", "zoom", "go", "come", "fill", "keep"].contains(&before))
}

/// “…to London” right after “search for cheap flights” belongs to it.
pub fn continues(words: &str) -> bool {
    let w = words.split_whitespace().map(bare).find(|w| !w.is_empty()).unwrap_or_default();
    ["to", "for", "in", "on", "with", "under", "from", "of", "at", "near", "about", "that", "which", "by", "saying", "or", "below", "between", "without", "called", "named", "because", "but"].contains(&w.as_str())
}

/// Something said while a task runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Talk {
    Stop,
    /// A correction. It replaces what's going on.
    Instead,
    /// One more thing to do afterwards.
    Next,
}

pub fn talk(said: &str) -> Talk {
    let w: Vec<String> = said.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    let all = w.join(" ");
    let all = all.strip_suffix(" please").unwrap_or(&all);
    let stops = ["stop", "stop it", "stop that", "stop now", "stop stop", "no stop", "wait", "wait stop", "cancel", "cancel it", "cancel that", "never mind", "nevermind", "forget it", "abort", "hold on", "no", "no no"];
    let stops_ml = ["നിർത്ത്", "നിർത്തൂ", "നിർത്തും", "സ്റ്റോപ്പ്", "വേണ്ട", "നിൽക്ക്", "ക്യാൻസൽ", "रुको", "रुक", "रुक जाओ", "बस", "बस करो", "रहने दो", "मत करो", "नहीं", "स्टॉप", "कैंसल"];
    if stops.contains(&all) || stops_ml.iter().any(|s| all == bare(s)) {
        return Talk::Stop;
    }
    let first = w.first().map_or("", String::as_str);
    let fixes = ["no", "nope", "not", "wait", "stop", "actually", "instead", "sorry"].contains(&first) || ["i meant ", "i mean ", "i said "].iter().any(|p| all.starts_with(p));
    if fixes || w.last().is_some_and(|l| l == "instead") { Talk::Instead } else { Talk::Next }
}

/// “and then open Gmail” → “open Gmail”
pub fn unlinked(said: &str) -> &str {
    let mut t = said.trim();
    loop {
        let before = t;
        for p in ["and ", "then ", "also ", "next ", "next, ", "then, ", "after that ", "after that, "] {
            if let Some(rest) = t.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| t[p.len()..].trim_start()).filter(|r| !r.is_empty()) {
                t = rest;
            }
        }
        if t == before {
            return t;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_the_next_part_starts() {
        for (t, want) in [
            ("open browser open my gmail send an email to sam@example.com", &["open browser", "open my gmail", "send an email to sam@example.com"][..]),
            ("open browser, open my gmail, and then send an email to sam@example.com", &["open browser", "open my gmail", "send an email to sam@example.com"]),
            ("open notepad. Then type hello, open the door and close it", &["open notepad", "type hello, open the door and close it"]),
            ("scroll down and click the first link", &["scroll down", "click the first link"]),
            ("search for how to open a jar", &["search for how to open a jar"]),
            ("search for open source games", &["search for open source games"]),
            ("type salt and pepper", &["type salt and pepper"]),
            ("ask chatgpt to write a poem and send it", &["ask chatgpt to write a poem and send it"]),
            ("cats and dogs", &["cats and dogs"]),
            ("", &[]),
            ("é , and İ open", &["é , and İ open"]),
        ] {
            assert_eq!(pieces(t), want, "{t}");
        }
    }

    #[test]
    fn reads_addresses() {
        for t in ["sam290@gmail.com", "Sam 290@gmail.com.", "sam 290 at gmail dot com", "sam290 @ gmail.com"] {
            assert_eq!(email_address(t).as_deref(), Some("sam290@gmail.com"), "{t}");
        }
        for t in ["sam", "sam john@example.com", "sam@gmail", "sam@@gmail.com", "sam@gmail.com saying hi", "a&b=c@x.com", "sam@x.com&su=hi", "", "@", "look at this dot"] {
            assert_eq!(email_address(t), None, "{t}");
        }
        assert_eq!(email_to("send an email to sam@example.com").as_deref(), Some("sam@example.com"));
        assert_eq!(email_to("Compose a new mail to sam at example dot com").as_deref(), Some("sam@example.com"));
        for t in ["send an email to sam@example.com saying hello", "send an email to my boss", "send an email", "send sam@example.com", "open sam@example.com"] {
            assert_eq!(email_to(t), None, "{t}");
        }
    }

    #[test]
    fn knows_when_there_is_more_to_come() {
        for t in ["search for", "Search for the", "open", "send an email to", "look in", "Find me a phone under", "type"] {
            assert!(unfinished(t), "{t}");
        }
        for t in ["search for cats", "log in", "turn it on please", "zoom in", "find me a good dentist nearby", "open notepad", ""] {
            assert!(!unfinished(t), "{t}");
        }
        for t in ["to London", "under 20,000", "Saying hello", "in Kerala"] {
            assert!(continues(t), "{t}");
        }
        for t in ["open my gmail", "and then open Chrome", "hello", "", "scroll down"] {
            assert!(!continues(t), "{t}");
        }
    }

    #[test]
    fn knows_what_talking_meanwhile_means() {
        for t in ["Stop", "stop please", "cancel that.", "Never mind", "no"] {
            assert_eq!(talk(t), Talk::Stop, "{t}");
        }
        for t in ["no, the blue one", "actually open Chrome", "I meant Gmail", "open Edge instead"] {
            assert_eq!(talk(t), Talk::Instead, "{t}");
        }
        for t in ["open my gmail", "and then send an email", "saying I'll be late", "notepad"] {
            assert_eq!(talk(t), Talk::Next, "{t}");
        }
        assert_eq!((unlinked("And then open Gmail"), unlinked("then"), unlinked("android")), ("open Gmail", "then", "android"));
    }
}
