//! Websites you can open by name.

const KNOWN: &[(&str, &str)] = &[
    ("youtube", "www.youtube.com"), ("gmail", "mail.google.com"), ("google", "www.google.com"), ("google maps", "maps.google.com"), ("google drive", "drive.google.com"),
    ("google docs", "docs.google.com"), ("google calendar", "calendar.google.com"), ("google photos", "photos.google.com"), ("google translate", "translate.google.com"),
    ("facebook", "www.facebook.com"), ("instagram", "www.instagram.com"), ("whatsapp", "web.whatsapp.com"), ("whatsapp web", "web.whatsapp.com"), ("twitter", "x.com"),
    ("reddit", "www.reddit.com"), ("github", "github.com"), ("netflix", "www.netflix.com"), ("amazon", "www.amazon.com"), ("wikipedia", "www.wikipedia.org"),
    ("linkedin", "www.linkedin.com"), ("chatgpt", "chatgpt.com"), ("claude", "claude.ai"), ("spotify", "open.spotify.com"), ("twitch", "www.twitch.tv"),
    ("pinterest", "www.pinterest.com"), ("outlook", "outlook.live.com"), ("yahoo", "www.yahoo.com"), ("bing", "www.bing.com"),
];
/// Endings that can't be mistaken for a file, like “notes.txt”.
const ENDINGS: &[&str] = &["com", "org", "net", "io", "co", "uk", "in", "edu", "gov", "dev", "ai", "app", "tv", "me", "de", "fr", "eu", "us", "ca", "au"];

/// Sites that can be searched straight from their address: what people say, how
/// it's written, and the address the words go after.
const SEARCHABLE: &[(&str, &str, &str)] = &[
    ("chatgpt", "ChatGPT", "https://chatgpt.com/?q="),
    ("claude", "Claude", "https://claude.ai/new?q="),
    ("youtube", "YouTube", "https://www.youtube.com/results?search_query="),
    ("google maps", "Google Maps", "https://www.google.com/maps/search/?api=1&query="),
    ("amazon", "Amazon", "https://www.amazon.com/s?k="),
    ("wikipedia", "Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
    ("reddit", "Reddit", "https://www.reddit.com/search/?q="),
    ("github", "GitHub", "https://github.com/search?q="),
    ("gmail", "Gmail", "https://mail.google.com/mail/u/0/#search/"),
    ("pinterest", "Pinterest", "https://www.pinterest.com/search/pins/?q="),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    said: &'static str,
    pub name: &'static str,
    address: &'static str,
}

impl Site {
    /// An assistant you ask, rather than a list you search.
    pub fn chat(&self) -> bool {
        ["chatgpt", "claude"].contains(&self.said)
    }

    /// Is this address, as a browser shows it, on this site?
    pub fn has(&self, address: &str) -> bool {
        let bare = |a: &str| a.trim_start_matches("https://").trim_start_matches("www.").to_lowercase();
        let home = match self.said {
            "google maps" => "google.com/maps".to_string(),
            _ => bare(self.address).split('/').next().unwrap_or("").to_string(),
        };
        let a = bare(address);
        a.strip_prefix(&home).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
    }

    /// Every character that could mean something else in an address is written as a code.
    pub fn search(&self, query: &str) -> String {
        let mut a = self.address.to_string();
        for b in query.bytes() {
            if b.is_ascii_alphanumeric() { a.push(b as char) } else { a += &format!("%{b:02X}") }
        }
        a
    }
}

fn sites() -> impl Iterator<Item = Site> {
    SEARCHABLE.iter().map(|&(said, name, address)| Site { said, name, address })
}

/// The site in front, when a search there makes more sense than one on the web.
pub fn here(address: &str) -> Option<Site> {
    sites().find(|s| !s.chat() && s.said != "gmail" && s.has(address))
}

/// “google cats” and “search the web for cats” say where to look.
pub fn says_where(request: &str) -> bool {
    let r = request.to_lowercase();
    r.split(|c: char| !c.is_alphanumeric()).any(|w| ["google", "web", "internet", "online", "bing"].contains(&w))
}

pub fn searchable(name: &str) -> Option<Site> {
    let n = hear(name.trim()).to_lowercase();
    let n = n.strip_prefix("the ").or(n.strip_prefix("my ")).unwrap_or(&n);
    let n = n.strip_suffix(" website").or(n.strip_suffix(" app")).unwrap_or(n);
    sites().find(|s| s.said == n)
}

/// “youtube and search cats” → YouTube, “ and search cats”
pub fn leading(text: &str) -> Option<(Site, &str)> {
    let text = ["the ", "my "].iter().find_map(|p| text.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &text[p.len()..])).unwrap_or(text);
    sites().find_map(|s| {
        let (head, rest) = (text.get(..s.said.len())?, &text[s.said.len()..]);
        (head.eq_ignore_ascii_case(s.said) && (rest.is_empty() || rest.starts_with([' ', ',']))).then_some((s, rest))
    })
}

/// The site somebody wants to use: “…on youtube”, “ask chatgpt…”. Not one
/// they only talk about, like “is chatgpt down”.
pub fn meant(request: &str) -> Option<Site> {
    let r = hear(request).to_lowercase();
    let r = r.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !["the", "my"].contains(w)).collect::<Vec<_>>().join(" ");
    let r = format!(" {r} ");
    sites().find(|s| ["open", "on", "in", "ask", "use", "using", "to", "launch", "visit"].iter().any(|w| r.contains(&format!(" {w} {} ", s.said))))
}

/// Speech recognition rarely knows “ChatGPT”. It writes “chat GBT” or “Charge HPT”.
pub fn hear(text: &str) -> String {
    const CHAT: &[&str] = &["chat", "chats", "charge", "chart", "chad", "chap", "char", "chatty", "jack", "check", "shot", "chet", "cheat", "child"];
    const GPT: &[&str] = &["gpt", "hpt", "gbt", "jpt", "gtp", "gpd", "dpt", "gpti", "gpts"];
    let bare = |w: &str| w.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let w: Vec<&str> = text.split(' ').collect();
    let (mut out, mut i): (Vec<String>, usize) = (vec![], 0);
    while i < w.len() {
        let first = bare(w[i]);
        let joined = CHAT.iter().any(|c| first.strip_prefix(c).is_some_and(|g| GPT.contains(&g)));
        // “chat GPT” is two words and “chat G P T” is four.
        let used = if joined {
            1
        } else if !CHAT.contains(&first.as_str()) || !w[i].ends_with(char::is_alphanumeric) {
            0
        } else if w.get(i + 1).is_some_and(|g| GPT.contains(&bare(g).as_str())) {
            2
        } else if w.len() > i + 3 && GPT.contains(&w[i + 1..i + 4].iter().map(|g| bare(g)).collect::<String>().as_str()) {
            4
        } else {
            0
        };
        if used == 0 {
            out.push(w[i].into());
            i += 1;
            continue;
        }
        let (start, end) = (w[i], w[i + used - 1]);
        let before = &start[..start.find(char::is_alphanumeric).unwrap_or(0)];
        let after = &end[end.rfind(char::is_alphanumeric).map_or(0, |n| n + 1)..];
        out.push(format!("{before}ChatGPT{after}"));
        i += used;
    }
    out.join(" ")
}

/// What people call the websites that open by name.
pub fn all_known() -> impl Iterator<Item = String> {
    KNOWN.iter().map(|(n, _)| known_name(n))
}

pub fn known(name: &str) -> Option<String> {
    let n = hear(name.trim()).to_lowercase();
    KNOWN.iter().find(|(k, _)| *k == n).map(|(_, a)| format!("https://{a}"))
}

/// “open another notepad” or “a new Gmail tab”: nothing that's open counts.
pub fn wants_new(request: &str) -> bool {
    let w: Vec<String> = request.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    let after = |i: usize, list: &[&str]| w.iter().skip(i + 1).take(4).any(|x| list.contains(&x.as_str()));
    let opening = |i: usize| w[i.saturating_sub(2)..i].iter().any(|x| ["open", "launch", "start"].contains(&x.as_str()));
    (0..w.len()).any(|i| match w[i].as_str() {
        "another" | "separate" | "second" | "fresh" | "extra" => after(i, &["tab", "window", "copy"]) || opening(i),
        "new" => after(i, &["tab", "tabs", "window", "copy", "instance"]) || opening(i),
        _ => false,
    })
}

/// “the Gmail tab” → “gmail”
pub fn bare_name(name: &str) -> String {
    let n = hear(name.trim().trim_end_matches(['.', '!', '?'])).to_lowercase();
    let n = ["the ", "my "].iter().find_map(|p| n.strip_prefix(p)).unwrap_or(&n);
    [" tab", " window", " website", " app"].iter().find_map(|e| n.strip_suffix(e)).unwrap_or(n).trim().to_string()
}

/// How a site is written: “youtube” → “YouTube”
pub fn known_name(name: &str) -> String {
    if let Some(s) = sites().find(|s| s.said == name) {
        return s.name.into();
    }
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The front page of a site, so any tab of that site will do.
pub fn is_home(address: &str) -> bool {
    address.strip_prefix("https://").is_some_and(|a| !a.trim_end_matches('/').contains(['/', '?', '#']))
}

/// The parts of a window's title: “(3) Cats - YouTube” → “Cats”, “YouTube”.
pub fn parts_of_case(title: &str) -> Vec<String> {
    let mut t = title.to_string();
    for mark in [" | ", " – ", " — ", " / ", " · ", " • "] {
        t = t.replace(mark, " - ");
    }
    // The number of new messages comes first.
    let count = |p: &str| p.strip_prefix('(').and_then(|r| r.split_once(')')).filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit() || c == '+')).map(|(_, r)| r.trim().to_string());
    t.split(" - ").map(|p| p.trim().trim_start_matches(['*', '●']).trim()).map(|p| count(p).unwrap_or_else(|| p.to_string())).filter(|p| !p.is_empty()).collect()
}

pub fn parts_of(title: &str) -> Vec<String> {
    parts_of_case(title).iter().map(|p| p.to_lowercase()).collect()
}

fn host(address: &str) -> &str {
    let a = address.split_once("://").map_or(address, |(_, a)| a);
    let a = a.split(['/', '?', '#']).next().unwrap_or("");
    a.strip_prefix("www.").unwrap_or(a)
}

/// “amazon.in” → “amazon”, but nothing for “mail.google.com”.
fn brand(host: &str) -> Option<&str> {
    let (name, end) = host.split_once('.')?;
    let ends: Vec<&str> = end.split('.').collect();
    (!name.is_empty() && ends.len() < 3 && ends.iter().all(|e| ENDINGS.contains(e))).then_some(name)
}

/// Could a tab with this name be that site? A hint only: anybody can name a page.
pub fn titled(address: &str, title: &str) -> bool {
    let h = host(address);
    let mut names: Vec<String> = KNOWN.iter().filter(|(_, a)| host(a) == h).map(|(n, _)| n.replace(' ', "")).collect();
    if names.is_empty() || brand(h).is_some() {
        names.extend([h.to_string(), h.split('.').next().unwrap_or(h).to_string()]);
    }
    // “Amazon.in” is Amazon too.
    let fits = |p: &str, n: &str| p.strip_prefix(n).is_some_and(|e| e.is_empty() || e.strip_prefix('.').is_some_and(|e| e.split('.').all(|e| ENDINGS.contains(&e))));
    parts_of(title).iter().map(|p| p.replace(' ', "")).any(|p| names.iter().any(|n| fits(&p, n)))
}

/// Is the page a browser shows on the site with this address?
pub fn shows(address: &str, shown: &str) -> bool {
    let shown = shown.trim().to_lowercase();
    let (want, here) = (host(address), host(&shown));
    let rest = shown.split_once("://").map_or(&shown[..], |(_, a)| a).split_once('/').map_or("", |(_, r)| r);
    match want {
        "maps.google.com" => here == want || (brand(here) == Some("google") && (rest == "maps" || rest.starts_with("maps/") || rest.starts_with("maps?"))),
        // A page of search results isn't what “open Google” means.
        "google.com" => brand(here) == Some("google") && rest.split(['?', '#']).next() == Some(""),
        "wikipedia.org" => here == want || here.strip_suffix(".wikipedia.org").is_some_and(|l| l.len() < 4),
        _ => !here.is_empty() && (here == want || (brand(want).is_some() && brand(want) == brand(here))),
    }
}

pub fn results(query: &str) -> String {
    format!("https://www.google.com/search?q={}", code(query))
}

/// A page of Google results, where the next search belongs too.
pub fn is_results(shown: &str) -> bool {
    let a = shown.trim().to_lowercase();
    let a = a.split_once("://").map_or(&a[..], |(_, a)| a);
    brand(host(a)) == Some("google") && a.split_once('/').is_some_and(|(_, r)| r.starts_with("search?"))
}

fn code(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A new email in Gmail with the address filled in. It's only a draft.
pub fn draft(to: &str, subject: &str) -> Option<String> {
    let subject: String = subject.chars().filter(|c| !c.is_control()).take(200).collect();
    let su = if subject.trim().is_empty() { String::new() } else { format!("&su={}", code(subject.trim())) };
    crate::parts::valid(to).then(|| format!("https://mail.google.com/mail/?view=cm&fs=1&to={}{su}", code(to)))
}

pub fn is_draft(address: &str) -> bool {
    address.starts_with("https://mail.google.com/mail/?view=cm&")
}

/// “mailto:sam@example.com?subject=Lunch”, which is how an AI asks for a draft.
pub fn mailto(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix("mailto:")?;
    let (to, more) = rest.split_once('?').unwrap_or((rest, ""));
    let subject = more.split('&').find_map(|p| p.strip_prefix("subject=")).unwrap_or("");
    let b = subject.replace('+', " ").into_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    draft(&to.trim().to_lowercase(), &String::from_utf8_lossy(&out))
}

/// “youtube” or “example.com” → an address. Only a plain site, never a path or options.
pub fn address(name: &str) -> Option<String> {
    if let Some(a) = known(name) {
        return Some(a);
    }
    let n = name.trim().to_lowercase();
    let n = n.strip_prefix("https://").or(n.strip_prefix("http://")).unwrap_or(&n).trim_end_matches('/');
    let parts: Vec<&str> = n.split('.').collect();
    let fine = |p: &&str| !p.is_empty() && !p.starts_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (parts.len() > 1 && n.len() < 100 && parts.iter().all(fine) && ENDINGS.contains(parts.last()?)).then(|| format!("https://{n}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_site_is_in_front() {
        for (a, want) in [
            ("youtube.com/watch?v=1", Some("YouTube")), ("https://www.youtube.com", Some("YouTube")), ("google.com/maps/search", Some("Google Maps")),
            ("google.com/search?q=youtube.com", None), ("chatgpt.com", None), ("youtube.com.evil.net", None), ("mail.google.com/mail/u/0", None), ("cats", None),
        ] {
            assert_eq!(here(a).map(|s| s.name), want, "{a}");
        }
        let chat = searchable("chatgpt").unwrap();
        assert!(chat.has("chatgpt.com/c/12") && chat.has("chatgpt.com") && !chat.has("google.com"));
        assert!(says_where("google cats") && says_where("search the web for cats") && !says_where("search for cats"));
    }

    #[test]
    fn makes_drafts_but_nothing_else() {
        let a = mailto("mailto:Sam@example.com?subject=Lunch%20%26 more&body=x").unwrap();
        assert_eq!(a, "https://mail.google.com/mail/?view=cm&fs=1&to=sam%40example%2Ecom&su=Lunch%20%26%20more");
        assert!(is_draft(&a) && !is_draft("https://mail.google.com"));
        assert_eq!(draft("sam@example.com", " "), Some("https://mail.google.com/mail/?view=cm&fs=1&to=sam%40example%2Ecom".into()));
        for t in ["mailto:", "mailto:sam", "mailto:a@b.com,c@d.com", "sam@example.com", "mailto:a@b.com&bcc=c@d.com", "mailto:%"] {
            assert_eq!(mailto(t), None, "{t}");
        }
        assert!(mailto("mailto:a@b.com?subject=100%").is_some());
    }

    #[test]
    fn knows_what_is_open_already() {
        let a = |n: &str| address(n).unwrap();
        for (n, title, yes) in [
            ("gmail", "Inbox (3) - sam@example.com - Gmail", true), ("gmail", "Gmail", true), ("gmail", "Google", false), ("youtube", "(2) Cats - YouTube", true),
            ("youtube", "How YouTube works - The Verge", false), ("whatsapp", "(4) WhatsApp", true), ("amazon", "Phones: Online Shopping - Amazon.in", true),
            ("google", "cats - Google Search", false), ("google docs", "Trip - Google Docs", true), ("twitter", "Home / X", true), ("example.com", "News - Example", true),
            ("chatgpt", "ChatGPT", true), ("github", "a/b: thing · GitHub", true),
        ] {
            assert_eq!(titled(&a(n), title), yes, "{n}: {title}");
        }
        for (n, shown, yes) in [
            ("gmail", "mail.google.com/mail/u/0/#inbox", true), ("gmail", "google.com/search?q=gmail", false), ("youtube", "https://www.youtube.com/watch?v=1", true),
            ("youtube", "youtube.com.evil.net", false), ("youtube", "youtube.evil.net", false), ("amazon", "amazon.in/s?k=x", true), ("google", "google.com", true),
            ("google", "google.co.in/search?q=x", false), ("google maps", "google.com/maps/@1,2", true), ("google maps", "google.com/mapsx", false), ("chatgpt", "chatgpt.com/c/1", true),
            ("wikipedia", "en.wikipedia.org/wiki/Cat", true), ("gmail", "", false), ("example.com", "example.com/a", true), ("google drive", "docs.google.com/x", false),
        ] {
            assert_eq!(shows(&a(n), shown), yes, "{n}: {shown}");
        }
        assert!(is_home("https://mail.google.com") && !is_home("https://chatgpt.com/?q=a") && !is_home(&draft("a@b.com", "").unwrap()));
        assert!(is_results("google.com/search?q=cats") && !is_results("google.com") && !is_results("evil.com/search?q=1"));
        for t in ["open gmail in a new tab", "open a new Gmail tab", "open another notepad", "open a second chrome window", "Open a new notepad window", "launch another one"] {
            assert!(wants_new(t), "{t}");
        }
        for t in ["open gmail", "what's new on youtube", "send another email to sam@example.com", "write a new email", "open my browser"] {
            assert!(!wants_new(t), "{t}");
        }
        assert_eq!((bare_name("the Gmail tab."), bare_name("my Budget"), known_name("youtube")), ("gmail".into(), "budget".into(), "YouTube".into()));
    }

    #[test]
    fn hears_chatgpt() {
        for t in ["Charge HPT", "chat gpt", "Chat GBT", "chat G P T", "ChatGPT", "chart G.P.T", "ChargeHPT"] {
            assert_eq!(hear(&format!("Open {t}, then wait")), "Open ChatGPT, then wait", "{t}");
        }
        for t in ["charge my phone", "chart GDP of India", "chat with Sam", "check the time", "", "a  b", "é chat"] {
            assert_eq!(hear(t), t);
        }
    }

    #[test]
    fn keeps_the_words_out_of_the_address() {
        let a = searchable("chat gpt").unwrap().search("a&b #x é");
        assert_eq!(a, "https://chatgpt.com/?q=a%26b%20%23x%20%C3%A9");
        assert_eq!(meant("i want to watch cats on YouTube").unwrap().name, "YouTube");
        assert_eq!((meant("is chatgpt down"), meant("buy amazon shares")), (None, None));
    }
}
