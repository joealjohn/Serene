//! Says what Serene would do in a window, without doing it.
//! cargo run -p serene-ai --example rehearse -- <window handle> list
//! cargo run -p serene-ai --example rehearse -- <window handle> "click news" "open the second video"
use serene_ai::Qwen;
use serene_core::{parse, Brain, Control, Desktop, Turn, Window};
use serene_windows::{Marks, WinDesktop};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let w = Window(args[0].parse().expect("a window handle"));
    let mut desk = WinDesktop::new(Marks::start());
    let view = desk.view(w).expect("the window didn't answer");
    println!("{} items in {}, page {:?}, address {:?}", view.items.len(), view.app, view.page, desk.address(w));
    if args[1] == "list" {
        for i in &view.items {
            let r = i.found.rect;
            println!("{:9} {:5},{:5} {:4}x{:4} {}", i.kind, r.x, r.y, r.w, r.h, i.found.name.chars().take(70).collect::<String>());
        }
        return;
    }
    let mut brain: Option<Qwen> = None;
    for request in &args[1..] {
        if let Some(steps) = parse(request) {
            println!("{request}\n   at once: {steps:?}");
            continue;
        }
        if let Some((n, sort)) = serene_core::pick::numbered(request) {
            println!("{request}\n   counted: {:?}", serene_core::pick::nth(&view, n, sort).map(|i| &i.found.name));
            continue;
        }
        let brain = brain.get_or_insert_with(|| Qwen::find().expect("the local-ai folder isn't complete"));
        let ctl = Control::default();
        ctl.begin();
        let step = brain.next(&Turn { request, view: &view, done: &[], windows: &[] }, &ctl);
        println!("{request}\n   AI: {step:?}");
    }
}
