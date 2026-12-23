//! Writes a message to one person or group, in any chat app: finds the chat, opens
//! it, makes sure it's the right one, types, checks it all again and
//! sends. Done step by step, an AI needs four to six rounds for the same.
use super::*;
use crate::assist::Item;
use crate::names::{likeness, readable, the_one};

/// Rows, list items and entries of a tree. Chats are always one of these, or links.
const ROWS: [i32; 3] = [50007, 50029, 50024];
const LINK: i32 = 50005;

/// A chat in the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub name: String,
    pub found: Found,
}

fn holds(a: Rect, b: Rect) -> bool {
    b.x >= a.x && b.y >= a.y && b.x + b.w <= a.x + a.w && b.y + b.h <= a.y + a.h
}

/// “Maya Nair 12:41 pm See you” → “Maya Nair”
fn without_time(t: &str) -> String {
    let time = |w: &str| {
        let d: Vec<&str> = w.split([':', '/', '.']).collect();
        d.len() > 1 && d.iter().all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let w: Vec<&str> = t.split_whitespace().take_while(|w| !time(w)).collect();
    let days = ["yesterday", "today", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    let w = if w.len() > 1 && w.last().is_some_and(|l| days.contains(&l.to_lowercase().as_str())) { &w[..w.len() - 1] } else { &w[..] };
    if w.is_empty() { t.trim().into() } else { w.join(" ") }
}

/// The chats that can be seen, from top to bottom.
pub(super) fn rows(view: &View, area: Rect) -> Vec<Row> {
    let shown = |i: &&Item| {
        let r = i.found.rect;
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        view.on_page(i) && r.w > 40 && r.h > 14 && r.h < area.h / 3 && x > area.x && y > area.y && x < area.x + area.w && y < area.y + area.h && !i.found.name.trim().is_empty()
    };
    let of = |roles: &[i32]| view.items.iter().filter(shown).filter(|i| roles.contains(&i.found.role)).map(|i| &i.found).collect::<Vec<_>>();
    let mut all = of(&ROWS);
    if all.len() < 2 {
        all = of(&[LINK]);
    }
    // A row can be listed again inside itself, and once more with only its name.
    let mut out: Vec<Row> = vec![];
    for f in &all {
        if all.iter().any(|o| o.rect != f.rect && holds(o.rect, f.rect)) || out.iter().any(|r| r.found.rect == f.rect) {
            continue;
        }
        let inside = all.iter().filter(|o| o.rect != f.rect && holds(f.rect, o.rect) && f.name.trim().starts_with(o.name.trim())).min_by_key(|o| o.name.len());
        let name = without_time(inside.map_or(&f.name, |o| &o.name));
        out.push(Row { name, found: (*f).clone() });
    }
    out.sort_by_key(|r| (r.found.rect.y, r.found.rect.x));
    out
}

/// The text boxes on the page: the one to search in and the one to write in.
/// Where they are says it in every language: at the top and at the bottom.
pub(super) fn boxes(view: &View, area: Rect) -> (Option<Found>, Option<Found>) {
    let all: Vec<&Found> = view.items.iter().filter(|i| i.kind == "text box" && view.on_page(i) && i.found.rect.w > 60).map(|i| &i.found).collect();
    let part = |f: &Found| (f.rect.y + f.rect.h / 2 - area.y) as f32 / area.h.max(1) as f32;
    let top = all.iter().filter(|f| (0.0..0.45).contains(&part(f))).min_by_key(|f| (f.rect.y, f.rect.x));
    let low = all.iter().filter(|f| (0.6..1.01).contains(&part(f))).max_by_key(|f| f.rect.y);
    (top.map(|f| (**f).clone()), low.map(|f| (**f).clone()))
}

/// Whose chat this is. Many apps say it in the box, such as “Type a message to Maya”.
/// `None` if nothing tells, and then the heading has to.
fn is_open(view: &View, area: Rect, name: &str) -> bool {
    let Some(place) = boxes(view, area).1 else { return false };
    // Pictures and signs come out differently from one place to the next.
    let plain = |t: &str| {
        let letters = |c: char| c.is_alphanumeric() || ('\u{0900}'..='\u{0DFF}').contains(&c) || "#@".contains(c);
        let t: String = readable(t).to_lowercase().chars().map(|c| if letters(c) { c } else { ' ' }).collect();
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let (label, want) = (plain(&place.name), plain(name));
    if want.is_empty() {
        return false;
    }
    if let Some(at) = label.rfind(&want) {
        let whole = label[..at].chars().last().is_none_or(|c| !c.is_alphanumeric());
        let rest = &label[at + want.len()..];
        // “to Sam” isn't “to Sam Work”. Where the name comes first, as in Malayalam,
        // the list has to say that there's no longer one.
        let longer = || rows(view, area).iter().map(|r| plain(&r.name)).any(|n| n.len() > want.len() && n.starts_with(&want) && label.starts_with(&n));
        return whole && (rest.is_empty() || (at == 0 && rest.starts_with(' ') && !longer()));
    }
    if label.contains(" to ") || label.contains(['#', '@']) {
        return false;
    }
    // Over the conversation, and not in the list beside it.
    let heading = |r: Rect| r.y < area.y + area.h / 4 && r.y + r.h > area.y && r.x + r.w > place.rect.x - 160 && r.h < area.h / 5;
    let list = rows(view, area);
    let beside = |r: Rect| list.iter().any(|l| holds(l.found.rect, r));
    let mut said = view.items.iter().map(|i| (&i.found.name, i.found.rect)).chain(view.texts.iter().map(|(t, r)| (t, *r)));
    said.any(|(t, r)| heading(r) && !beside(r) && (plain(t) == want || (plain(t).starts_with(&want) && likeness(name, t) > 0.85)))
}

/// Only what's written counts, not the empty line some apps keep at the end.
fn same_words(a: &str, b: &str) -> bool {
    let plain = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").replace(['\u{200b}', '\u{feff}'], "");
    plain(a) == plain(b)
}

fn failed<T>(why: impl Into<String>) -> Result<T, Halt> {
    Err(Halt::Failed(why.into()))
}

impl<D: Desktop> Flight<'_, D> {
    fn chats(&mut self) -> Result<View, Halt> {
        self.r.checkpoint()?;
        self.r.desk.view(self.front).map_err(Halt::Failed)
    }

    /// Looks again until this is true, or for this many moments.
    fn until(&mut self, most: u32, mut ready: impl FnMut(&View, Rect) -> bool) -> Result<(View, bool), Halt> {
        for i in 0.. {
            let view = self.chats()?;
            if ready(&view, self.area) {
                return Ok((view, true));
            }
            if i == most {
                return Ok((view, false));
            }
            self.r.ctl.wait(self.r.time.settle)?;
        }
        unreachable!()
    }

    /// Opening a chat or a box changes nothing, whatever it's called.
    pub(super) fn go_to(&mut self, f: &Found) -> Result<(), Halt> {
        self.harmless = true;
        let step = Step { act: Act::Click(ClickKind::Single), at: None, size: None, effect: Effect::None };
        let done = self.click_known(&step, ClickKind::Single, (f.clone(), (0.5, 0.5), true), false);
        self.harmless = false;
        done
    }

    pub(super) fn keys(&mut self, c: Chord) -> Result<(), Halt> {
        self.r.ready()?;
        self.r.desk.press(c).map_err(Halt::Failed)
    }

    /// Empties the box that has the keyboard.
    fn empty(&mut self) -> Result<(), Halt> {
        self.keys(Chord { ctrl: true, ..Chord::new(Key::Char('a')) })?;
        self.keys(Chord::new(Key::Backspace))
    }

    pub(super) fn message(&mut self, to: &str, text: &str, send: bool) -> Result<(), Halt> {
        self.no_terminal()?;
        // An earlier step can have opened another window or a page.
        let now = self.r.desk.foreground();
        if now != Window(0) && !self.r.desk.is_ours(now) {
            self.r.target = now;
        }
        self.r.controllable()?;
        self.front = self.r.target;
        self.area = self.r.desk.screen(self.front).map_err(Halt::Failed)?;
        // A page that was just opened takes a while.
        let (mut view, there) = self.until(70, |v, a| rows(v, a).len() > 1 || boxes(v, a).1.is_some())?;
        if !there {
            return failed("there are no chats in this window. Maybe it still loads, or the person has to sign in first");
        }
        // The list may still change, as after a search. Then the row is somewhere else.
        let mut tries = 0;
        let name = loop {
            let row = match self.pick(&view, to) {
                // The list only has the newest ones, and the one that's open may not be in it.
                Err(_) if is_open(&view, self.area, to) => break to.to_string(),
                Err(close) => self.find_chat(&view, to, close)?,
                Ok(row) if is_open(&view, self.area, &row.name) => break row.name,
                Ok(row) => row,
            };
            match self.go_to(&row.found) {
                Ok(()) => break row.name,
                Err(Halt::Failed(_)) if tries < 2 => tries += 1,
                Err(e) => return Err(e),
            }
            view = self.chats()?;
        };
        let right;
        (view, right) = self.until(40, |v, a| is_open(v, a, &name))?;
        if !right {
            return failed(format!("“{}” was clicked, but nothing on the screen says that its chat is open, so nothing was typed", readable(&name)));
        }
        let place = boxes(&view, self.area).1.ok_or_else(|| Halt::Failed("there is no box to write in".into()))?;
        self.go_to(&place)?;
        if self.r.desk.in_password() {
            return failed("that’s a password box");
        }
        let before = self.r.desk.written().filter(|t| !t.trim().is_empty());
        if !before.as_ref().is_some_and(|b| same_words(b, text)) {
            if before.is_some() {
                self.empty()?;
            }
            for (i, line) in text.trim().split('\n').enumerate() {
                if i > 0 {
                    // Enter alone would send half of it.
                    self.keys(Chord { shift: true, ..Chord::new(Key::Enter) })?;
                }
                self.r.write(line.trim_end())?;
            }
            self.r.ctl.wait(self.r.time.settle)?;
        }
        self.right_words(&name, text)?;
        let shown = readable(&name);
        if !send {
            self.told = Some(format!("The message to “{shown}” is written, but not sent."));
            return Ok(());
        }
        // They said to send it, so it only asks if everything has to be asked.
        let q = Question { title: format!("Send to {shown}?"), detail: format!("“{}”", text.trim()), yes: "Send".into(), no: "Don’t send".into(), danger: false };
        self.ask((self.r.mode == AskMode::Always).then_some(q))?;
        self.say(&format!("Sending to {shown}"));
        // “…and tell him I'll be late” may still come.
        self.all_said()?;
        // The bar had the keyboard, and something else can have happened meanwhile.
        self.r.ready()?;
        self.right_words(&name, text)?;
        self.keys(Chord::new(Key::Enter))?;
        self.r.typed.clear();
        for _ in 0..12 {
            self.r.ctl.wait(self.r.time.settle)?;
            if !self.r.desk.written().is_some_and(|t| same_words(&t, text)) {
                self.told = Some(format!("The message to “{shown}” was sent."));
                return Ok(());
            }
        }
        failed("the message is still in the box, so it wasn’t sent")
    }

    /// The right chat, the keyboard in its box, and exactly these words in it.
    fn right_words(&mut self, name: &str, text: &str) -> Result<(), Halt> {
        let view = self.chats()?;
        if !is_open(&view, self.area, name) {
            return failed("another chat is open now, so nothing was sent");
        }
        let place = boxes(&view, self.area).1.map(|b| b.name).unwrap_or_default();
        if self.r.desk.focused().is_some_and(|f| !f.trim().is_empty() && f.trim() != place.trim()) {
            return failed("the keyboard is somewhere else now, so nothing was sent");
        }
        match self.r.desk.written() {
            Some(t) if !same_words(&t, text) => failed(format!("the box has other words in it now: “{}”. Nothing was sent", t.chars().take(200).collect::<String>())),
            _ => Ok(()),
        }
    }

    fn pick(&mut self, view: &View, to: &str) -> Result<Row, Vec<String>> {
        let all = rows(view, self.area);
        let names: Vec<String> = all.iter().map(|r| r.name.clone()).collect();
        let some = |which: Vec<usize>| {
            let mut out: Vec<String> = vec![];
            which.into_iter().map(|i| readable(&names[i])).for_each(|n| if !out.contains(&n) { out.push(n) });
            out
        };
        match the_one(to, &names) {
            Ok(i) => Ok(all[i].clone()),
            Err(close) => Err(some(close)),
        }
    }

    /// Uses the search box of the app. It gets the name first, and then its longest
    /// word, because “EM Explorers” may be written “TM Explorers”.
    fn find_chat(&mut self, view: &View, to: &str, close: Vec<String>) -> Result<Row, Halt> {
        let unclear = |close: &[String]| match close {
            [] => format!("no chat is called “{to}”"),
            some => format!("it isn’t clear which chat is meant by “{to}”. The closest are {}", some.iter().map(|s| format!("“{s}”")).collect::<Vec<_>>().join(", ")),
        };
        let Some(search) = boxes(view, self.area).0 else { return failed(unclear(&close)) };
        let whole = readable(to);
        let word = whole.split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or("").to_string();
        let mut close = close;
        let mut tries = vec![whole.clone()];
        if word != whole && word.chars().count() > 2 {
            tries.push(word);
        }
        for (i, t) in tries.iter().enumerate() {
            let before = rows(&self.chats()?, self.area);
            if i == 0 {
                self.go_to(&search)?;
            }
            self.keys(Chord { ctrl: true, ..Chord::new(Key::Char('a')) })?;
            self.r.write(t)?;
            self.r.typed.clear();
            // The results come a moment later, and a part of them first.
            let mut last = vec![];
            let area = self.area;
            let (view, _) = self.until(25, |v, _| {
                let now = rows(v, area);
                let done = now != before && now == last;
                last = now;
                done
            })?;
            match self.pick(&view, to) {
                Ok(row) => return Ok(row),
                Err(c) if !c.is_empty() => close = c,
                Err(_) => {}
            }
        }
        // Leaves the list as it was.
        self.empty()?;
        failed(format!("{}. The search box of the app found nothing better", unclear(&close)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 100, w: 1920, h: 920 };

    fn item(kind: &'static str, role: i32, name: &str, (x, y, w, h): (i32, i32, i32, i32)) -> Item {
        Item { kind, found: Found { id: vec![x, y, w], name: name.into(), role, rect: Rect { x, y, w, h } } }
    }

    /// Built like WhatsApp Web, with made-up people.
    fn page(open: &str) -> View {
        let mut items = vec![item("text box", 50004, "Search or start a new chat", (166, 196, 465, 25))];
        for (i, (n, rest)) in [("™ Exᴘʟᴏʀᴇʀᴢ ♂️", "1:44 pm Maya: hi"), ("Maya Nair", "12:01 pm Explorers are great"), ("Sam", "Yesterday ok"), ("Sam Work", "Monday see you")].iter().enumerate() {
            let y = 373 + i as i32 * 95;
            let head: String = rest.split(' ').take(if rest.contains(':') { 2 } else { 1 }).collect::<Vec<_>>().join(" ");
            items.push(item("item", 50029, &format!("{n} {rest}"), (81, y, 562, 96)));
            items.push(item("item", 50029, &format!("{n} {rest}"), (81, y, 562, 91)));
            items.push(item("item", 50029, &format!("{n} {head}"), (188, y + 16, 424, 31)));
        }
        items.push(item("button", 50000, open, (656, 101, 800, 80)));
        items.push(item("text box", 50004, &format!("Type a message to {open}"), (785, 958, 1057, 29)));
        View { items, page: Some(AREA), ..Default::default() }
    }

    #[test]
    fn reads_the_list_of_chats() {
        let names: Vec<String> = rows(&page("Sam"), AREA).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["™ Exᴘʟᴏʀᴇʀᴢ ♂️", "Maya Nair", "Sam", "Sam Work"]);
        // Somebody who writes about the explorers isn't the explorers.
        assert_eq!(the_one("EM explorers", &names), Ok(0));
        let (search, place) = boxes(&page("Sam"), AREA);
        assert!(search.unwrap().name.starts_with("Search") && place.unwrap().name.ends_with("to Sam"));
    }

    #[test]
    fn knows_whose_chat_is_open() {
        assert!(is_open(&page("Sam"), AREA, "Sam") && is_open(&page("™ Exᴘʟᴏʀᴇʀᴢ ♂️"), AREA, "™ Exᴘʟᴏʀᴇʀᴢ ♂️"));
        assert!(!is_open(&page("Sam Work"), AREA, "Sam") && !is_open(&page("Sam"), AREA, "Sam Work") && !is_open(&page("Maya Nair"), AREA, "Sam"));
        // An app that only says it in the heading.
        let mut v = page("Maya Nair");
        v.items.last_mut().unwrap().found.name = "Message".into();
        assert!(is_open(&v, AREA, "Maya Nair") && !is_open(&v, AREA, "Sam"));
        v.items.pop();
        assert!(!is_open(&v, AREA, "Maya Nair"), "no box, no message");
    }
}
