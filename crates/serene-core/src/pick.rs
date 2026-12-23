//! Which thing on the screen somebody means.
use crate::assist::{Item, View};
use crate::command::slip;

/// Words that say nothing about which item is meant.
const EMPTY: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "so", "to", "of", "in", "on", "at", "by", "as", "is", "it", "its", "be", "am", "are", "was", "do", "does", "did", "i", "me", "my", "we", "us", "you", "your", "he", "she", "they", "for", "with",
    "from", "into", "up", "out", "if", "no", "not", "can", "could", "would", "will", "please", "this", "that", "these", "those", "here", "there", "what", "how", "when", "where", "who", "which", "why", "want", "need", "have", "has", "get",
    "let", "see", "show", "open", "click", "press", "hit", "tap", "push", "switch", "close", "go", "new", "now", "then", "tab", "tabs", "button", "link", "page", "window", "app", "about", "just", "some", "any", "all", "more",
];
/// What somebody does, or words half the page has. In “search for shoes” the
/// button called Search isn't what they named.
const DOING: &[&str] = &["search", "find", "look", "type", "write", "chat", "ask", "google", "web", "browser", "website", "site", "play", "make", "add", "tell", "give", "take", "start", "use", "video", "videos", "channel", "song", "music", "menu", "account"];

fn words(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn telling(t: &str) -> Vec<String> {
    words(t).into_iter().filter(|w| !EMPTY.contains(&w.as_str())).collect()
}

/// “video” and “videos” are the same. “chat” and “chatgpt” aren't.
fn alike(a: &str, b: &str) -> bool {
    let (n, m) = (a.chars().count(), b.chars().count());
    a == b || (n.min(m) >= 4 && (slip(a, b) || (n.abs_diff(m) <= 2 && (a.starts_with(b) || b.starts_with(a)))))
}

/// Is this item one the person named, at least in part?
pub fn shares_a_word(request: &str, name: &str) -> bool {
    let (said, item) = (telling(request), telling(name));
    let whole = !item.is_empty() && said.len() <= 3 && item.iter().all(|i| said.iter().any(|s| alike(s, i)));
    let short = whole || said.len() <= 1;
    item.iter().any(|i| (short || !DOING.contains(&i.as_str())) && said.iter().any(|s| alike(s, i)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Video,
    Result,
    /// Files, emails and other rows.
    Row,
    Any,
}

/// “open the second video” → the second, a video. `None` in the first place means the last.
pub fn numbered(request: &str) -> Option<(Option<usize>, Sort)> {
    const ORDER: &[&[&str]] = &[
        &["first", "1st", "top"], &["second", "2nd"], &["third", "3rd"], &["fourth", "4th"], &["fifth", "5th"],
        &["sixth", "6th"], &["seventh", "7th"], &["eighth", "8th"], &["ninth", "9th"], &["tenth", "10th"],
    ];
    let skip = ["the", "on", "up", "me", "to", "please", "can", "could", "you", "here", "there", "search", "youtube", "google", "now", "in", "list", "page", "this", "that", "very", "for", "and", "from"];
    let w: Vec<String> = words(request).into_iter().filter(|w| !skip.contains(&w.as_str())).collect();
    let [verb, order, what] = &w[..] else { return None };
    if !["open", "click", "play", "watch", "choose", "select", "press", "pick", "go", "start", "show", "read", "visit"].contains(&verb.as_str()) {
        return None;
    }
    let n = if ["last", "bottom"].contains(&order.as_str()) { None } else { Some(ORDER.iter().position(|o| o.contains(&order.as_str()))?) };
    let sort = match what.as_str() {
        "video" | "videos" | "clip" => Sort::Video,
        "result" | "results" | "website" | "site" | "article" => Sort::Result,
        "email" | "mail" | "file" | "folder" | "message" | "row" | "song" => Sort::Row,
        "one" | "link" | "item" | "thing" | "post" | "story" | "product" => Sort::Any,
        _ => return None,
    };
    Some((n, sort))
}

/// “type cats in the search box” → “cats”, “search”
pub fn into_box(request: &str) -> Option<(String, String)> {
    let r = request.trim().trim_end_matches('.');
    let lower = r.to_ascii_lowercase();
    let verb = ["type ", "write ", "put ", "enter "].iter().find(|v| lower.starts_with(**v))?;
    let (at, n) = [" into the ", " in the ", " into ", " in "].iter().filter_map(|p| lower.rfind(p).map(|i| (i, p.len()))).max_by_key(|(i, n)| (*i, *n))?;
    let place = [" box", " bar", " field"].iter().find_map(|e| lower[at + n..].strip_suffix(e))?;
    let text = r.get(verb.len()..at)?.trim().trim_matches(['"', '“', '”']);
    // “the box” without a name could be any.
    (!text.is_empty() && place.split_whitespace().count() <= 3).then(|| (text.to_string(), place.trim().to_string()))
}

/// The one box with that name, or `None`.
pub fn the_box<'a>(view: &'a View, name: &str) -> Option<&'a Item> {
    let on = name.contains("address") || name == "url";
    let fit: Vec<&Item> = view.items.iter().filter(|i| i.kind == "text box" && (on || view.on_page(i))).filter(|i| telling(name).iter().all(|n| words(&i.found.name).iter().any(|w| alike(n, w)))).collect();
    if let [one] = fit[..] { Some(one) } else { None }
}

/// “12 minutes, 5 seconds”, as video links say it.
fn has_length(name: &str) -> bool {
    let w = words(name);
    w.windows(2).any(|p| p[0].parse::<u32>().is_ok() && ["second", "seconds", "minute", "minutes", "hour", "hours"].contains(&p[1].as_str()) && !name.to_lowercase().contains(&format!("{} {} ago", p[0], p[1])))
}

/// The things somebody could be counting, in reading order.
fn listed(view: &View, sort: Sort) -> Vec<&Item> {
    let here = |i: &&Item| view.on_page(i) && i.found.rect.w >= 40 && i.found.rect.h >= 10;
    let links: Vec<&Item> = view.items.iter().filter(|i| i.kind == "link").filter(here).collect();
    let rows: Vec<&Item> = view.items.iter().filter(|i| i.kind == "item").filter(here).collect();
    let videos: Vec<&Item> = links.iter().copied().filter(|i| has_length(&i.found.name)).collect();
    // Search engines put the address in the name of every result.
    let results: Vec<&Item> = links.iter().copied().filter(|i| i.found.name.contains('›') || i.found.name.contains("https://")).collect();
    let mut all = match sort {
        Sort::Video => videos,
        Sort::Result if !results.is_empty() => results,
        Sort::Any if !results.is_empty() => results,
        Sort::Any if !videos.is_empty() => videos,
        Sort::Row => rows,
        // The main column is the one with the most to read.
        _ => {
            let long = |i: &&Item| i.found.name.chars().count() >= 15 && i.found.rect.w >= 100;
            let column = |x: i32| links.iter().copied().filter(long).filter(|i| (i.found.rect.x - x).abs() <= 8).collect::<Vec<_>>();
            let best = links.iter().map(|i| column(i.found.rect.x)).max_by_key(|c| c.iter().map(|i| i.found.name.chars().count()).sum::<usize>()).unwrap_or_default();
            // Two links aren't a list.
            if best.len() >= 3 { best } else { vec![] }
        }
    };
    all.sort_by_key(|i| (i.found.rect.y, i.found.rect.x));
    // Things side by side are rarely lined up to the pixel.
    let mut out: Vec<&Item> = vec![];
    while !all.is_empty() {
        let top = all[0].found.rect.y;
        let (mut row, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|i| i.found.rect.y - top <= 12);
        row.sort_by_key(|i| i.found.rect.x);
        out.extend(row);
        all = rest;
    }
    // A picture and its title often lead to the same place.
    let start = |i: &Item| i.found.name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).take(24).collect::<String>();
    let mut seen: Vec<String> = vec![];
    out.retain(|i| {
        let s = start(i);
        let fresh = !seen.contains(&s);
        seen.push(s);
        fresh
    });
    out
}

/// `None` if there's no list, or it's too short.
pub fn nth(view: &View, n: Option<usize>, sort: Sort) -> Option<&Item> {
    let all = listed(view, sort);
    match n {
        Some(n) => all.get(n).copied(),
        None => all.last().copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::{Found, Rect};

    #[test]
    fn a_stray_word_names_nothing() {
        let s = shares_a_word;
        // All of these were clicked by mistake before.
        assert!(!s("go to my videos", "Skip to content"));
        assert!(!s("open chatgpt and ask about cats", "Unpin chat"));
        assert!(!s("open chatgpt and ask about cats", "Chat actions"));
        assert!(!s("search how to become a better human", "Search"));
        assert!(!s("search how to become a better human", "Tab search"));
        assert!(!s("find a recipe for soup", "Create an image"));
        assert!(!s("subscribe to this channel", "Go to channel Sunset Sounds"));
        assert!(s("go to my channel", "Your channel"));
        assert!(s("open the account menu", "Account menu"));
        assert!(s("hit the search button", "Search"));
        assert!(s("go to my library", "Library"));
        assert!(s("open the minecraft chat", "Build Minecraft Plugin Website"));
        assert!(s("show my downloads", "Download"));
        assert!(s("let me see what omar wrote", "Omar Haddad, see you at 3"));
    }

    #[test]
    fn hears_which_one() {
        for (t, want) in [
            ("open the second video", Some((Some(1), Sort::Video))),
            ("play the first video please", Some((Some(0), Sort::Video))),
            ("click on the top result", Some((Some(0), Sort::Result))),
            ("open the last one", Some((None, Sort::Any))),
            ("open the third email", Some((Some(2), Sort::Row))),
            ("copy the first paragraph", None),
            ("open the second video and like it", None),
            ("open first aid", None),
        ] {
            assert_eq!(numbered(t), want, "{t}");
        }
    }

    #[test]
    fn knows_the_words_from_the_box() {
        let b = |t: &str| into_box(t).map(|(a, b)| format!("{a}|{b}"));
        assert_eq!(b("type thunder in the search box").as_deref(), Some("thunder|search"));
        assert_eq!(b("Type Made in Japan into the message box").as_deref(), Some("Made in Japan|message"));
        for t in ["type made in japan", "type hello", "type I left it in the car", "open the search box", "type in the search box"] {
            assert_eq!(b(t), None, "{t}");
        }
    }

    fn item(kind: &'static str, name: &str, x: i32, y: i32) -> Item {
        Item { kind, found: Found { name: name.into(), rect: Rect { x, y, w: 300, h: 30 }, ..Default::default() } }
    }

    #[test]
    fn counts_what_is_on_the_page() {
        let view = View {
            page: Some(Rect { x: 0, y: 80, w: 1500, h: 900 }),
            items: vec![
                item("link", "A bookmark that lasts 5 minutes", 10, 50),
                item("link", "Home", 10, 100),
                item("link", "Cats being cats 3 minutes, 2 seconds", 700, 205),
                item("link", "Dogs being dogs 10 minutes, 1 second", 300, 200),
                item("link", "Dogs being dogs by Pets 10 minutes, 1 second", 300, 400),
                item("link", "News from 5 minutes ago", 300, 420),
                item("link", "Birds being birds 1 hour, 4 minutes", 300, 600),
            ],
            ..Default::default()
        };
        let get = |n| nth(&view, n, Sort::Video).map(|i| &i.found.name[..4]);
        assert_eq!((get(Some(0)), get(Some(1)), get(None), get(Some(9))), (Some("Dogs"), Some("Cats"), Some("Bird"), None));
        let web = View { items: vec![item("link", "Images", 0, 100), item("link", "Soup BBC https://bbc.com › food", 0, 200), item("link", "Stew Good https://good.com › stew", 0, 300)], ..Default::default() };
        assert!(nth(&web, Some(1), Sort::Result).unwrap().found.name.starts_with("Stew"));
        assert!(nth(&web, Some(0), Sort::Video).is_none() && nth(&web, Some(0), Sort::Row).is_none());
    }
}
