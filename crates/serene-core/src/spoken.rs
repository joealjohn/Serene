//! Finds the names that words written in Malayalam or Hindi letters sound like. The speech
//! model writes “ChatGPT” as സാജിപ്പിറ്റി one time and ചാജിബിറ്റ് the next, and an
//! AI that only sees those letters guesses wrong. Only sounds are compared, so it
//! works for any app or website without a list of mistakes.

/// Sounds that are easily taken for one another are one letter here: S is also
/// ch and sh, T is also d and th, P is also b and f. Vowels are left out.
fn letter(c: char) -> Option<char> {
    Some(match c {
        'ക' | 'ഖ' | 'ഗ' | 'ഘ' | 'ൿ' => 'K',
        'ച' | 'ഛ' | 'ശ' | 'ഷ' | 'സ' => 'S',
        'ജ' | 'ഝ' => 'J',
        'ട' | 'ഠ' | 'ഡ' | 'ഢ' | 'ത' | 'ഥ' | 'ദ' | 'ധ' => 'T',
        'ങ' | 'ഞ' | 'ണ' | 'ന' | 'ൺ' | 'ൻ' => 'N',
        'പ' | 'ഫ' | 'ബ' | 'ഭ' => 'P',
        'മ' | 'ം' | 'ൔ' => 'M',
        'ര' | 'റ' | 'ർ' => 'R',
        'ല' | 'ള' | 'ഴ' | 'ൽ' | 'ൾ' => 'L',
        'വ' => 'V',
        'क' | 'ख' | 'ग' | 'घ' => 'K',
        'च' | 'छ' | 'श' | 'ष' | 'स' => 'S',
        'ज' | 'झ' => 'J',
        'ट' | 'ठ' | 'ड' | 'ढ' | 'त' | 'थ' | 'द' | 'ध' => 'T',
        'ङ' | 'ञ' | 'ण' | 'न' | 'ं' | 'ँ' => 'N',
        'प' | 'फ' | 'ब' | 'भ' => 'P',
        'म' => 'M',
        'र' => 'R',
        'ल' | 'ळ' => 'L',
        'व' => 'V',
        _ => return None,
    })
}

/// English words people command with. One that sounds just like these isn't a name.
const COMMANDS: &[&str] = &["open", "close", "click", "search", "scroll", "type", "play", "pause", "stop", "send", "copy", "paste", "minimize", "maximize", "tabs", "website", "message", "please"];

/// Malayalam or Hindi letters.
pub fn native(c: char) -> bool {
    ('\u{0D00}'..='\u{0D7F}').contains(&c) || ('\u{0900}'..='\u{097F}').contains(&c)
}

/// What this was said in, by its letters. Malayalam and Hindi typed in Latin letters
/// can't be told from English that way, so an AI has to see for itself.
/// The languages they chose in the settings: 1 English, 2 Malayalam, 4 Hindi. 0 is all.
pub static CHOSEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The language to answer in. With one language chosen, always that one.
pub fn answer_language(text: &str) -> &'static str {
    answer_for(text, CHOSEN.load(std::sync::atomic::Ordering::Relaxed))
}

fn answer_for(text: &str, chosen: u8) -> &'static str {
    match chosen {
        1 => "English",
        2 => "Malayalam",
        4 => "Hindi",
        _ => match language(text) {
            LATIN if chosen != 0 && chosen & 1 == 0 => if chosen & 2 != 0 { "Malayalam" } else { "Hindi" },
            l => l,
        },
    }
}

/// What the AI is told under a request about the language of its answer.
pub fn answer_in(language: &str, aloud: &str) -> String {
    format!("(If you answer this, do it in {language}, whatever language came before, unless they ask you for another one.{aloud})")
}

/// The language of something written in English letters.
pub const LATIN: &str = "English (only if the words themselves are Malayalam or Hindi written in English letters, such as “youtube thurakku” or “chrome kholo”, that language, in English letters too)";

pub fn language(text: &str) -> &'static str {
    let count = |from: char, to: char| text.chars().filter(|c| (from..=to).contains(c)).count();
    let (ml, hi) = (count('\u{0D00}', '\u{0D7F}'), count('\u{0900}', '\u{097F}'));
    match (ml, hi) {
        // English letters: English, whatever came before in the conversation. Only Malayalam
        // or Hindi words in them, such as “youtube thurakku”, are that language.
        (0, 0) => LATIN,
        // Heard as English after all, only written down in other letters.
        _ if english_words(text) > 0 && !not_english(text) => "English",
        _ if ml >= hi => "Malayalam",
        _ => "Hindi",
    }
}

/// Everyday words of Malayalam and Hindi that no English sentence has, even when it's
/// written down in these letters. One of them is enough: “എനിക്ക് വേണ്ടത്” sounds a lot
/// like “any event”.
pub fn not_english(text: &str) -> bool {
    let whole = ["ഒന്ന്", "എന്ന്", "ആണ്", "ഉണ്ട്", "ഞാൻ", "എന്റെ", "നീ", "ഇത്", "അത്", "ഈ", "മതി", "വെക്ക്", "तुम", "मुझे", "मेरा", "मेरी", "मेरे", "नहीं", "क्या", "वाला", "वाली", "करो", "कर", "यह", "ये", "वो"];
    let begins = ["എനിക്ക", "വേണ", "ചെയ്", "ആക്ക", "ഇതിന", "അതിന", "എന്ത", "തുറ", "അയയ്", "അയക്ക", "അയച്ച", "നോക്ക", "പറയ", "പറഞ്ഞ", "ഇപ്പ", "അല്ല", "നിർത്ത", "എങ്ങന", "എവിട", "വാങ്ങ", "വീട്ടി", "എല്ലാ"];
    text.split_whitespace().map(|w| w.trim_matches(|c: char| ",.?!।".contains(c))).any(|w| whole.contains(&w) || begins.iter().any(|b| w.starts_with(b)))
}

/// How many small English words this has, written in Malayalam or Hindi letters: “കാൻ യു”
/// is “can you”. People mix in English names and verbs, but not these.
pub fn english_words(text: &str) -> usize {
    let small = [
        "കാൻ", "യു", "യൂ", "ഫോർ", "ഇൻ", "ദി", "ദ", "ടു", "ഓൺ", "മി", "മീ", "വാട്ട്", "വാട്", "വാട്സ്", "ഈസ്", "ഇസ്", "മൈ", "ഓഫ്", "ആൻഡ്", "ആന്റ്", "വിത്ത്", "ഫ്രം", "ദിസ്", "ദാറ്റ്", "ഹൗ", "ഹൌ", "വെയർ", "വെൻ", "ഡു", "വിൽ", "വുഡ്", "കുഡ്", "ടെൽ", "ടോക്ക്", "ടോക്", "സ്പീക്ക്",
        "ഷോ", "ഓൾ", "നൗ", "ഗോ", "കൈൻഡ്ലി", "कैन", "यू", "फॉर", "फ़ॉर", "द", "टू", "ऑन", "मी", "व्हाट", "वॉट", "इज", "इज़", "माय", "माई", "ऑफ", "ऑफ़", "एंड", "विद", "फ्रॉम", "दिस", "दैट", "हाउ", "वेयर", "वेन", "विल", "वुड", "कुड", "टेल", "टॉक", "स्पीक", "शो", "ऑल", "नाउ", "गो",
    ];
    text.split_whitespace().map(|w| w.trim_matches(|c: char| ",.?!।".contains(c))).filter(|w| small.contains(w)).count()
}

/// How much these two sound the same, from 0 to 1: what the Malayalam or Hindi model
/// wrote, and what the English one did. If it's English, both heard the same.
pub fn same_sounds(native: &str, english: &str) -> f32 {
    let mut a = vec![];
    native.split_whitespace().flat_map(of_malayalam).for_each(|c| push(&mut a, c));
    let mut b = vec![];
    english.split_whitespace().flat_map(|w| of_name(&w.to_lowercase())).for_each(|c| push(&mut b, c));
    if a.is_empty() || b.is_empty() { 0.0 } else { 1.0 - apart(&a, &b) as f32 / a.len().max(b.len()) as f32 }
}

fn push(out: &mut Vec<char>, c: char) {
    if out.last() != Some(&c) {
        out.push(c);
    }
}

pub(crate) fn of_malayalam(word: &str) -> Vec<char> {
    // Two of these joined are a hard t: ചാറ്റ് is “chat”.
    // And ഴ് is how the r in borrowed words is written: ഫോഴ്സ് is “force”.
    let word = word.replace("റ്റ", "ട").replace("ന്റ", "നട").replace("ഴ്", "ർ");
    // A dot under a Hindi letter makes another sound of it.
    let word = word.replace("\u{91c}\u{93c}", "स").replace("\u{921}\u{93c}", "र").replace("\u{922}\u{93c}", "र").replace("\u{95b}", "स").replace("\u{95e}", "फ");
    let mut out = vec![];
    word.chars().filter_map(letter).for_each(|c| push(&mut out, c));
    out
}

/// How somebody says this name. “GPT” is said letter by letter.
pub(crate) fn of_name(name: &str) -> Vec<char> {
    let c: Vec<char> = name.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        let caps = c[i..].iter().take_while(|c| c.is_ascii_uppercase()).count();
        let end = c.get(i + caps).is_none_or(|n| !n.is_ascii_lowercase());
        if caps >= 2 && end && name.chars().any(|c| c.is_ascii_lowercase()) | (caps <= 4) {
            for l in &c[i..i + caps] {
                match l {
                    'B' | 'P' | 'F' => push(&mut out, 'P'),
                    'C' | 'H' | 'S' => push(&mut out, 'S'),
                    'D' | 'T' => push(&mut out, 'T'),
                    'G' | 'J' => push(&mut out, 'J'),
                    'K' | 'Q' => push(&mut out, 'K'),
                    'L' | 'M' | 'N' | 'R' | 'V' => push(&mut out, *l),
                    'X' => ['K', 'S'].into_iter().for_each(|c| push(&mut out, c)),
                    'Y' => push(&mut out, 'V'),
                    'Z' => push(&mut out, 'S'),
                    _ => {}
                }
            }
            i += caps;
            continue;
        }
        let at = |k: usize| c.get(k).map_or(' ', |c| c.to_ascii_lowercase());
        let (now, next) = (at(i), at(i + 1));
        let (sound, used) = match (now, next) {
            ('c', 'h') if at(i + 2) == 'r' => ("K", 2),
            ('c' | 's', 'h') => ("S", 2),
            ('p' | 'b', 'h') => ("P", 2),
            ('t', 'h') => ("T", 2),
            ('c', 'e' | 'i' | 'y') | ('s' | 'z', _) => ("S", 1),
            ('g', 'e' | 'i') | ('j', _) => ("J", 1),
            ('c' | 'k' | 'q' | 'g', _) => ("K", 1),
            ('x', _) => ("KS", 1),
            ('t' | 'd', _) => ("T", 1),
            ('p' | 'b' | 'f', _) => ("P", 1),
            ('v' | 'w', _) => ("V", 1),
            ('m', _) => ("M", 1),
            ('n', _) => ("N", 1),
            ('r', _) => ("R", 1),
            ('l', _) => ("L", 1),
            _ => ("", 1),
        };
        sound.chars().for_each(|c| push(&mut out, c));
        i += used;
    }
    out
}

/// How many sounds are missing, extra or different.
pub(crate) fn apart(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut left = i + 1;
        for (j, y) in b.iter().enumerate() {
            let now = (row[j] + (x != y) as usize).min(row[j + 1] + 1).min(left + 1);
            row[j] = left;
            left = now;
        }
        row[b.len()] = left;
    }
    row[b.len()]
}

/// A few words next to each other that sound like this name, and how unlike it
/// they are: 0 is the same.
struct Hit<'a> {
    from: usize,
    to: usize,
    name: &'a str,
    off: f32,
}

/// Endings that say what a name does in the sentence: ക്ലോഡിന് is “to Claude”.
const ENDINGS: &[&str] = &["ിനകത്തേക്ക്", "ിനകത്ത്", "ിലേക്ക്", "ിനോട്", "ിന്റെ", "ിലെ", "ിനെ", "ിന്", "ിൽ", "ിലും", "ിനും", "യും", "ും"];

fn hits<'a>(request: &str, names: &'a [String]) -> Vec<Hit<'a>> {
    let end = |c: char| c.is_whitespace() || ",.?!“”\"".contains(c);
    let words: Vec<(usize, usize, Vec<char>, Option<Vec<char>>)> = request
        .split(end)
        .filter(|w| !w.is_empty())
        .map(|w| {
            let from = w.as_ptr() as usize - request.as_ptr() as usize;
            // “The app” is no name, whatever it sounds like.
            let sound = if w.chars().any(native) && !w.starts_with("ആപ്പ") { of_malayalam(w) } else { vec![] };
            let bare = ENDINGS.iter().find_map(|e| w.strip_suffix(e)).map(of_malayalam).filter(|b| b.len() > 1 && *b != sound && !sound.is_empty());
            (from, from + w.len(), sound, bare)
        })
        .collect();
    let commands: Vec<Vec<char>> = COMMANDS.iter().map(|c| of_name(c)).collect();
    // A name can be written as up to three words. Each one more has to fit better,
    // or “close it” would sound like a name as well.
    let mut runs: Vec<(usize, usize, Vec<char>, f32)> = vec![];
    for i in 0..words.len() {
        let mut run = vec![];
        for (more, w) in words[i..].iter().take(3).enumerate() {
            if w.2.is_empty() || commands.contains(&w.2) {
                break;
            }
            if let Some(bare) = &w.3 {
                let mut short = run.clone();
                bare.iter().for_each(|c| push(&mut short, *c));
                runs.push((words[i].0, w.1, short, more as f32 * 0.05));
            }
            w.2.iter().for_each(|c| push(&mut run, *c));
            runs.push((words[i].0, w.1, run.clone(), more as f32 * 0.05));
        }
    }
    let mut out: Vec<Hit> = vec![];
    for name in names {
        let sound = of_name(name);
        // Two sounds could be anything. Three have to fit exactly.
        let enough = match sound.len() {
            0..3 => continue,
            3 => 0.1,
            _ => 0.4,
        };
        let score = |r: &Vec<char>| apart(r, &sound) as f32 / r.len().max(sound.len()) as f32;
        out.extend(runs.iter().map(|(from, to, r, more)| Hit { from: *from, to: *to, name, off: score(r) + more }).filter(|h| h.off <= enough));
    }
    out.sort_by(|a, b| a.off.total_cmp(&b.off));
    out
}

/// The names that sound most like something in this request, the closest first.
/// Empty for a request that isn't in Malayalam letters.
pub fn alike(request: &str, names: &[String], most: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for h in hits(request, names) {
        if out.len() < most && !out.iter().any(|o| o.eq_ignore_ascii_case(h.name)) {
            out.push(h.name.into());
        }
    }
    out
}

/// The one name in a request that says nothing but “open it” or “close it”: a name that
/// surely fits, a word for that, and nothing else. Saves a round with the AI.
fn only(request: &str, names: &[String], verbs: &[&str]) -> Option<String> {
    let all = hits(request, names);
    let best = all.first().filter(|h| h.off <= 0.2)?;
    let h = all.iter().filter(|o| o.from <= best.from && best.to <= o.to && o.off <= best.off + 0.1 && o.name.to_lowercase().contains(&best.name.to_lowercase())).max_by_key(|o| o.to - o.from).unwrap_or(best);
    // Two names that sound the same aren't sure.
    if all.iter().any(|o| (o.from, o.to) == (h.from, h.to) && o.off <= h.off + 0.05 && !o.name.eq_ignore_ascii_case(h.name)) {
        return None;
    }
    let rest = format!("{} {}", &request[..h.from], &request[h.to..]);
    says_only(&rest, &[verbs]).then(|| h.name.into())
}

/// Words that only make it polite or whole.
const FILL: &[&str] = &["ആക്ക", "ചെയ്", "ഒന്ന്", "ഒന്നു", "പ്ലീസ്", "മോനെ", "മോനേ", "ഓക്കെ", "ഓക്കേ", "കുറച്ച്", "ഇനി", "വീണ്ടും", "कर", "दो", "दे", "लो", "को", "प्लीज", "जरा", "ज़रा", "ओके", "थोड़ा", "और", "फिर", "भाई", "यार"];

/// Every word starts like one of these or fills, and each group is there.
fn says_only(request: &str, groups: &[&[&str]]) -> bool {
    let words: Vec<&str> = request.split_whitespace().map(|w| w.trim_matches(|c: char| ",.?!।“”\"".contains(c))).filter(|w| !w.is_empty()).collect();
    let one_of = |w: &str, any: &[&str]| any.iter().any(|v| w.starts_with(v));
    // “…ആക്കിയിട്ട്” means that something comes after it.
    // “…करके” does as well.
    words.iter().all(|w| !w.ends_with("ിട്ട്") && *w != "करके" && (one_of(w, FILL) || groups.iter().any(|g| one_of(w, g)))) && groups.iter().all(|g| words.iter().any(|w| one_of(w, g)))
}

const OPEN: &[&str] = &["ഓപ്പ", "തുറ", "ओपन", "ओपेन", "खोल"];
const CLOSE: &[&str] = &["ക്ലോസ", "അടയ്ക്ക", "അടച്ച", "क्लोज", "क्लोज़", "बंद", "बन्द"];

pub fn opening(request: &str, names: &[String]) -> Option<String> {
    only(request, names, OPEN)
}

pub fn closing(request: &str, names: &[String]) -> Option<String> {
    only(request, names, CLOSE)
}

/// The same in English, for the few things people say all the time and that need
/// neither the screen nor an AI: scrolling, and music on and off.
pub fn simple(request: &str) -> Option<&'static str> {
    let scroll: &[&str] = &["സ്ക്രോ", "സ്കോൾ", "സ്കോള", "സ്ട്രോ", "स्क्रॉल", "स्क्रोल", "स्ट्रॉल", "स्ट्रोल", "क्रोल"];
    let (down, up): (&[&str], &[&str]) = (&["താഴ", "ഡൗൺ", "नीचे", "डाउन"], &["മുകള", "മേലോ", "അപ്പ്", "ऊपर", "अप"]);
    let playing: &[&str] = &["പാട്ട്", "മ്യൂസിക്", "സോങ്", "വീഡിയോ", "गाना", "गाने", "म्यूजिक", "म्यूज़िक", "सॉन्ग", "वीडियो"];
    let stop: &[&str] = &["നിർത്ത", "പോസ്", "സ്റ്റോപ്പ്", "रोक", "पॉज", "पॉज़", "स्टॉप", "बंद", "बन्द"];
    if says_only(request, &[scroll, up]) {
        Some("scroll up")
    } else if says_only(request, &[scroll]) || says_only(request, &[scroll, down]) {
        Some("scroll down")
    } else {
        says_only(request, &[playing, stop]).then_some("play or pause")
    }
}

/// Short commands come out as odd words: “ക്ലോസ്” as “കുറോസി”. For a request of a few
/// words, this puts the command behind the one that sounds like it.
fn hint(request: &str) -> Option<String> {
    let words: Vec<&str> = request.split_whitespace().collect();
    if words.len() > 3 {
        return None;
    }
    // Never “send”: that can't be taken back.
    let short: [&'static str; 7] = ["close", "pause", "stop", "play", "scroll", "next", "mute"];
    let near = |w: &&str| {
        let s = of_malayalam(w);
        let off = |c: &&'static str| (apart(&s, &of_name(c)) * 100 / s.len().max(of_name(c).len()).max(1), *c);
        // One sound more or less, and then it has to start the same.
        let alike = |c: &&&'static str| of_name(c).len() == s.len() || of_name(c).first() == s.first();
        short.iter().filter(alike).map(off).min().filter(|(o, _)| s.len() >= 3 && *o <= 34 || *o == 0).map(|(_, c)| c)
    };
    // The command comes last in both languages. Before it is only what it's about.
    let w = words.iter().rfind(|w| !FILL.iter().any(|f| w.starts_with(f))).filter(|w| w.chars().any(native))?;
    let c = near(w)?;
    let to = w.as_ptr() as usize - request.as_ptr() as usize + w.len();
    Some(format!("{} (may be “{c}”){}", &request[..to], &request[to..]))
}

/// What comes after the wake word, if this starts with it: “Jarvis, open Chrome” is
/// “open Chrome”. It goes by the sound, because the word is written in other letters
/// in Malayalam and Hindi. `Some("")` is the word alone.
pub fn after_wake(said: &str, word: &str) -> Option<String> {
    let sound = |w: &str| if w.chars().any(native) { of_malayalam(w) } else { of_name(&w.to_lowercase()) };
    let mut want = vec![];
    word.split_whitespace().flat_map(sound).for_each(|c| push(&mut want, c));
    if want.is_empty() {
        return Some(said.into());
    }
    let words: Vec<&str> = said.split_whitespace().collect();
    let plain = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric() && !native(c)).to_lowercase();
    // “Hey Jarvis” and “ok Jarvis” too.
    let skip = words.first().is_some_and(|w| ["hey", "hi", "ok", "okay", "ഹേയ്", "ഹായ്", "ഓക്കെ", "हे", "ओके"].contains(&plain(w).as_str())) as usize;
    let n = word.split_whitespace().count();
    for take in [n, n + 1, n.saturating_sub(1).max(1)] {
        let Some(head) = words.get(skip..skip + take) else { continue };
        let mut got = vec![];
        head.iter().flat_map(|w| sound(&plain(w))).for_each(|c| push(&mut got, c));
        let off = apart(&got, &want) as f32 / got.len().max(want.len()).max(1) as f32;
        let same = head.iter().map(|w| plain(w)).collect::<Vec<_>>().join(" ") == word.to_lowercase();
        if same || (want.len() >= 2 && off <= 0.34) || (want.len() < 2 && off == 0.0) {
            let rest = words[skip + take..].join(" ");
            return Some(rest.trim_start_matches([',', '.', '!', ' ']).to_string());
        }
    }
    None
}

/// Puts the name behind the words that sound like it:
/// “ചാജിബിറ്റ് (sounds like “ChatGPT”) ക്ലോസ് ചെയ്യും”. The words stay, because it may
/// not be a name at all.
pub fn mark(request: &str, names: &[String]) -> String {
    mark_with(request, names, &[])
}

/// `rare` are names that hardly anybody says, such as Magnifier. They have to sound
/// just like the words, or a person's name becomes one of them.
pub fn mark_with(request: &str, names: &[String], rare: &[String]) -> String {
    let mut all = hits(request, names);
    all.extend(hits(request, rare).into_iter().filter(|h| h.off <= 0.12));
    all.sort_by(|a, b| a.off.total_cmp(&b.off));
    // A wrong name does more harm than none, so it has to fit well. Only where a name
    // has to stand, as in “… close it”, a rough likeness is better than nothing.
    let must = |h: &Hit| {
        let from = request[..h.from].rfind([',', '.', '?', '!']).map_or(0, |i| i + 1);
        let to = request[h.to..].find([',', '.', '?', '!']).map_or(request.len(), |i| h.to + i);
        says_only(&format!("{} {}", &request[from..h.from], &request[h.to..to]), &[&[OPEN, CLOSE].concat()[..]])
    };
    all.retain(|h| h.off <= 0.2 || must(h));
    if all.is_empty() {
        return hint(request).unwrap_or_else(|| request.into());
    }
    let mut taken: Vec<(usize, usize, Vec<&str>)> = vec![];
    for h in &all {
        // “WhatsApp Web” is more than WhatsApp, and “Google Drive” more than Google. If
        // the word after it fits too, the whole name is meant.
        let whole = |o: &&Hit| o.from <= h.from && h.to <= o.to && o.to - o.from > h.to - h.from && o.off <= h.off + 0.15 && o.name.to_lowercase().contains(&h.name.to_lowercase());
        let h = all.iter().filter(whole).max_by_key(|o| o.to - o.from).unwrap_or(h);
        if taken.iter().any(|t| h.from < t.1 && t.0 < h.to) {
            continue;
        }
        // Two names that sound the same are both worth a thought.
        let mut same: Vec<&str> = vec![];
        for o in all.iter().filter(|o| (o.from, o.to) == (h.from, h.to) && o.off <= h.off + 0.01) {
            if same.len() < 2 && !same.iter().any(|s| s.eq_ignore_ascii_case(o.name)) {
                same.push(o.name);
            }
        }
        taken.push((h.from, h.to, same));
    }
    taken.sort_by_key(|t| std::cmp::Reverse(t.1));
    let mut out = request.to_string();
    for (_, to, same) in taken {
        out.insert_str(to, &format!(" (sounds like {})", same.iter().map(|s| format!("“{s}”")).collect::<Vec<_>>().join(" or ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["ChatGPT", "Claude", "Settings", "WhatsApp", "Google Chrome", "Chrome", "Notepad", "Calculator", "Spotify", "Outlook (classic)", "Paint", "Snipping Tool", "Task Manager", "Visual Studio Code", "Instagram"].map(String::from).to_vec()
    }

    #[test]
    fn hears_the_name_behind_the_letters() {
        // As the speech model really wrote them.
        for t in ["സാജിപ്പിറ്റി ഓപ്പണർ", "ഷാജിപ്പിന്റെ ക്ലോസ് ചെയ്യും", "ചാജിബിറ്റ് ക്ലോസ് ചെയ്യും", "ചാറ്റ് ജിപിടി ഓക്കേ", "ചാജിപിന് ക്ലോസ് ചെയ്യൂ"] {
            assert_eq!(alike(t, &names(), 3).first().map(String::as_str), Some("ChatGPT"), "{t}: {:?}", alike(t, &names(), 3));
        }
        for (t, want) in [("ക്ലോഡ് ആപ്പിലേക്ക് പോകും", "Claude"), ("വാട്സാപ്പ് തുറക്ക്", "WhatsApp"), ("ക്രോം ഓപ്പൺ ചെയ്യും", "Chrome"), ("സെറ്റിംഗ്സ് ക്ലോസ് ചെയ്യൂ", "Settings"), ("കാൽക്കുലേറ്റർ തുറക്ക്", "Calculator")] {
            assert_eq!(alike(t, &names(), 3).first().map(String::as_str), Some(want), "{t}: {:?}", alike(t, &names(), 3));
        }
    }

    #[test]
    fn puts_the_name_next_to_the_word() {
        assert_eq!(mark("ഷാജിപ്പിന്റെ ക്ലോസ് ചെയ്യും", &names()), "ഷാജിപ്പിന്റെ (sounds like “ChatGPT”) ക്ലോസ് ചെയ്യും");
        assert_eq!(mark("സെറ്റിംഗ്സ് ക്ലോസ് ചെയ്യൂ, ചാജിപിന് ക്ലോസ് ചെയ്യൂ", &names()), "സെറ്റിംഗ്സ് (sounds like “Settings”) ക്ലോസ് ചെയ്യൂ, ചാജിപിന് (sounds like “ChatGPT”) ക്ലോസ് ചെയ്യൂ");
        assert_eq!(mark("ചാറ്റ് ജിപിടി ഓക്കേ", &names()), "ചാറ്റ് ജിപിടി (sounds like “ChatGPT”) ഓക്കേ");
        // The whole name counts, not only its first word.
        let more: Vec<String> = names().into_iter().chain(["Google", "Google Drive", "Whatsapp web", "Google Maps"].map(String::from)).collect();
        for (t, want) in [
            ("വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കുക", "വാട്സ്ആപ്പ് വെബ് (sounds like “Whatsapp web”) ഓപ്പൺ ആക്കുക"),
            ("വാട്സാപ്പ് തുറക്ക്", "വാട്സാപ്പ് (sounds like “WhatsApp”) തുറക്ക്"),
            ("ഗൂഗിൾ ഡ്രൈവ് ഓപ്പൺ ആക്കും", "ഗൂഗിൾ ഡ്രൈവ് (sounds like “Google Drive”) ഓപ്പൺ ആക്കും"),
            // Two sounds are too few to tell, and the AI can read this one.
            ("ഗൂഗിൾ ഓപ്പൺ ആക്കും", "ഗൂഗിൾ ഓപ്പൺ ആക്കും"),
        ] {
            assert_eq!(mark(t, &more), want);
        }
        for t in ["open chat gpt", "പാട്ട് നിർത്തും", ""] {
            assert_eq!(mark(t, &names()), t);
        }
    }

    #[test]
    fn opens_without_an_ai_only_when_that_is_all() {
        let more: Vec<String> = names().into_iter().chain(["Whatsapp web", "YouTube"].map(String::from)).collect();
        for (t, want) in [("വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കുക", "Whatsapp web"), ("മോനെ വാട്സ്ആപ്പ് വെബ് ഒന്ന് ഓപ്പൺ ആക്കിക്ക്", "Whatsapp web"), ("വാട്സാപ്പ് തുറക്ക്", "WhatsApp"), ("കാൽക്കുലേറ്റർ ഓപ്പൺ ചെയ്യൂ.", "Calculator")] {
            assert_eq!(opening(t, &more).as_deref(), Some(want), "{t}");
        }
        // More comes after it, something else is asked, or the name isn't sure.
        for t in ["വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കിയിട്ട് മായയ്ക്ക് മെസ്സേജ് അയക്ക്", "വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കിയിട്ട്", "വാട്സാപ്പ് ക്ലോസ് ചെയ്യൂ", "വാട്സാപ്പിൽ മായയുടെ ചാറ്റ് തുറക്ക്", "വാട്സാപ്പ്", "ഓപ്പൺ ആക്കുക", "open WhatsApp"] {
            assert_eq!(opening(t, &more), None, "{t}");
        }
    }

    #[test]
    fn needs_no_ai_for_scrolling_and_music() {
        for (t, want) in [
            ("താഴോട്ട് സ്ക്രോൾ ചെയ്യ്", Some("scroll down")), ("സ്ക്രോൾ ചെയ്തേ", Some("scroll down")), ("മുകളിലേക്ക് സ്ക്രോൾ ചെയ്യൂ", Some("scroll up")), ("പാട്ട് നിർത്താൻ", Some("play or pause")), ("ഓക്കെ പാട്ട് നിർത്ത്", Some("play or pause")),
            ("പാട്ട് തുറക്ക്", None), ("നിർത്ത്", None), ("പാട്ട് നിർത്തിയിട്ട് ക്രോം തുറക്ക്", None), ("താഴെയുള്ള വീഡിയോ തുറക്ക്", None), ("", None),
        ] {
            assert_eq!(simple(t), want, "{t}");
            assert!(want.is_none_or(|w| crate::parse(w).is_some()));
        }
        assert_eq!(closing("സ്പോട്ടിഫൈ ക്ലോസ് ചെയ്യ്", &names()).as_deref(), Some("Spotify"));
        assert_eq!(closing("സ്പോട്ടിഫൈ ക്ലോസ് ചെയ്യരുത് എന്ന് പറ", &names()), None);
    }

    #[test]
    fn knows_words_that_are_never_english() {
        for t in ["എനിക്ക് വേണ്ടത് ഫോർഡ് മസ്താങ് ജിടി", "ക്രോം ഓപ്പൺ ചെയ്യും", "മൂവി ഒന്ന് സെർച്ച്", "गाना बंद करो।", "मुझे फोर्ड मस्टैंग चाहिए"] {
            assert!(not_english(t), "{t}");
        }
        // English, as the two models really wrote it down.
        for t in [
            "ഓപ്പൺ റോം", "സെർച്ച് ഫോർ ഹോട്ടൽ നിയർ ബീച്ച്", "സെർച്ച് സെർച്ച് ഫോർ ദി വെതർ ഇൻ മുമ്പായിട്ട് മാറും", "ഫൈൻ മി എ ഗുഡ് വെന്റ്റേജ് നിയർമാൻ", "സെറ്റ് ഓർ ജോർജ് സിങ് ദുബായ്", "ഗൂഗിൾ ഹൗസ് ടു ഫിക്സ് എ ലീക്കിങ്ങ് ടാം", "സെർച്ച് ചീപ്പ് റണ്ണിങ് ഷൂസിന് ആമസോൺ",
            "सर्च वेस्ट फोन से आना 20000 रुपये।", "गूगल हाउ टू फिक्स है ली किंग टैम्प", "सच और जॉब्स इन दुबे।", "फ़ाइन मी ए गुड बेंडेस्ट नियरबाइन।",
        ] {
            assert!(!not_english(t), "{t}");
        }
        // What somebody really said in English, and how it was written down.
        assert_eq!(english_words("ഓൺ ഫ്ലിപ്കാർട്ട് കാൻ യു ഓപ്പൺ ഫ്ലിപ്കാർട്ട് ഫോമിങ്ങ്?"), 3);
        assert_eq!(language("ഓൺ ഫ്ലിപ്കാർട്ട് കാൻ യു ഓപ്പൺ ഫ്ലിപ്കാർട്ട് ഫോമിങ്ങ്?"), "English");
        for t in ["വാട്സാപ്പ് വെബ് ഓപ്പൺ ആക്കുക", "ഗൂഗിൾ ക്രോം ഓപ്പൺ ചെയ്തിട്ട് നാളെ പത്തനംതിട്ട ജില്ലയിലെ വെതർ എന്തുവാന്ന് പെട്ടെന്ന് പറഞ്ഞേ?", "गाना बंद करो", "मुझे क्रोम में कल का मौसम दिखाओ"] {
            assert_eq!(english_words(t), 0, "{t}");
        }
        assert_eq!((language("ഗൂഗിൾ തുറക്ക്"), language("क्रोम खोलो"), language("open it")), ("Malayalam", "Hindi", LATIN));
        assert_eq!((answer_for("OpenBrew", 1), answer_for("ബ്രേവ് തുറക്ക്", 1), answer_for("open brave", 2), answer_for("open brave", 6)), ("English", "English", "Malayalam", "Malayalam"));
        assert_eq!((answer_for("ബ്രേവ് തുറക്ക്", 3), answer_for("open brave", 3), answer_for("ब्रेव खोलो", 0)), ("Malayalam", LATIN, "Hindi"));
        assert!(language("OpenBrew").starts_with("English") && language("Talk in English. We are talking in Malayalam").starts_with("English"));
        assert_eq!(simple("नीचे स्ट्रॉल करो।"), Some("scroll down"));
    }

    #[test]
    fn understands_hindi_the_same_way() {
        let known: Vec<String> = crate::site::all_known().chain(names()).collect();
        for (t, want) in [("व्हाट्सएप खोलो", "WhatsApp"), ("क्रोम ओपन करो", "Chrome"), ("व्हाट्सएप वेब ओपन करो", "Whatsapp web"), ("कैलकुलेटर खोल दो", "Calculator"), ("स्पॉटिफाई ओपन कर दो प्लीज", "Spotify")] {
            assert_eq!(opening(t, &known).as_deref(), Some(want), "{t}");
        }
        assert_eq!(closing("स्पॉटिफाई बंद करो", &names()).as_deref(), Some("Spotify"));
        for (t, want) in [("नीचे स्क्रॉल करो", Some("scroll down")), ("ऊपर स्क्रॉल करो", Some("scroll up")), ("गाना बंद करो", Some("play or pause")), ("म्यूजिक रोक दो", Some("play or pause")), ("क्रोम खोल करके गाना चलाओ", None), ("राहुल को मैसेज भेजो", None)] {
            assert_eq!(simple(t), want, "{t}");
        }
        assert!(opening("व्हाट्सएप खोलकर राहुल को मैसेज भेजो", &known).is_none());
        assert!(mark("क्लॉड को मैसेज भेजो", &known).contains("“Claude”"), "{}", mark("क्लॉड को मैसेज भेजो", &known));
        for t in ["इसके अंदर टेस्ट दो डिलीट करो", "यूनिवर्सिटी की वेबसाइट दिखाओ", "मेरा रिजल्ट कितना है"] {
            assert_eq!(mark(t, &known), t);
        }
        assert_eq!(mark("ब्लूटूथ ऑन करो", &known), "ब्लूटूथ ऑन करो");
        assert_eq!(mark("गाना क्लोज़ी", &known), "गाना क्लोज़ी (may be “close”)");
    }

    #[test]
    fn hears_a_short_command_in_an_odd_word() {
        assert_eq!(mark("കുറോസി", &names()), "കുറോസി (may be “close”)");
        assert_eq!(mark("ഫ്ലോസി", &names()), "ഫ്ലോസി (may be “close”)");
        assert_eq!(mark("പോസ്റ്റേ", &names()), "പോസ്റ്റേ (may be “pause”)");
        assert_eq!(mark("പാട്ട് നിർത്തും", &names()), "പാട്ട് നിർത്തും");
        // Hardly anybody asks for this one, and a group's name sounds a little like it.
        let rare = ["Magnifier".to_string(), "Character Map".to_string()];
        assert_eq!(mark_with("എം.എൻ.ഫോഴ്സസ് ഗ്രൂപ്പിൽ ഹായ് അയക്ക്", &names(), &rare), "എം.എൻ.ഫോഴ്സസ് ഗ്രൂപ്പിൽ ഹായ് അയക്ക്");
        assert!(mark_with("മാഗ്നിഫയർ തുറക്ക്", &names(), &rare).contains("“Magnifier”"));
    }

    #[test]
    fn a_name_has_to_fit() {
        let known: Vec<String> = crate::site::all_known().chain(names()).collect();
        // Ordinary words. Each of these was taken for a website once.
        for t in ["ഇതിനകത്ത് ടെസ്റ്റ് 2 ഡിലീറ്റ് ആക്കുക", "എം യൂണിവേഴ്സിറ്റി ഫുൾ സ്ക്രീൻ ആക്കും", "ഈ പിഡിഎഫ് എല്ലാം ഓപ്പൺ ആയിക്കേ സെപ്പറേറ്റ് ആയിട്ട്", "എന്റെ ആവറേജ് എത്രയാണ്?", "ഓക്കെ പ്രൊഫൈലിലേക്ക് പോ", "ബാക്കി എല്ലാ ആപ്പും നോക്ക്", "ആപ്പിന്റെ പേര് പറയ്"] {
            assert_eq!(mark(t, &known), t);
        }
        // With an ending on it.
        // Too few sounds to be sure, and an AI can read it.
        assert_eq!(mark("യൂട്യൂബിൽ പാട്ട് വെക്ക്", &known), "യൂട്യൂബിൽ പാട്ട് വെക്ക്");
        for (t, want) in [("ക്ലോഡിന് മെസ്സേജ് അയക്ക്", "“Claude”"), ("ഇൻസ്റ്റഗ്രാമിലേക്ക് പോ", "“Instagram”")] {
            assert!(mark(t, &known).contains(want), "{}", mark(t, &known));
        }
    }

    #[test]
    fn hears_its_name_first() {
        for (said, want) in [
            ("Serene, open Chrome.", Some("open Chrome.")), ("serine open chrome", Some("open chrome")), ("Hey Serene what time is it", Some("what time is it")), ("സെറീൻ ക്രോം തുറക്ക്", Some("ക്രോം തുറക്ക്")),
            ("സറീന യൂട്യൂബ് തുറക്ക്", Some("യൂട്യൂബ് തുറക്ക്")), ("सेरीन क्रोम खोलो", Some("क्रोम खोलो")), ("Serene", Some("")), ("Sereen open notepad", Some("open notepad")), ("the sea was serene today", None),
            ("Hey Jarvis what time is it", Some("what time is it")), ("ജാർവിസ് ക്രോം തുറക്ക്", Some("ക്രോം തുറക്ക്")),
            ("जार्विस क्रोम खोलो", Some("क्रोम खोलो")), ("Jarvis", Some("")), ("Jervis open notepad", Some("open notepad")), ("open chrome", None), ("my friend Jarvis said hi", None), ("", None),
        ] {
            let word = if ["jarvis", "jervis", "ജാർ", "जार"].iter().any(|j| said.to_lowercase().contains(j)) || said.is_empty() || said.contains("chrome") && !said.contains("ser") { "Jarvis" } else { "Serene" };
            assert_eq!(after_wake(said, word).as_deref(), want, "{said}");
        }
    }

    #[test]
    fn finds_nothing_where_there_is_nothing() {
        for t in ["open chat gpt", "", "പാട്ട് നിർത്തും", "നാളത്തെ കാലാവസ്ഥ എങ്ങനെയാണ്?"] {
            assert!(alike(t, &names(), 3).is_empty(), "{t}: {:?}", alike(t, &names(), 3));
        }
    }
}
