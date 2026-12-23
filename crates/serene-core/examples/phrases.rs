//! Says which ways of asking Serene understands by itself, without the AI.
//! phrases <file>: one “what was said | what it means” on each line.
use serene_core::{parse, Command};

fn say(c: &Command) -> String {
    match c {
        Command::Open(n) => format!("open {n}"),
        Command::Search { query, browser } => format!("search {query}{}", browser.as_ref().map(|b| format!(" @{b}")).unwrap_or_default()),
        Command::Visit { address, .. } => format!("visit {}", address.trim_start_matches("https://").trim_start_matches("www.")),
        Command::Inside { site, query, .. } => format!("{} {query}", site.name),
        Command::Scroll(n) => format!("scroll {n}"),
        Command::Keys { chord, .. } | Command::Press(chord) => format!("key {}", chord.label().replace(" + ", "+")),
        Command::Type(t) => format!("type {t}"),
        Command::Point(n) => format!("point {n}"),
        Command::ClickNamed(n) => format!("click {n}"),
        c => c.doing(),
    }
}

fn main() {
    let file = std::env::args().nth(1).expect("Which file?");
    let (mut good, mut ai, mut wrong) = (0, 0, 0);
    for line in std::fs::read_to_string(file).unwrap().lines().filter(|l| l.contains('|')) {
        let (said, want) = line.split_once('|').unwrap();
        let got = parse(said.trim()).map_or("ai".into(), |s| { let mut v: Vec<_> = s.iter().map(say).collect(); v.dedup(); v.join(" ; ") }).to_lowercase();
        let want = want.trim().to_lowercase();
        if got == want {
            good += 1;
        } else {
            let kind = if got == "ai" { ai += 1; "asks the AI" } else { wrong += 1; "WRONG" };
            println!("{kind:<12} {:<62} wanted [{want}] got [{got}]", said.trim());
        }
    }
    println!("{good} understood at once, {ai} left to the AI, {wrong} understood wrongly");
}
