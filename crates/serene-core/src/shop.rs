//! Puts things in the cart of an online shop: searches for each, finds the product
//! that fits, adds it, sets the number, and checks that it's in there. It goes by how
//! shops are laid out, cards in columns with a button each, so it knows no shop by name.
use super::*;
use crate::assist::Item;
use crate::names::{likeness, readable};

/// One thing to buy.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub name: String,
    pub count: u32,
}

/// A product, and its button for the cart.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Card {
    pub title: String,
    pub price: String,
    pub add: Found,
}

const MOST: u32 = 20;

fn middle(r: Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

/// “Add”, “Add to cart”, “ADD TO BASKET”. Not the wish list, and not comparing.
fn adds(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    let other = ["wish", "list", "compare", "address", "review", "photo", "file", "note", "favourite", "favorite", "comment"];
    (n == "add" || n == "+ add" || ((n.contains("add") || n.contains("कार्ट") || n.contains("കാർട്ട")) && ["cart", "basket", "bag", "trolley", "कार्ट", "കാർട്ട"].iter().any(|w| n.contains(w)))) && !other.iter().any(|w| n.contains(w))
}

fn is_price(t: &str) -> bool {
    let t = t.trim();
    t.chars().count() < 16 && t.chars().any(|c| c.is_ascii_digit()) && (t.contains(['₹', '$', '€', '£']) || t.to_lowercase().starts_with("rs"))
}

/// Every product on the page that can be added, in reading order.
pub(super) fn cards(view: &View, area: Rect) -> Vec<Card> {
    let on = |r: Rect| {
        let (x, y) = middle(r);
        r.w > 2 && r.h > 2 && x > area.x && y > area.y && x < area.x + area.w && y < area.y + area.h
    };
    let mut buttons: Vec<&Found> = vec![];
    for i in view.items.iter().filter(|i| view.on_page(i) && on(i.found.rect) && adds(&i.found.name)) {
        // A button can be listed again inside itself.
        if !buttons.iter().any(|b| { let (p, q) = (middle(b.rect), middle(i.found.rect)); (p.0 - q.0).abs() < 30 && (p.1 - q.1).abs() < 20 }) {
            buttons.push(&i.found);
        }
    }
    // How far two cards in a row are from each other. Alone, a card can be wide.
    let near = buttons.iter().flat_map(|a| buttons.iter().map(move |b| (a, b))).filter(|(a, b)| (a.rect.y - b.rect.y).abs() < a.rect.h && b.rect.x > a.rect.x).map(|(a, b)| b.rect.x - a.rect.x).min();
    let wide = near.unwrap_or(area.w / 2).clamp(120, area.w);
    // Names are texts, headings or links, and longer than what's around them.
    let words: Vec<(&str, Rect)> = view.texts.iter().map(|(t, r)| (t.trim(), *r)).chain(view.items.iter().filter(|i| i.kind == "link" && view.on_page(i)).map(|i| (i.found.name.trim(), i.found.rect))).filter(|(t, r)| on(*r) && !t.is_empty()).collect();
    let mut out = vec![];
    for b in &buttons {
        let (bx, by) = middle(b.rect);
        let mine = |r: Rect| {
            let (x, y) = middle(r);
            // In the same column, and no other button is closer.
            (x - bx).abs() < wide * 6 / 10 && (y - by).abs() < 420 && !buttons.iter().any(|o| { let (ox, oy) = middle(o.rect); (ox - x).abs() < wide * 6 / 10 && (oy - y).abs() < (by - y).abs() })
        };
        let title = words.iter().filter(|(t, r)| mine(*r) && !is_price(t) && t.chars().filter(|c| c.is_alphabetic()).count() > 6).max_by_key(|(t, r)| t.chars().count().min(60) as i32 * 4 - (middle(*r).1 - by).abs() / 2);
        if let Some((t, at)) = title {
            // Names and prices start at the same edge. The first price is the one to pay.
            let close = |r: Rect| (r.x - at.x).abs() < wide / 3 && (r.y - at.y).abs() < 160;
            let price = words.iter().filter(|(t, r)| close(*r) && is_price(t)).min_by_key(|(_, r)| ((r.y - at.y).abs() / 30, r.x));
            out.push(Card { title: t.chars().take(110).collect(), price: price.map_or(String::new(), |p| p.0.into()), add: (*b).clone() });
        }
    }
    out.sort_by_key(|c| (c.add.rect.y / 40, c.add.rect.x));
    out
}

/// The product that has everything they said. The shop shows the likeliest first, so
/// among equals that one counts. `Err` has the closest ones.
pub(super) fn choose(cards: &[Card], name: &str) -> Result<usize, Vec<usize>> {
    let mut all: Vec<(usize, f32)> = cards.iter().enumerate().map(|(i, c)| (i, fits(name, &c.title))).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    match all.first() {
        Some((_, s)) if *s >= 0.72 => Ok(all.iter().filter(|(_, o)| s - o < 0.06).map(|(i, _)| *i).min().unwrap()),
        _ => Err(all.into_iter().filter(|(_, s)| *s > 0.2).map(|(i, _)| i).take(4).collect()),
    }
}

/// Words that say how it's packed, which shops leave out or write in another way.
fn fits(name: &str, title: &str) -> f32 {
    let packed = ["packet", "packets", "pack", "packs", "bottle", "piece", "pieces", "of", "the", "a", "some"];
    let bare = name.split_whitespace().filter(|w| !packed.contains(&w.to_lowercase().as_str())).collect::<Vec<_>>().join(" ");
    let long = likeness(if bare.is_empty() { name } else { &bare }, title);
    // A long name isn't a worse one.
    if long >= 0.6 { (long + 0.08).min(1.0) } else { long }
}

fn failed<T>(why: impl Into<String>) -> Result<T, Halt> {
    Err(Halt::Failed(why.into()))
}

impl<D: Desktop> Flight<'_, D> {
    pub(super) fn add_to_cart(&mut self, all: &[Want]) -> Result<(), Halt> {
        let (mut added, mut missing): (Vec<String>, Vec<String>) = (vec![], vec![]);
        for want in all {
            self.r.checkpoint()?;
            if self.r.ctl.has_added() {
                missing.push(format!("the person said more before “{}”", want.name));
                break;
            }
            self.say(&format!("Adding {}", want.name));
            match self.add_one(want) {
                Ok(done) => added.push(done),
                Err(Halt::Failed(why)) => missing.push(format!("“{}”: {}", want.name, why.trim_end_matches('.'))),
                Err(stop) => return Err(stop),
            }
        }
        let added = if added.is_empty() { "Nothing was added.".into() } else { format!("In the cart now: {}.", added.join("; ")) };
        if missing.is_empty() {
            self.told = Some(added);
            return Ok(());
        }
        failed(format!("{added} Not added: {}", missing.join("; ")))
    }

    /// The window in front, as the next step finds it.
    fn shop(&mut self) -> Result<View, Halt> {
        self.r.checkpoint()?;
        let now = self.r.desk.foreground();
        if now != Window(0) && !self.r.desk.is_ours(now) {
            self.r.target = now;
        }
        self.front = self.r.target;
        self.r.desk.view(self.front).map_err(Halt::Failed)
    }

    fn add_one(&mut self, want: &Want) -> Result<String, Halt> {
        self.r.controllable()?;
        let first = self.shop()?;
        self.area = self.r.desk.screen(self.front).map_err(Halt::Failed)?;
        let mut found = cards(&first, self.area);
        // It may be on the page already, as after somebody searched for it.
        if choose(&found, &want.name).is_err() {
            found = self.look_for(&want.name, &found)?;
        }
        let list = |which: &[usize]| which.iter().map(|i| format!("“{}” {}", readable(&found[*i].title), found[*i].price).trim().to_string()).collect::<Vec<_>>().join(", ");
        let card = match choose(&found, &want.name) {
            Ok(i) => found[i].clone(),
            Err(_) if found.is_empty() => return failed("the search of this shop shows nothing that can be added"),
            Err(near) if near.is_empty() => return failed(format!("the shop doesn’t show it. It has {}", list(&(0..found.len().min(4)).collect::<Vec<_>>()))),
            Err(near) => return failed(format!("not exactly this one. The closest are {}", list(&near))),
        };
        self.put_in(&card, want.count.clamp(1, MOST))
    }

    /// Uses the shop's own search box, and waits for the products.
    fn look_for(&mut self, name: &str, before: &[Card]) -> Result<Vec<Card>, Halt> {
        let area = self.area;
        // A page that was just opened takes a while.
        let mut search = None;
        for _ in 0..60 {
            search = super::chat::boxes(&self.shop()?, area).0;
            if search.is_some() {
                break;
            }
            self.r.ctl.wait(self.r.time.settle)?;
        }
        let Some(search) = search else { return failed("this page has no search box") };
        self.go_to(&search)?;
        self.keys(Chord { ctrl: true, ..Chord::new(Key::Char('a')) })?;
        self.r.write(name)?;
        self.r.typed.clear();
        self.keys(Chord::new(Key::Enter))?;
        let titles = |c: &[Card]| c.iter().map(|c| c.title.clone()).collect::<Vec<_>>();
        let (old, mut last, mut still) = (titles(before), vec![], 0);
        for i in 0..80 {
            self.r.ctl.wait(self.r.time.settle)?;
            let now = cards(&self.shop()?, area);
            let names = titles(&now);
            still = if !names.is_empty() && names == last { still + 1 } else { 0 };
            last = names;
            // The products from before stay for a moment. If the search only finds the
            // same ones again, waiting longer changes nothing.
            if still >= 2 && (last != old || i > 25) {
                return Ok(now);
            }
        }
        self.shop().map(|v| cards(&v, area))
    }

    fn put_in(&mut self, card: &Card, count: u32) -> Result<String, Halt> {
        let old = self.shop()?;
        let had: Vec<String> = old.texts.iter().map(|t| t.0.clone()).collect();
        self.go_to(&card.add)?;
        let spot = card.add.rect;
        let around = |r: Rect, w: i32| {
            let ((x, y), (a, b)) = (middle(r), middle(spot));
            (x - a).abs() < w && (y - b).abs() < spot.h.max(30)
        };
        // The button becomes a number with − and +, or says something else.
        let mut news = String::new();
        let mut view = old;
        let mut done = false;
        for _ in 0..25 {
            self.r.ctl.wait(self.r.time.settle)?;
            view = self.shop()?;
            done = !view.items.iter().any(|i| adds(&i.found.name) && around(i.found.rect, spot.w / 2)) || cards(&view, self.area).iter().all(|c| c.title != card.title);
            // Shops say why not in a short message that goes away again.
            if let Some((t, _)) = view.texts.iter().find(|(t, _)| !had.contains(t) && (12..160).contains(&t.chars().count()) && t != &card.title) {
                news = t.clone();
            }
            let said = news.to_lowercase();
            if done || ["added", "in your cart", "in cart"].iter().any(|w| said.contains(w)) && !said.contains("not ") {
                done = true;
                break;
            }
            if !news.is_empty() && ["not ", "can't", "cannot", "unavailable", "out of stock", "sold out", "log in", "login", "sign in", "pincode", "location"].iter().any(|w| said.contains(w)) {
                break;
            }
        }
        let title = readable(&card.title);
        if !done {
            return failed(if news.is_empty() { format!("“{title}” was clicked, but the shop didn’t react. A window about the place or the size may be open") } else { format!("the shop says “{news}”") });
        }
        let what = format!("{title} {}", card.price).trim().to_string();
        if count < 2 {
            return Ok(what);
        }
        // The + is on the right of the number. Some shops give it no name at all.
        let number = |v: &View| v.texts.iter().map(|(t, r)| (t.as_str(), *r)).chain(v.items.iter().map(|i| (i.found.name.as_str(), i.found.rect))).filter(|(_, r)| around(*r, spot.w * 3 / 2)).find_map(|(t, _)| t.trim().parse::<u32>().ok());
        for n in 2..=count {
            let plus = |i: &&Item| {
                let name = i.found.name.trim().to_lowercase();
                around(i.found.rect, spot.w * 3 / 2) && (["+", "plus"].contains(&name.as_str()) || name.contains("increase") || name.contains("increment"))
            };
            match view.items.iter().find(plus).map(|i| i.found.clone()) {
                Some(p) => self.go_to(&p)?,
                None => {
                    // By its place: the right end of what the button became.
                    let at = (spot.x + spot.w - (spot.h / 2).min(spot.w / 6).max(8), spot.y + spot.h / 2);
                    let step = Step { act: Act::Click(ClickKind::Single), at: None, size: None, effect: Effect::None };
                    self.harmless = true;
                    let clicked = self.aimed(&step, at);
                    self.harmless = false;
                    clicked?;
                }
            }
            for _ in 0..12 {
                self.r.ctl.wait(self.r.time.settle)?;
                view = self.shop()?;
                if number(&view).is_some_and(|k| k >= n) {
                    break;
                }
            }
        }
        match number(&view) {
            Some(k) if k == count => Ok(format!("{count} × {what}")),
            Some(k) => failed(format!("“{title}” is in the cart {k} times, and not {count}")),
            None => failed(format!("“{title}” is in the cart, but how many isn’t shown. Look in the cart, and set it to {count} there")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 100, w: 1900, h: 900 };

    /// Cards in columns. The name is below the button in some shops and above in others.
    fn page(above: bool, names: &[(&str, &str)]) -> View {
        let (mut items, mut texts) = (vec![], vec![]);
        for (i, (name, price)) in names.iter().enumerate() {
            let (x, y) = (40 + (i as i32 % 5) * 258, 420 + (i as i32 / 5) * 390);
            items.push(Item { kind: "button", found: Found { id: vec![i as i32], name: "Add to cart".into(), role: 50000, rect: Rect { x: x + 150, y, w: 86, h: 44 } } });
            let to = if above { -150 } else { 60 };
            texts.push((price.to_string(), Rect { x, y: y + to + 35, w: 50, h: 30 }));
            texts.push((name.to_string(), Rect { x, y: y + to + 70, w: 230, h: 50 }));
            texts.push(("22 mins".into(), Rect { x, y: y + to + 125, w: 60, h: 15 }));
        }
        items.push(Item { kind: "button", found: Found { id: vec![99], name: "Add to wishlist".into(), role: 50000, rect: Rect { x: 100, y: 300, w: 30, h: 30 } } });
        View { items, texts, page: Some(AREA), ..Default::default() }
    }

    const MILK: &[(&str, &str)] = &[
        ("Amul Gold Full Cream Milk 1 L (Pouch)", "₹75"), ("Milma Homogenised Toned Milk 500 ml", "₹28"), ("Gokul Pasteurised Milk 500 ml", "₹42"), ("Milma Rich Milk 1 L", "₹60"), ("Amul Taaza Toned Milk 500 ml", "₹31"), ("Britannia Treat Jim Jam Biscuits 138 g", "₹35"),
        ("Pringles Potato Crisps Sour Cream & Onion 107 g", "₹115"),
    ];

    #[test]
    fn knows_which_button_belongs_to_which_product() {
        for above in [false, true] {
            let all = cards(&page(above, MILK), AREA);
            assert_eq!(all.len(), MILK.len(), "{above} {all:?}");
            for (c, (name, price)) in all.iter().zip(MILK) {
                assert_eq!((c.title.as_str(), c.price.as_str()), (*name, *price), "{above}");
            }
            assert_eq!(all[1].add.id, [1]);
        }
    }

    #[test]
    fn picks_what_was_asked_for() {
        let all = cards(&page(false, MILK), AREA);
        let pick = |n: &str| choose(&all, n).ok().map(|i| all[i].title.as_str());
        for (said, want) in [("milk", MILK[0].0), ("milma milk", MILK[1].0), ("Milma milk packet", MILK[1].0), ("milma milk 1 L", MILK[3].0), ("jim jam biscuit", MILK[5].0), ("Pringles", MILK[6].0), ("pringles sour cream", MILK[6].0)] {
            assert_eq!(pick(said), Some(want), "{said}");
        }
        for said in ["coconut oil", "nandini milk", "oreo biscuit", ""] {
            assert_eq!(pick(said), None, "{said}");
        }
        assert!(adds("ADD") && adds("Add to Basket") && !adds("Add to wishlist") && !adds("Address") && !adds("Add a review"));
    }
}
