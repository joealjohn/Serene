#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod bar;
mod blob;
mod getting;
mod history;
mod ring;
mod settings;
mod smart;
mod voice;

use bar::{Bar, Msg};
use eframe::egui;
use serene_ai::Qwen;
use serene_core::notes::Notes;
use serene_core::{pick, site, Desktop, assist, finish, locate, pilot, Halt, run, AskMode, Command, Control, Event, Timing, Window};
use serene_windows::shell::{self, Signal};
use serene_windows::{Marks, WinDesktop};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use settings::Settings;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

pub struct Job {
    pub request: String,
    /// Empty when only the local AI can work it out.
    pub steps: Vec<Command>,
    /// What it seems to mean. Done only if it fits exactly, and else the AI decides.
    pub guess: Vec<Command>,
    pub target: Window,
    pub mode: AskMode,
    /// Which AI to use, as in the settings.
    pub ai: usize,
    /// It may ask for a picture of the window in use.
    pub pictures: bool,
    /// It was said while the last one ran, and is about what that one opened.
    pub follows: bool,
    /// What the speech program for another language made of it. Only the AI gets it: what
    /// the person allowed is judged by the request alone.
    pub also: Option<String>,
}

/// What the thread that runs tasks gets.
pub enum Work {
    Do(Job),
    /// Connect to this AI now, so the first request doesn't wait for it.
    Connect(usize),
}

type Ai = Arc<Mutex<Option<Qwen>>>;

/// Loads the local AI when the bar opens, so it's ready by the time you've typed.
fn keep_warm(ai: Ai) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    std::thread::spawn(move || {
        for () in rx {
            // Busy means it's awake already.
            let Ok(mut ai) = ai.try_lock() else { continue };
            if ai.is_none() {
                *ai = Qwen::find();
            }
            if let Some(q) = ai.as_mut() {
                let _ = q.warm_up(&Control::default());
            }
        }
    });
    tx
}

/// It may still be loading. Stop works while you wait.
fn wait_for<'a>(ai: &'a Ai, ctl: &Control) -> Result<MutexGuard<'a, Option<Qwen>>, Halt> {
    loop {
        match ai.try_lock() {
            Ok(q) => return Ok(q),
            Err(TryLockError::Poisoned(q)) => return Ok(q.into_inner()),
            Err(TryLockError::WouldBlock) => ctl.wait(Duration::from_millis(30))?,
        }
    }
}

/// Does this only open something, wherever you are?
fn opens(c: &Command) -> bool {
    matches!(c, Command::Open(_) | Command::Visit { .. } | Command::Search { .. } | Command::Inside { .. })
}

/// “Click Save” with one Save on the screen, or “open the second video”. That
/// needs no AI, whichever one is chosen.
fn plainly(desk: &mut WinDesktop, job: &Job) -> Option<Command> {
    if job.target == Window(0) {
        return None;
    }
    if let Some((which, sort)) = pick::numbered(&job.request) {
        // Only lists that are clearly lists. A smarter AI sees the rest better.
        if job.ai == 0 || matches!(sort, pick::Sort::Video | pick::Sort::Result) {
            let view = desk.view(job.target).ok()?;
            return pick::nth(&view, which, sort).map(|i| Command::ClickItem(i.found.clone()));
        }
        return None;
    }
    // “The Gmail tab”, or a document by its name, in any window.
    let open = |desk: &mut WinDesktop| match &job.guess[..] {
        [Command::Open(name)] if !site::wants_new(&job.request) && desk.go_to(name).is_some() => Some(Command::Open(name.clone())),
        _ => None,
    };
    let found = match &job.guess[..] {
        [Command::ClickNamed(name)] => desk.exact(job.target, name, false),
        [Command::Open(name)] => desk.exact(job.target, name, true),
        _ => None,
    };
    found.map(Command::ClickItem).or_else(|| open(desk))
}

/// The window the last task opened. It may still be on its way.
fn arrived(desk: &mut WinDesktop, ctl: &Control, since: Instant, before: Window) -> Window {
    // It was open already, so it came to the front at once.
    if let Some(w) = desk.switched() {
        return w;
    }
    let most = Duration::from_millis(if desk.is_browser(before) { 900 } else { 2500 });
    let mut steady = 0;
    while since.elapsed() < most && steady < 4 {
        let now = desk.foreground();
        steady = if now != Window(0) && now != before && !desk.is_ours(now) { steady + 1 } else { 0 };
        if ctl.wait(Duration::from_millis(50)).is_err() {
            break;
        }
    }
    shell::last_front()
}

fn own_folder() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Serene"))
}

/// Says each reminder when its time comes.
fn remind(notes: Arc<Mutex<Notes>>, say: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        let due = notes.lock().unwrap_or_else(|e| e.into_inner()).due(&serene_windows::pc::now());
        due.into_iter().for_each(&say);
    });
}

/// Runs tasks one after another, away from the bar, so the bar never freezes.
fn work(jobs: Receiver<Work>, ctl: Arc<Control>, sh: shell::Shell, marks: Marks, ai: Ai, warm: Sender<()>, notes: Arc<Mutex<Notes>>, tell: impl Fn(Event)) {
    let mut desk = WinDesktop::new(marks.clone());
    desk.keep(notes, serene_ai::weather::weather);
    if let Some(folder) = own_folder() {
        desk.learn_in(folder.join("learned.txt"));
    }
    let mut smart = smart::Smart::default();
    let mut opened: Option<(Instant, Window)> = None;
    for work in jobs {
        let mut job = match work {
            Work::Do(job) => job,
            Work::Connect(which) => {
                match which {
                    0 => drop(warm.send(())),
                    _ => smart.connect(which),
                }
                continue;
            }
        };
        history::note(&format!("“{}”{}", job.request, if job.steps.is_empty() { "" } else { " (known command)" }));
        sh.watch(true);
        let before = opened.take().filter(|_| job.follows && !(!job.steps.is_empty() && job.steps.iter().all(opens)));
        if let Some((since, window)) = before {
            job.target = arrived(&mut desk, &ctl, since, window);
        }
        if job.steps.last().is_some_and(opens) {
            opened = Some((Instant::now(), desk.foreground()));
        }
        desk.only_new(site::wants_new(&job.request));
        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let time = Timing::default();
            let mut say = |e: Event| {
                if matches!(e, Event::Stopped(_) | Event::Failed(_)) {
                    marks.clear();
                }
                history::event(&e);
                tell(e)
            };
            // They see on the screen what a command did, so there's nothing to read.
            let quiet = |e: Event| match e {
                Event::Done(t) => {
                    history::note(&format!("  did: {t}"));
                    Event::Done(String::new())
                }
                e => e,
            };
            let mut steps = job.steps.clone();
            // On YouTube, “search for cats” means there, unless you say Google or the web.
            if let [Command::Search { query, browser: None }] = &job.steps[..] {
                if desk.is_browser(job.target) && !site::says_where(&job.request) {
                    if let Some(site) = desk.address(job.target).and_then(|a| site::here(&a)) {
                        steps = vec![Command::Inside { site, query: query.clone(), browser: None }];
                    }
                }
            }
            // “വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കുക” is as clear as “open WhatsApp web”.
            if steps.is_empty() && !job.request.is_ascii() && !site::wants_new(&job.request) {
                let names: Vec<String> = desk.app_names().into_iter().chain(site::all_known()).collect();
                use serene_core::spoken;
                steps.extend(spoken::opening(&job.request, &names).map(Command::Open));
                if steps.is_empty() {
                    steps.extend(spoken::simple(&job.request).and_then(serene_core::parse).unwrap_or_default());
                }
                // A website can be a tab among others, so that one is for the AI.
                if let Some(name) = spoken::closing(&job.request, &names).filter(|_| steps.is_empty()) {
                    let own = desk.window_called(&name).is_some_and(|(w, _)| !desk.is_browser(w));
                    steps.extend(own.then_some(Command::CloseApp(name)));
                }
            }
            if steps.is_empty() {
                if let Some(step) = plainly(&mut desk, &job) {
                    let mut moved = false;
                    run(&[step], job.target, &mut desk, &ctl, job.mode, time, &mut |e| match e {
                        // It moved before the click, so nothing was done yet.
                        Event::Failed(why) if why.ends_with("changed, so I didn’t click.") || why.starts_with("I can’t find") => moved = true,
                        e => say(quiet(e)),
                    });
                    if !moved {
                        return;
                    }
                    if !ctl.begin() {
                        return say(Event::Failed("I couldn’t click that. Ask me again.".into()));
                    }
                }
            }
            if !steps.is_empty() {
                // If a name can't be found, the AI gets a try before you hear about it.
                let may_retry = (job.ai > 0 || serene_ai::server::folder().is_some()) && matches!(job.steps[..], [Command::Open(_)] | [Command::Point(_)]) || (job.ai > 0 && job.steps.iter().all(opens));
                let mut missed = None;
                run(&steps, job.target, &mut desk, &ctl, job.mode, time, &mut |e| match e {
                    Event::Failed(why) if may_retry && why.starts_with("I can’t find") => missed = Some(why),
                    e => say(quiet(e)),
                });
                let Some(why) = missed else { return };
                if !ctl.begin() {
                    return say(Event::Failed(why));
                }
            }
            if job.ai > 0 {
                return match smart.get(job.ai) {
                    Ok(p) => pilot(&job.request, job.target, &mut desk, &mut smart::Heard { ai: p, also: job.also.as_deref() }, &ctl, job.mode, smart::TIMING, job.pictures, &mut say),
                    Err(why) => finish(&ctl, &mut say, Err(why)),
                };
            }
            let mut held = match wait_for(&ai, &ctl) {
                Ok(held) => held,
                Err(why) => return finish(&ctl, &mut say, Err(why)),
            };
            if held.is_none() {
                *held = Qwen::find();
            }
            let Some(brain) = held.as_mut() else {
                return finish(&ctl, &mut say, Err(Halt::Failed("The local AI’s files are missing.".into())));
            };
            match &job.steps[..] {
                [Command::Point(what)] => locate(what, job.target, &mut desk, brain, &ctl, job.mode, time, &mut say),
                _ => assist(&job.request, job.target, &mut desk, brain, &ctl, job.mode, time, &mut say),
            }
        }));
        sh.watch(false);
        if ok.is_err() {
            marks.clear();
            ctl.end();
            tell(Event::Failed("Something went wrong, so I stopped.".into()));
        }
    }
}

fn start(cc: &eframe::CreationContext<'_>, quiet: bool, login: bool) -> Result<Bar, Box<dyn std::error::Error + Send + Sync>> {
    let RawWindowHandle::Win32(h) = cc.window_handle()?.as_raw() else { return Err("This isn’t a Windows window.".into()) };
    let hwnd = h.hwnd.get();
    shell::plain_window(hwnd);
    let saved = Settings::load();
    shell::set_motion(saved.smooth);
    let ctl: Arc<Control> = Arc::default();
    let chosen = Arc::new(AtomicUsize::new(saved.ai));
    let (tx, msgs) = channel();

    let ai = Ai::default();
    let warm = keep_warm(ai.clone());
    // Started by Windows, it may be listening for its name before anybody called it. The
    // first press of the shortcut opens it then, and doesn't close it.
    let called = std::sync::atomic::AtomicBool::new(!login);
    let signal = {
        let (tx, ctx, ctl, warm, chosen): (Sender<Msg>, _, _, _, _) = (tx.clone(), cc.egui_ctx.clone(), ctl.clone(), warm.clone(), chosen.clone());
        move |s| {
            match s {
                Signal::Quit => {
                    ctl.stop();
                    shell::remove_icon();
                    std::process::exit(0);
                }
                Signal::Toggle if (shell::bar_in_front(hwnd) || called.load(SeqCst) && shell::is_listening()) && ctl.phase() == serene_core::Phase::Idle => {
                    shell::show_bar(hwnd, false);
                    let _ = tx.send(Msg::Hidden);
                }
                Signal::Toggle | Signal::Show => {
                    called.store(true, SeqCst);
                    shell::show_bar(hwnd, true);
                    let _ = tx.send(Msg::Shown);
                    // The local AI isn't used while another one is chosen.
                    if chosen.load(SeqCst) == 0 {
                        let _ = warm.send(());
                    }
                }
                other => {
                    let _ = tx.send(Msg::Signal(other));
                }
            }
            ctx.request_repaint();
        }
    };
    let sh = shell::start(ctl.clone(), saved.shortcut, signal)?;
    let marks = Marks::start();
    let (jobs, todo) = channel();
    serene_core::memory::LEARN.store(saved.learn, SeqCst);
    let notes = Arc::new(Mutex::new(own_folder().map(|f| Notes::open(f.join("remembered.txt"))).unwrap_or_default()));
    {
        let (tx, ctx) = (tx.clone(), cc.egui_ctx.clone());
        remind(notes.clone(), move |text| {
            let _ = tx.send(Msg::Remind(text));
            ctx.request_repaint();
        });
    }
    {
        let (ctl, tx, ctx, warm) = (ctl.clone(), tx.clone(), cc.egui_ctx.clone(), warm.clone());
        std::thread::spawn(move || {
            work(todo, ctl, sh, marks, ai, warm, notes, |e| {
                match e {
                    Event::Ask(_) => shell::show_bar(hwnd, true),
                    Event::Paused => shell::show_bar_quietly(hwnd),
                    _ => {}
                }
                let _ = tx.send(Msg::Task(e));
                ctx.request_repaint();
            })
        });
    }
    let voice = voice::Voice::new(tx.clone(), cc.egui_ctx.clone());
    let getting = getting::Getting::new(tx.clone(), cc.egui_ctx.clone(), warm.clone());
    if !quiet {
        if saved.ai == 0 {
            let _ = warm.send(());
        }
        let _ = tx.send(Msg::Shown);
    }
    if quiet {
        let ctx = cc.egui_ctx.clone();
        shell::start_hidden(hwnd, move || {
            if login {
                let _ = tx.send(Msg::SignedIn);
                ctx.request_repaint();
                shell::show_by_itself(hwnd);
            }
        });
    }
    Ok(Bar::new(&cc.egui_ctx, hwnd, ctl, sh, jobs, msgs, saved, chosen, quiet, getting, voice))
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Started by Antigravity, to reach the Serene that's running.
    if let [flag, port, pass] = &args[..] {
        if flag == serene_ai::antigravity::RELAY {
            serene_ai::antigravity::relay(port, pass);
            return Ok(());
        }
    }
    serene_windows::init();
    #[cfg(debug_assertions)]
    if args == ["--notch"] {
        return bar::notch();
    }
    #[cfg(debug_assertions)]
    if let [flag, folder] = &args[..] {
        if flag == "--shots" {
            return bar::shots(folder.into());
        }
    }
    if !shell::only_one() {
        return Ok(());
    }
    let login = args.iter().any(|a| a == serene_windows::login::FLAG);
    let quiet = login || args.iter().any(|a| a == "--quiet");
    eframe::run_native("Serene", options(!quiet), Box::new(move |cc| Ok(Box::new(start(cc, quiet, login)?))))
}

fn options(visible: bool) -> eframe::NativeOptions {
    let icon = serene_windows::draw::icon(64);
    let viewport = egui::ViewportBuilder::default()
        .with_title("Serene")
        .with_inner_size([bar::WIDTH, bar::TALL])
        .with_min_inner_size([100.0, 40.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_visible(visible)
        // Out of sight until the bar is placed.
        .with_position([-20000.0, -20000.0])
        .with_icon(egui::IconData { rgba: icon.data().to_vec(), width: 64, height: 64 });
    // Waiting for the screen keeps a whole core busy in some graphics drivers. The bar
    // keeps its own time instead.
    let mut all = eframe::NativeOptions { viewport, ..Default::default() };
    all.glow_options.vsync = false;
    all
}
