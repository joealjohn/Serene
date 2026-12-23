//! People ask for the same thing in many ways. This turns the clear ones into
//! the few forms [`crate::command`] knows, and leaves the rest alone.

/// Said before the request, and means nothing for it.
const BEFORE: &[&str] = &[
    "hey serene", "serene", "hey", "hi", "hello", "yo", "um", "uh", "umm", "hmm", "okay", "ok", "so", "well", "now", "alright", "right", "just", "please", "kindly", "quickly", "can you", "could you", "would you", "will you",
    "can we", "could we", "can i", "could i", "i want you to", "i need you to", "i'd like you to", "i would like you to", "i want to", "i wanna", "i'd like to", "i would like to", "i need to", "i have to", "let's", "lets", "let us",
    "let me", "go ahead and", "go and", "try to", "help me to", "help me",
];
const AFTER: &[&str] = &[" please and thank you", " for me", " please", " thanks", " thank you", " right now", " real quick", " quickly", " if you can"];

/// Other words for the same action, at the start of a request.
const ACTIONS: &[(&str, &str)] = &[
    ("pop open", "open"), ("pull up", "open"), ("bring up", "open"), ("load up", "open"), ("close out of", "close"), ("close out", "close"), ("close down", "close"), ("jump to", "go to"), ("flip to", "go to"), ("bring me to", "go to"),
    ("bring me back to", "go to"), ("roll", "scroll"), ("snap", "take"), ("crank up", "turn up"), ("bring the volume", "turn volume"), ("put this on", "make"), ("put it on", "make"), ("silence my", "mute"), ("silence the", "mute"),
    ("hold the", "pause"), ("google me", "google"), ("search for me", "search for"), ("click where it says", "click"), ("click on where it says", "click"),
];

/// Say nothing about what is meant: “close this tab” is “close tab”.
const SMALL: &[&str] = &["the", "this", "that", "a", "an", "my", "it", "current", "here", "me", "one", "bit", "little", "some", "more", "please", "of", "again"];

/// What people say, without the small words, and the request it stands for.
const SAME: &[(&str, &[&str])] = &[
    ("page down", &["page down"]),
    ("page up", &["page up"]),
    ("go back", &["go back", "go back page", "back", "take back", "previous page", "go to previous page", "go back to previous page", "go to last page", "head back", "return to last page", "return to previous page", "go to page before"]),
    ("go forward", &["go forward", "forward", "go forward page"]),
    ("refresh", &["refresh", "refresh page", "refresh website", "refresh tab", "reload", "reload page", "reload website", "reload tab"]),
    ("new tab", &["new tab", "add tab", "add new tab", "make new tab", "start new tab"]),
    ("close tab", &["close tab", "shut tab", "exit tab", "get rid tab"]),
    ("next tab", &["next tab", "go to next tab", "move to next tab", "switch to next tab", "switch tab", "switch tabs", "change tab", "change tabs", "go to other tab"]),
    ("previous tab", &["previous tab", "go to previous tab", "switch to previous tab", "go back tab"]),
    ("reopen closed tab", &["reopen tab", "reopen closed tab", "reopen last tab", "bring back tab", "bring back closed tab", "bring back last tab", "bring back tab i closed", "reopen tab i closed", "open closed tab", "restore tab"]),
    ("minimize window", &["minimize", "minimise", "minimize window", "minimise window", "minimize app", "minimise app", "hide window", "get window out way", "put window away"]),
    ("maximize window", &["maximize", "maximise", "maximize window", "maximise window", "make window full size", "make window big as possible"]),
    ("close window", &["close window", "shut window", "exit window", "close app", "quit app", "exit app", "close program", "quit program", "exit program", "close application"]),
    ("show the desktop", &["show desktop", "go to desktop", "take to desktop", "minimize everything", "minimise everything", "minimize all windows", "minimise all windows", "hide all windows"]),
    ("take a screenshot", &["take screenshot", "take screen shot", "screenshot", "grab screenshot", "capture screen", "take picture screen"]),
    ("full screen", &["full screen", "fullscreen", "go full screen", "make full screen", "make fullscreen", "exit full screen", "leave full screen", "get out full screen"]),
    ("save", &["save", "save file", "save document", "save work", "save changes", "save what i have"]),
    ("copy", &["copy", "copy selection", "copy selected text"]),
    ("cut", &["cut", "cut out", "cut selection"]),
    ("paste", &["paste", "paste there"]),
    ("undo", &["undo", "undo last thing", "undo last change", "undo last step", "undo what you just did", "undo what you did", "undo what i did"]),
    ("redo", &["redo", "redo last thing"]),
    ("select all", &["select all", "select everything", "highlight all", "highlight everything", "select all text", "highlight all text"]),
    ("print", &["print", "print page", "print document"]),
    ("zoom in", &["zoom in", "make text bigger", "make text larger", "make bigger", "make larger", "make everything bigger"]),
    ("zoom out", &["zoom out", "make text smaller", "make smaller", "make everything smaller"]),
    ("bold the selection", &["bold", "make bold", "make text bold"]),
    ("italicize the selection", &["make italic", "make text italic"]),
    ("underline the selection", &["underline", "underline text"]),
    ("volume up", &["volume up", "turn up", "turn up volume", "turn volume up", "turn up sound", "turn sound up", "turn up music", "turn music up", "volume too low", "volume is too low", "too quiet", "it's too quiet", "i can't hear", "increase volume", "raise volume", "louder", "make louder", "make sound louder", "make music louder"]),
    ("volume down", &["volume down", "turn down", "turn down volume", "turn volume down", "turn down sound", "turn sound down", "turn down music", "turn music down", "volume is too high", "too loud", "it's too loud", "decrease volume", "reduce volume", "lower volume", "quieter", "make quieter", "make sound quieter"]),
    ("mute", &["mute", "unmute", "mute sound", "unmute sound", "mute volume", "mute audio", "mute computer", "mute pc", "sound off", "sound on", "turn sound off", "turn off sound", "turn sound on", "turn on sound", "turn sound back on"]),
    ("play or pause", &["pause", "play", "pause music", "pause song", "pause video", "play music", "stop music", "stop song", "stop playing", "start music", "start playing music", "resume", "resume music", "resume song", "resume video", "continue music", "continue playing"]),
    ("next song", &["next song", "next track", "skip song", "skip track", "play next song", "play next", "play next track", "go to next song", "skip to next song", "skip to next track"]),
    ("previous song", &["previous song", "previous track", "last song", "play previous song", "go back song", "go to previous song"]),
];

/// Apps and folders nearly everybody has. Only “open” works for other names.
const APPS: &[&str] = &[
    "chrome", "google chrome", "edge", "microsoft edge", "firefox", "brave", "opera", "browser", "calculator", "notepad", "paint", "word", "excel", "powerpoint", "outlook", "spotify", "whatsapp", "telegram", "discord", "slack", "teams", "zoom",
    "settings", "file explorer", "files", "downloads", "documents", "pictures", "music", "videos", "camera", "photos", "calendar", "clock", "terminal", "task manager", "control panel", "visual studio code", "vs code", "steam", "microsoft store",
];
/// “open the second one” needs somebody to look at the screen first.
const POINTS: &[&str] = &["first", "second", "third", "fourth", "fifth", "this", "that", "these", "those", "it", "one", "result", "results", "everything"];
/// “write a letter to Sam” asks for new words. “write hello” doesn't.
const MADE: &[&str] = &["a", "an", "the", "me", "my", "to", "back", "about", "some", "this", "that", "it", "something", "another", "down", "in", "him", "her", "them"];
const KINDS: &[&str] = &["letter", "email", "mail", "poem", "story", "essay", "message", "report", "summary", "paragraph", "list", "joke", "reply", "note", "post", "caption", "code", "song", "speech", "about", "article", "review"];

fn cut<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let rest = text.get(start.len()..)?;
    (text[..start.len()].eq_ignore_ascii_case(start) && rest.starts_with([' ', ','])).then(|| rest.trim_start_matches([' ', ',']))
}

fn cut_end<'a>(text: &'a str, end: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(end.len())?;
    (text.get(at..)?.eq_ignore_ascii_case(end) && at > 0).then(|| text[..at].trim_end_matches([' ', ',']))
}

fn words(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Needs the screen, or somebody to say what “it” is.
pub fn points_at_something(name: &str) -> bool {
    words(name).iter().any(|w| POINTS.contains(&w.as_str()))
}

fn common(name: &str) -> Option<String> {
    let w = words(name);
    let w: Vec<&str> = w.iter().map(String::as_str).filter(|w| !["the", "my", "app", "folder", "website"].contains(w)).collect();
    let n = w.join(" ");
    (APPS.contains(&n.as_str()) || crate::site::known(&n).is_some()).then_some(n)
}

/// “go down a bit”, “take me back to the top”
fn moving(text: &str) -> Option<String> {
    const ALSO: &[&str] = &[
        "scroll", "scrolling", "go", "move", "keep", "take", "back", "down", "up", "to", "top", "bottom", "end", "a", "bit", "little", "lot", "the", "of", "page", "some", "more", "again", "further", "very", "this", "all", "way", "slightly", "me",
        "screen", "website", "on", "just", "much", "far", "lower", "higher", "down", "bit",
    ];
    let w = words(text);
    let has = |any: &[&str]| w.iter().any(|w| any.contains(&w.as_str()));
    if w.is_empty() || !w.iter().all(|w| ALSO.contains(&w.as_str())) || !has(&["scroll", "scrolling", "go", "move", "back", "take", "further", "lower", "higher", "down", "up"]) {
        return None;
    }
    let up = has(&["up", "higher"]);
    // “scroll more” goes on down, as most pages do.
    let down = has(&["down", "lower"]) || (!up && has(&["scroll", "scrolling"]) && !has(&["top", "bottom", "end", "back"]));
    let edge = has(&["all"]) && has(&["way"]);
    if has(&["top"]) || (up && edge) {
        return (!down && !has(&["bottom"])).then(|| "scroll to the top".into());
    }
    if has(&["bottom", "end"]) || (down && edge) {
        return (!up).then(|| "scroll to the bottom".into());
    }
    if down == up || has(&["back", "take"]) {
        return None;
    }
    let way = if down { "down" } else { "up" };
    Some(match () {
        _ if has(&["bit", "little", "slightly"]) => format!("scroll {way} a bit"),
        _ if has(&["lot", "much", "far", "way"]) => format!("scroll {way} a lot"),
        _ => format!("scroll {way}"),
    })
}

/// The same request in the words Serene knows. Text to type stays as it was.
pub fn say(request: &str) -> String {
    let mut t = request.trim();
    loop {
        let before = t;
        for p in BEFORE {
            if let Some(rest) = cut(t, p).filter(|r| !r.is_empty()) {
                t = rest;
            }
        }
        if t == before {
            break;
        }
    }
    let opened = ["opened ", "opens ", "opening "].iter().find_map(|p| cut(t, p.trim_end()));
    let changed = opened.map(|rest| format!("open {rest}"));
    let t = changed.as_deref().unwrap_or(t);

    let other = ACTIONS.iter().find_map(|(p, means)| cut(t, p).filter(|r| !r.is_empty()).map(|rest| format!("{means} {rest}")));
    let t = other.as_deref().unwrap_or(t);

    for p in ["type in", "type out", "write down", "write out", "write"] {
        if let Some(rest) = cut(t, p) {
            let w = words(rest);
            let first = w.first().map_or("", String::as_str);
            let literal = !MADE.contains(&first) && !w.iter().any(|w| KINDS.contains(&w.as_str()));
            return if literal && !w.is_empty() { format!("type {rest}") } else { t.to_string() };
        }
    }
    // Exactly as it was written, spaces and all.
    if ["type", "label"].iter().any(|p| cut(t, p).is_some()) {
        return t.to_string();
    }

    let mut t = t.trim_end_matches(['.', '!', '?', ',']).trim_end();
    while let Some(rest) = AFTER.iter().find_map(|a| cut_end(t, a)) {
        t = rest;
    }
    let w = words(t);
    if ["take that back", "take it back"].contains(&w.join(" ").as_str()) {
        return "undo".into();
    }
    let bare = w.iter().map(String::as_str).filter(|w| !SMALL.contains(w)).collect::<Vec<_>>().join(" ");
    if let Some((known, _)) = SAME.iter().find(|(_, all)| all.contains(&bare.as_str())) {
        return known.to_string();
    }
    if let Some(m) = moving(t) {
        return m;
    }
    reword(t).unwrap_or_else(|| t.to_string())
}

fn reword(t: &str) -> Option<String> {
    let after = |any: &[&str]| any.iter().find_map(|p| cut(t, p)).filter(|r| !r.is_empty());
    let lower = t.to_lowercase();
    if lower.starts_with("open ") {
        let browser = cut_end(t, " browser").filter(|r| words(r).last().is_some_and(|w| APPS.contains(&w.as_str())));
        return browser.or_else(|| cut_end(t, " now")).map(str::to_string);
    }
    // Just the name of something: “YouTube”, “Chrome please”.
    if let Some(name) = common(t) {
        return Some(format!("open {name}"));
    }
    if let Some(name) = cut(t, "put").and_then(|r| cut_end(r, " on")).or_else(|| ["get", "i need", "i want"].iter().find_map(|p| cut(t, p)).and_then(|r| cut_end(r, " open"))).and_then(common) {
        return Some(format!("open {name}"));
    }
    const TABS: &[&str] = &["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"];
    if let Some(n) = after(&["go to", "switch to", "move to", "show me", "open"]).and_then(|r| cut_end(r, " tab")) {
        let w = words(n);
        if let [.., nth] = &w[..] {
            if let Some(i) = TABS.iter().position(|t| t == nth).filter(|_| w.len() <= 2) {
                return Some(format!("switch to tab {}", i + 1));
            }
        }
    }
    if let Some(n) = after(&["bring up", "pull up", "load up", "fire up", "boot up", "start up", "run"]) {
        return (words(n).len() <= 4 && !points_at_something(n)).then(|| format!("open {n}"));
    }
    if let Some(rest) = after(&["tell me the weather", "check the weather", "show me the weather", "what's the weather", "whats the weather", "what is the weather", "how's the weather", "how is the weather"]) {
        return Some(format!("search weather {}", rest.trim_start_matches("like ")));
    }
    if ["will it rain", "is it going to rain", "will it snow"].iter().any(|p| lower.starts_with(p)) {
        return Some(format!("search {t}"));
    }
    // Where something is, or pressing it, when it's clearly a button.
    const BUTTONS: &[&str] = &[" button", " icon", " link", " checkbox", " option", " menu", " tab"];
    if let Some(n) = after(&["show me where", "tell me where", "where can i find", "where do i find"]) {
        let n = cut_end(n, " is").unwrap_or(n);
        return BUTTONS.iter().any(|b| n.to_lowercase().ends_with(b)).then(|| format!("point to {}", cut_end(n, " icon").unwrap_or(n)));
    }
    if let Some(n) = after(&["hit", "push", "press on", "press", "tap on", "tap", "select", "choose"]) {
        if BUTTONS.iter().any(|b| n.to_lowercase().ends_with(b)) && !points_at_something(n) {
            return Some(format!("click {}", cut_end(n, " icon").unwrap_or(n)));
        }
        if lower.starts_with("tap ") && !points_at_something(n) {
            return Some(format!("click {n}"));
        }
        return (lower.starts_with("hit ") || lower.starts_with("push ")).then(|| format!("press {n}"));
    }
    // Some sites and apps are asked for without “open”.
    if let Some(n) = after(&["i'm going to need", "check", "show me", "show", "get me", "get", "i need", "i want", "give me", "see", "take me to", "go to", "go on to", "go on", "go into", "navigate to", "switch to"]) {
        if let Some(name) = common(n) {
            let travels = ["take", "go", "navigate"].iter().any(|p| lower.starts_with(p));
            return Some(if travels && crate::site::known(&name).is_some() { format!("go to {name}") } else { format!("open {name}") });
        }
    }
    if let Some(q) = after(&["i'm looking for", "i am looking for"]) {
        return (["a", "an", "some", "cheap", "good", "the best", "new"].iter().any(|a| cut(q, a).is_some())).then(|| format!("search for {q}"));
    }
    if let Some(q) = after(&["show me", "i want"]) {
        // “show me cats on youtube”, “I want chatgpt to…”
        if [" on ", " in "].iter().any(|p| lower.rfind(p).is_some_and(|i| crate::site::searchable(&t[i + p.len()..]).is_some())) {
            return Some(format!("find {q}"));
        }
        return crate::site::leading(q).is_some_and(|(s, r)| s.chat() && r.starts_with(" to ")).then(|| format!("use {q}"));
    }
    let online = [" online", " on the internet", " on the web", " on google"].iter().find_map(|e| cut_end(t, e));
    let look = ["search the internet for", "search the web for", "search online for", "search on google for", "search in google for", "look online for", "do a google search for", "do a search for", "do a web search for", "google search for", "google for"];
    if let Some(q) = after(&look) {
        return Some(format!("search for {q}"));
    }
    if let Some(q) = online.and_then(|o| ["look for", "look up", "find me", "find", "search for", "search"].iter().find_map(|p| cut(o, p))) {
        return Some(format!("search for {q}"));
    }
    // “find me a good dentist” is out in the world. “find me the file” is here.
    if let Some(q) = after(&["find me"]) {
        let somewhere = [" on ", " in this", " in my", " file", " email"].iter().any(|p| lower.contains(p));
        return (["a", "an", "some"].iter().any(|a| cut(q, a).is_some()) && !somewhere).then(|| format!("search for {q}"));
    }
    None
}

/// “chrome and notepad” → both, when both are well known.
pub fn several(names: &str) -> Option<Vec<String>> {
    let lower = names.to_lowercase().replace(" and ", ",");
    let all: Option<Vec<String>> = lower.split(',').map(str::trim).filter(|n| !n.is_empty()).map(common).collect();
    all.filter(|a| (2..=5).contains(&a.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, whole_command};

    #[test]
    fn the_same_thing_in_other_words() {
        for (said, means) in [
            ("um can you open Chrome for me please", "open Chrome"),
            ("take me back to the top", "scroll to the top"),
            ("go down a little bit", "scroll down a bit"),
            ("scroll more", "scroll down"),
            ("could you minimise this window", "minimize window"),
            ("make it louder", "volume up"),
            ("go to the second tab", "switch to tab 2"),
            ("find me a good dentist nearby", "search for a good dentist nearby"),
            ("hit the save button", "click the save button"),
            ("write hello world", "type hello world"),
        ] {
            assert_eq!(say(said), means, "{said}");
            assert!(parse(said).is_some(), "{said}");
        }
    }

    #[test]
    fn leaves_the_rest_to_the_ai() {
        for t in [
            "write a poem about the sea", "write back to sam", "close it", "stop the download", "pause the download", "copy the first paragraph", "save it as report", "open the second video", "delete this file", "find me the file", "i want to learn about volcanoes",
            "turn it off", "open spotify and play some music", "send the email",
        ] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn typed_text_stays_exact() {
        assert_eq!(say("type  please, now thanks. "), "type  please, now thanks.");
        assert_eq!(say("please type go back please"), "type go back please");
    }

    #[test]
    fn closing_waits_for_the_whole_sentence() {
        assert!(!whole_command("close this window") && !whole_command("save this") && !whole_command("youtube"));
        assert!(whole_command("go down") && whole_command("make it louder"));
        for odd in ["", " ", "é", "please", "İ now", "um", "open", "put on", "to", "ı’m"] {
            let _ = (say(odd), parse(odd));
        }
    }
}
