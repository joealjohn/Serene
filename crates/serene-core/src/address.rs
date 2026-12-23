//! Email addresses as they're said, in English, Malayalam and Hindi: “j o e 2 9 0 at
//! gmail dot com”, “ജെ ഒ ഇ ടു നയൻ സീറോ അറ്റ് ജിമെയിൽ ഡോട്ട് കോം”. One wrong letter sends
//! a mail to somebody else, so only what is certain is written down.
use crate::names::letter_name;
use crate::parts::valid;

fn digit(w: &str) -> Option<char> {
    Some(match w {
        "zero" | "സീറോ" | "പൂജ്യം" | "जीरो" | "ज़ीरो" | "शून्य" => '0',
        "one" | "വൺ" | "വണ്" | "ഒന്ന്" | "वन" | "एक" => '1',
        "two" | "ടു" | "ടൂ" | "രണ്ട്" | "टू" | "दो" => '2',
        "three" | "ത്രീ" | "മൂന്ന്" | "थ्री" | "तीन" => '3',
        "four" | "ഫോർ" | "നാല്" | "फोर" | "फ़ोर" | "चार" => '4',
        "five" | "ഫൈവ്" | "അഞ്ച്" | "फाइव" | "पांच" | "पाँच" => '5',
        "six" | "സിക്സ്" | "ആറ്" | "सिक्स" | "छह" | "छः" => '6',
        "seven" | "സെവൻ" | "ഏഴ്" | "सेवन" | "सात" => '7',
        "eight" | "എയ്റ്റ്" | "എയിറ്റ്" | "എട്ട്" | "एट" | "आठ" => '8',
        "nine" | "നയൻ" | "നൈൻ" | "ഒൻപത്" | "ഒമ്പത്" | "नाइन" | "नौ" => '9',
        _ => return None,
    })
}

fn sign(w: &str) -> Option<char> {
    Some(match w {
        "dot" | "." | "ഡോട്ട്" | "ഡോട്" | "കുത്ത്" | "डॉट" | "डोट" => '.',
        "underscore" | "_" | "അണ്ടർസ്കോർ" | "अंडरस्कोर" => '_',
        "dash" | "hyphen" | "-" | "ഡാഷ്" | "ഹൈഫൻ" | "डैश" => '-',
        _ => return None,
    })
}

fn is_at(w: &str) -> bool {
    ["at", "@", "അറ്റ്", "ആറ്റ്", "അറ്റ", "അട്ട്", "ഏറ്റ്", "एट", "ऐट", "अट", "एट्द"].contains(&w)
}

/// Part of what comes behind the @.
fn place(w: &str) -> Option<String> {
    let known = match w {
        "जीमेल" | "जिमेल" | "ജിമെയിൽ" | "ജീമെയിൽ" | "ജിമെയില്" | "ജിമെയിലിൽ" => "gmail",
        "याहू" | "യാഹൂ" | "യാഹു" => "yahoo",
        "आउटलुक" | "ഔട്ട്ലുക്ക്" | "ഔട്ട്‌ലുക്ക്" => "outlook",
        "ഹോട്ട്മെയിൽ" | "ഹോട്ട്‌മെയിൽ" => "hotmail",
        "ഐക്ലൗഡ്" => "icloud",
        "कॉम" | "कोम" | "കോം" | "കോമിലേക്ക്" | "കോമിന്" | "കോമിലോട്ട്" => "com",
        "ഇൻ" | "इन" => "in",
        "നെറ്റ്" => "net",
        "ഓർഗ്" => "org",
        "കോ" => "co",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.into());
    }
    (w.is_ascii() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')).then(|| w.into())
}

/// What was found: where it ends, the certain part, and whether that's all of it.
#[derive(Debug, PartialEq)]
pub struct Said {
    pub to: usize,
    pub text: String,
    pub whole: bool,
}

/// The address in this request, if somebody said one and didn't write it.
pub fn spoken(request: &str) -> Option<Said> {
    if request.contains('@') && !request.contains(" @ ") {
        return None;
    }
    let mut w: Vec<(usize, String)> = vec![];
    for t in request.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()) {
        let end = t.as_ptr() as usize - request.as_ptr() as usize + t.len();
        let bare = t.trim_end_matches(['.', '!', '?']).to_lowercase();
        // ജെ.ഒ.ഇ is three letters.
        let parts: Vec<&str> = bare.split('.').collect();
        if parts.len() > 1 && parts.iter().all(|p| letter_name(p).is_some() || (p.len() == 1 && p.is_ascii())) {
            w.extend(parts.iter().map(|p| (end, p.to_string())));
        } else {
            w.push((end, if bare.is_empty() { t.into() } else { bare }));
        }
    }
    for at in (1..w.len()).filter(|i| is_at(&w[*i].1)) {
        // Behind it: “gmail dot com”, “gmail.com” or “gmail com”.
        let (mut host, mut end, mut i) = (String::new(), 0, at + 1);
        while ["the", "rate", "द", "रेट", "ദ", "റേറ്റ്", "റേറ്റ"].contains(&w.get(i).map_or("", |w| &w.1)) {
            i += 1;
        }
        let mut best = None;
        while let Some((e, t)) = w.get(i).filter(|_| i < at + 9) {
            if sign(t) == Some('.') {
                host.push('.');
            } else if let Some(p) = place(t) {
                if !host.is_empty() && !host.ends_with('.') {
                    // Only the ending can come without its dot.
                    if ["com", "in", "net", "org"].contains(&p.as_str()) && !host.contains('.') { host.push('.') } else { break }
                }
                host += &p;
                if valid(&format!("a@{host}")) {
                    end = *e;
                    best = Some(host.clone());
                }
            } else {
                break;
            }
            i += 1;
        }
        let Some(host) = best else { continue };
        // In front of it, from right to left: letters, digits and signs are certain. So
        // is one written word. A name in Malayalam can be spelled in many ways.
        let (mut name, mut i, mut written, mut whole) = (vec![], at, false, true);
        while i > 0 {
            let (t, twice) = (&w[i - 1].1, i > 1 && ["double", "ഡബിൾ", "डबल"].contains(&w[i - 2].1.as_str()));
            let one = digit(t).or_else(|| letter_name(t)).or_else(|| sign(t)).or_else(|| t.chars().next().filter(|c| t.len() == 1 && c.is_ascii_alphanumeric()));
            if let Some(c) = one {
                // After “to” or “email”, “a” would be odd, but “i” and “a” are letters here.
                name.push(if twice { format!("{c}{c}") } else { c.to_string() });
                i -= if twice { 2 } else { 1 };
            } else if t.bytes().all(|b| b.is_ascii_digit()) {
                name.push(t.clone());
                i -= 1;
            } else if t.is_ascii() && !written && !OTHER.contains(&t.as_str()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
                written = true;
                name.push(t.clone());
                i -= 1;
            } else {
                // “sam john 290”: is it samjohn290 or john290? And a name in Malayalam
                // has more than one spelling.
                whole = OTHER.contains(&t.as_str()) || (!t.is_ascii() && ENDS.iter().any(|e| t.ends_with(e)));
                break;
            }
        }
        name.reverse();
        let text = format!("{}@{host}", name.concat());
        let whole = whole && valid(&text);
        if name.is_empty() && whole {
            continue;
        }
        return Some(Said { to: end, text, whole });
    }
    None
}

/// Never part of an address.
const OTHER: &[&str] = &["to", "for", "email", "mail", "e-mail", "address", "is", "send", "a", "an", "the", "and", "id", "mailto", "with", "from"];
/// “…ലേക്ക്” and so on: such a word belongs to the request.
const ENDS: &[&str] = &["മെയിൽ", "അഡ്രസ്സ്", "അഡ്രസ്", "ഐഡി", "ഇമെയിൽ", "ലേക്ക്", "എന്ന", "ആണ്", "मेल", "एड्रेस", "को", "है", "पर", "आईडी"];

/// Writes the address behind the words, so nobody has to put it together again.
pub fn mark(request: &str) -> String {
    let Some(s) = spoken(request) else { return request.into() };
    let mut out = request.to_string();
    out.insert_str(s.to, &if s.whole { format!(" (this address is “{}”)", s.text) } else { format!(" (this address ends in “{}”, and the name before that was only heard)", s.text) });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_a_spoken_address_together() {
        for (said, want) in [
            ("send an email to s a m 2 9 0 at gmail dot com saying hi", "sam290@gmail.com"),
            ("send an email to sam two nine zero at gmail dot com", "sam290@gmail.com"),
            ("email maya underscore k at outlook dot com", "maya_k@outlook.com"),
            ("mail to b i double l at the rate yahoo dot co dot in", "bill@yahoo.co.in"),
            ("എസ് എ എം ടു നയൻ സീറോ അറ്റ് ജിമെയിൽ ഡോട്ട് കോം", "sam290@gmail.com"),
            ("ഇമെയിൽ എസ്.എ.എം 290 അറ്റ് ജിമെയിൽ ഡോട്ട് കോം എന്ന അഡ്രസ്സിലേക്ക് ഹായ് അയക്ക്", "sam290@gmail.com"),
            ("എം എ വൈ എ ഡോട്ട് കെ അറ്റ് ദ റേറ്റ് യാഹൂ ഡോട്ട് കോം", "maya.k@yahoo.com"),
            ("sam അറ്റ് ജിമെയിൽ കോം", "sam@gmail.com"),
            ("एस ए एम टू नाइन जीरो एट जीमेल डॉट कॉम पर मेल भेजो", "sam290@gmail.com"),
            ("ईमेल एस ए एम 290 एट द रेट याहू डॉट कॉम", "sam290@yahoo.com"),
        ] {
            assert_eq!(spoken(said).map(|s| (s.text, s.whole)), Some((want.into(), true)), "{said}");
        }
    }

    #[test]
    fn says_what_is_not_certain() {
        for (said, want) in [("മായ 290 അറ്റ് ജിമെയിൽ ഡോട്ട് കോം", "290@gmail.com"), ("send it to sam john 290 at gmail dot com", "john290@gmail.com"), ("മായ അറ്റ് ജിമെയിൽ ഡോട്ട് കോം", "@gmail.com")] {
            assert_eq!(spoken(said).map(|s| (s.text, s.whole)), Some((want.into(), false)), "{said}");
        }
        for t in ["meet me at the station", "send an email to sam@example.com", "look at gmail", "at gmail dot com", "", "അറ്റ്", "be there at nine"] {
            assert_eq!(spoken(t), None, "{t}");
        }
        assert_eq!(mark("mail s a m at gmail dot com now"), "mail s a m at gmail dot com (this address is “sam@gmail.com”) now");
    }
}
