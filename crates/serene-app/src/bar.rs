//! The bar: one line to type in, and everything Serene has to say.
use crate::getting::{Getting, News};
use crate::blob;
use crate::ring::{self, Ring, AMBER};
use crate::settings::Settings;
use crate::voice::{Heard, Voice};
use crate::{smart, Job, Work};
use eframe::egui::{self, *};
use serene_core::parts::{self, Talk};
use serene_core::{command::EXAMPLES, parse, review::spoken_answer, AskMode, Command, Control, Event, Phase, Question, Window};
use serene_windows::{login, secret};
use serene_windows::shell::{self, Shell, Signal, SHORTCUTS};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const WIDTH: f32 = 468.0;
/// The window always has room for the tallest screen. Resizing it while something
/// moves drops pictures. What the bar doesn't fill is cut off.
pub const TALL: f32 = 680.0;
/// Room around the bar for its shadow.
const EDGE: f32 = 14.0;
/// How long new words and buttons take to fade in, in seconds.
const FADE: f32 = 0.18;
/// The notch while nobody talks.
const REST: Vec2 = vec2(158.0, 32.0);
const INDENT: f32 = 58.0;
const ANSWER: f32 = 24.0;
/// How long you can read what was heard before it goes to the AI. Whole
/// commands run at once.
/// Space says yes only this long after the question came up and after any other
/// key. Somebody who was typing when it appeared didn't mean it.
const QUIET_KEYS: Duration = Duration::from_millis(700);
/// Going on within this is the same sentence.
const SAME: Duration = Duration::from_millis(1600);
const HEARD: Duration = Duration::from_millis(80);
/// “again” means the last command for this long.
const AGAIN: Duration = Duration::from_secs(15);
const WAVE: usize = 22;
/// The shortest time between two pictures of it: 60 a second.
const FRAME: Duration = Duration::from_millis(16);
/// Slow movement, such as the turning ring and the wave, looks the same with half of them.
const SLOW: Duration = Duration::from_millis(33);
const RED: Color32 = Color32::from_rgb(255, 107, 110);
const SOFT: Color32 = Color32::from_rgb(176, 176, 176);
const GREY: Color32 = Color32::from_rgb(54, 54, 54);
/// Behind a few choices, and behind the chosen one.
const DARK: Color32 = Color32::from_rgb(30, 30, 30);
const LIGHT: Color32 = Color32::from_rgb(84, 84, 84);

pub enum Msg {
    Task(Event),
    Signal(Signal),
    Getting(News),
    Voice(u64, Heard),
    Hidden,
    Shown,
    /// Windows started it, and its small bar is on the screen now.
    SignedIn,
    /// It's time for this reminder.
    Remind(String),
}

#[derive(Clone)]
enum View {
    Ready,
    Help,
    /// Offers the local AI download.
    Offer,
    /// Somebody adds the key for Claude.
    Key,
    Settings,
    /// Offers the Malayalam speech download.
    GetSpeech(usize),
    /// Learning the owner's voice: how many sentences are done.
    Learn(usize),
    /// The voices that can read English (0), Malayalam (1) or Hindi (2).
    Voices(usize),
    /// The models Ollama has on this PC.
    Models,
    /// Sending pictures of the screen to this AI needs a clear yes.
    MaySee(usize),
    /// How loud it is, from 0 to 1. Below 0 until the microphone is on.
    Listening(f32),
    Hearing,
    Working(String),
    Asking(Question, Instant),
    Paused,
}

/// How the download is going: bytes here, and where and when it started.
#[derive(Clone, Copy)]
struct Progress {
    here: u64,
    first: Option<(u64, Instant)>,
    /// What's coming: 0 is the local AI, and the others are speech, as in the settings.
    tongue: usize,
    total: u64,
}

pub struct Bar {
    voice: Option<Voice>,
    /// Until then, the wake word isn't needed: they were just talking to it.
    awake_until: Instant,
    /// For a picture of the end of the settings.
    shot_scroll: Option<f32>,
    /// To draw again when something done away from the bar is ready.
    ctx: Context,
    /// Which AI the key is for that's being added.
    key_for: usize,
    /// What Ollama has, once it answered.
    models: Arc<std::sync::Mutex<Option<Result<Vec<String>, String>>>>,
    /// When it was last drawn, so it's never drawn more often than anybody can see.
    drawn: Instant,
    /// When the last task ended. A second click on Stop mustn't land on the button that
    /// comes up in its place.
    ended: Instant,
    /// When it last said that a voice isn't the owner's.
    told_stranger: Option<Instant>,
    /// The words in the box, and what the program for another language made of them.
    also: Option<(String, String)>,
    /// How often it said that the wake word was missing. Only the first few times.
    told_wake: u8,
    /// What it heard last while learning the voice, and whether that counted.
    learn_heard: Option<(String, bool)>,
    levels: VecDeque<f32>,
    /// How loud its own voice is, while it talks. The wave and the ring move with it.
    spoken: Option<f32>,
    /// The button under the pointer. Its name shows where you type.
    over: Option<&'static str>,
    /// What was on show last, and since when, so a new one can fade in.
    fresh: (std::mem::Discriminant<View>, Instant),
    /// When to run what was just heard, unless somebody stops it.
    run_at: Option<Instant>,
    /// The words so far, while you're still talking.
    so_far: String,
    /// The microphone is on, and stays on between requests.
    mic: bool,
    /// When somebody last started to talk, and the window they were using.
    began: Option<(Instant, Window)>,
    /// They corrected a task while it ran. What it still has to say is old news.
    interrupted: bool,
    /// Said while a task ran, to do after it.
    queue: VecDeque<String>,
    /// Reminders that came while it was busy.
    late: Vec<String>,
    /// The request at work, and what it's doing now.
    asked: String,
    asked_at: Option<Instant>,
    /// Paste was pressed in the key box.
    pasting: Option<Instant>,
    /// The question came up, or a key was pressed since.
    keyed: Instant,
    doing: String,
    /// When an AI was last told to get ready.
    warmed: Option<Instant>,
    /// This request comes straight after another one.
    follows: bool,
    last: Option<(Vec<serene_core::Command>, Instant)>,
    getting: Option<Getting>,
    progress: Option<Progress>,
    hwnd: isize,
    ctl: Arc<Control>,
    shell: Option<Shell>,
    jobs: Sender<Work>,
    msgs: Receiver<Msg>,
    saved: Settings,
    /// The AI in use, for the part that warms up the local one.
    chosen: Arc<AtomicUsize>,
    /// What the settings show.
    login: bool,
    more: bool,
    view: View,
    step: (usize, usize),
    input: String,
    key: String,
    /// What happened last, and whether it went well.
    said: Option<(String, bool, Instant)>,
    focus: bool,
    home: bool,
    size: (i32, i32),
    /// The height of everything in the bar, and of the window around it.
    tall: f32,
    room: f32,
    /// What was drawn last, and whether it was the small notch.
    shape: Rect,
    small: bool,
    cut: Option<[i32; 4]>,
    every_script: bool,
    still: bool,
    hide_first: bool,
    /// How often it still tries the microphone again. Right after signing in, it can take
    /// a while to be there.
    tries: u8,
    again: Option<Instant>,
    /// How far it's open, from 0 to 1, and whether nothing of it was drawn last.
    out: f32,
    begun: bool,
    blank: bool,
    /// How far the growing and the opening are in time, from 0 to 1.
    grow_at: f32,
    open_at: f32,
    /// It had to leave a spot free, so it's a small blob in a corner.
    /// What closes while the bar shrinks, and since when.
    leaving: Option<(View, Instant)>,
    shown: View,
    away: bool,
    blob_at: f32,
    /// These follow what they show a little later, so nothing jumps.
    high: f32,
    fill: f32,
    turn: f32,
    spin: f32,
    heard_at: Instant,
}

fn fonts(every_script: bool) -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    let mut add = |name: &str, file: &str| {
        let data = std::fs::read(dir.join(file)).ok()?;
        f.font_data.insert(name.into(), Arc::new(FontData::from_owned(data)));
        Some(name.to_string())
    };
    let (plain, semi) = (add("plain", "segoeui.ttf"), add("semi", "seguisb.ttf"));
    // These are large, so they load only when somebody needs them.
    let more: Vec<String> = if every_script {
        ["msyh.ttc", "malgun.ttf", "YuGothM.ttc", "Nirmala.ttc", "Nirmala.ttf", "seguisym.ttf"].iter().filter_map(|n| add(n, n)).collect()
    } else {
        vec![]
    };
    let base = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let list = |first: Option<String>| first.into_iter().chain(more.iter().cloned()).chain(base.iter().cloned()).collect::<Vec<_>>();
    let (p, s) = (list(plain.clone()), list(semi.or(plain)));
    f.families.insert(FontFamily::Proportional, p);
    f.families.insert(FontFamily::Name("semi".into()), s);
    f
}

/// What a download brings.
fn coming(tongue: usize) -> Vec<serene_ai::download::Part> {
    use serene_ai::download;
    match tongue {
        0 => download::files(),
        1 => download::malayalam(),
        3 => download::voices(),
        4 => download::english_voice(),
        5 => download::voice_id(),
        _ if serene_ai::malayalam::folder().is_some() => download::hindi(),
        _ => download::malayalam().into_iter().chain(download::hindi()).collect(),
    }
}

fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

/// Glides from 0 to 1 while something is true. Instant when Windows animations are off.
fn ease(ui: &Ui, id: Id, on: bool) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(id, on, ui.style().animation_time, emath::easing::cubic_out)
}

/// How much a button is pointed at and pressed, both from 0 to 1.
fn feel(ui: &Ui, re: &Response) -> (f32, f32) {
    let down = re.is_pointer_button_down_on();
    (ease(ui, re.id.with("over"), re.hovered() || re.has_focus()), ease(ui, re.id.with("down"), down))
}

/// The outline that shows where the keyboard is.
fn outline(ui: &Ui, r: Rect, corner: f32) {
    ui.painter().rect_stroke(r.expand(3.0), corner + 3.0, Stroke::new(2.0, Color32::from_rgb(52, 211, 153)), StrokeKind::Middle);
}

/// A round button. `stop` adds the small square.
fn pill(ui: &mut Ui, text: &str, fill: Color32, ink: Color32, stop: bool) -> Response {
    let words = ui.painter().layout_no_wrap(text.into(), semi(15.0), ink);
    let extra = if stop { 19.0 } else { 0.0 };
    let (r, re) = ui.allocate_exact_size(vec2(words.size().x + 34.0 + extra, 38.0), Sense::click());
    re.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let (over, down) = feel(ui, &re);
    let fill = fill.lerp_to_gamma(if ink == Color32::WHITE { Color32::WHITE } else { Color32::BLACK }, 0.13 * over);
    ui.painter().rect_filled(r.shrink(1.2 * down), 19.0, fill);
    if re.has_focus() {
        outline(ui, r, 19.0);
    }
    let mut at = r.center() - words.size() / 2.0;
    if stop {
        ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), vec2(11.0, 11.0)), 3.0, ink);
        at.x += extra / 2.0;
    }
    ui.painter().galley(at, words, ink);
    re.on_hover_cursor(CursorIcon::PointingHand)
}

/// Puts the copied text in this box, like Ctrl + V does.
fn paste(to: &Response) {
    to.request_focus();
    to.ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
}

/// Did somebody press yes? Space does it for every question, but not in the middle
/// of typing or when the question only just came up. Ctrl + Enter always works.
fn says_yes(events: &[egui::Event], keyed: &mut Instant) -> bool {
    events.iter().any(|e| {
        let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = e else { return false };
        if *key == Key::Enter && modifiers.ctrl {
            return true;
        }
        let quiet = keyed.elapsed() >= QUIET_KEYS;
        *keyed = Instant::now();
        *key == Key::Space && modifiers.is_none() && !repeat && quiet
    })
}

/// The main button: a microphone, or an arrow once something is typed.
fn main_button(ui: &mut Ui, typed: bool) -> Response {
    let (r, re) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    re.widget_info(|| WidgetInfo::labeled(Role::Button, true, if typed { "Run" } else { "Talk" }));
    let (over, down) = feel(ui, &re);
    let c = r.center();
    let fill = Color32::WHITE.lerp_to_gamma(Color32::BLACK, 0.13 * over);
    ui.painter().circle_filled(c, 18.0 + over - 1.8 * down, fill);
    if re.has_focus() {
        outline(ui, r, 19.0);
    }
    // One fades out while the other fades in.
    let arrow = ease(ui, re.id.with("typed"), typed);
    let ink = |part: f32| Stroke::new(1.9, Color32::BLACK.gamma_multiply(part));
    if arrow < 1.0 {
        let line = ink(1.0 - arrow);
        ui.painter().rect_stroke(Rect::from_center_size(c - vec2(0.0, 3.0), vec2(6.6, 11.5)), 3.3, line, StrokeKind::Middle);
        let cup = (0..=12).map(|i| {
            let a = std::f32::consts::PI * i as f32 / 12.0;
            c + vec2(a.cos() * 6.4, a.sin() * 6.0 - 1.0)
        });
        ui.painter().add(Shape::line(cup.collect(), line));
        ui.painter().line_segment([c + vec2(0.0, 5.0), c + vec2(0.0, 8.6)], line);
    }
    if arrow > 0.0 {
        let line = ink(arrow);
        let c = c + vec2(0.0, 3.0 * (1.0 - arrow));
        ui.painter().line_segment([c + vec2(0.0, 7.0), c - vec2(0.0, 6.5)], line);
        ui.painter().add(Shape::line(vec![c + vec2(-5.5, -1.2), c - vec2(0.0, 6.7), c + vec2(5.5, -1.2)], line));
    }
    re.on_hover_cursor(CursorIcon::PointingHand)
}

const SIDE: f32 = 17.0;

fn label(ui: &Ui, r: Rect, name: &str) {
    let words = ui.painter().layout_no_wrap(name.into(), FontId::proportional(15.0), Color32::WHITE);
    ui.painter().galley(pos2(r.left() + SIDE, r.center().y - words.size().y / 2.0), words, Color32::WHITE);
}

/// One line of the settings: its name, and something to choose on the right.
fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(46.0);
        label(ui, ui.max_rect(), name);
        ui.add_space(6.0);
        add(ui)
    });
}

/// A few choices side by side. The light part slides to the chosen one.
fn segments(ui: &mut Ui, name: &str, all: &[&str], now: usize) -> Option<usize> {
    let words: Vec<_> = all.iter().map(|t| ui.painter().layout_no_wrap(t.to_string(), FontId::proportional(14.0), Color32::PLACEHOLDER)).collect();
    let wide: f32 = words.iter().map(|w| w.size().x + 26.0).sum();
    let (r, _) = ui.allocate_exact_size(vec2(wide + 6.0, 36.0), Sense::hover());
    ui.painter().rect_filled(r, 18.0, DARK);
    let (mut left, mut parts) = (r.left() + 3.0, Vec::new());
    for w in &words {
        parts.push(Rect::from_min_size(pos2(left, r.top() + 3.0), vec2(w.size().x + 26.0, 30.0)));
        left += w.size().x + 26.0;
    }
    let (id, time) = (Id::unique(("segments", name)), ui.style().animation_time);
    let at = |k: &str, v: f32| ui.ctx().animate_value_with_time(id.with(k), v, time);
    // From the left of the whole thing, so it doesn't slide when the bar moves.
    // Nothing chosen yet is fine too.
    if let Some(p) = parts.get(now) {
        let (x, w) = (at("x", p.left() - r.left()), at("w", p.width()));
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + x, r.top() + 3.0), vec2(w, 30.0)), 15.0, LIGHT);
    }
    let mut picked = None;
    for (i, (part, words)) in parts.into_iter().zip(words).enumerate() {
        let re = ui.interact(part, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        re.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, i == now, format!("{name}: {}", all[i])));
        if re.has_focus() {
            outline(ui, part, 15.0);
        }
        let (over, _) = feel(ui, &re);
        let lit = ease(ui, re.id.with("lit"), i == now).max(over);
        ui.painter().galley(part.center() - words.size() / 2.0, words, SOFT.lerp_to_gamma(Color32::WHITE, lit));
        if re.clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// One of several things to pick, all the same width.
fn tile(ui: &mut Ui, name: &str, wide: f32, on: bool) -> Response {
    tile_as(ui, name, wide, on, Role::RadioButton)
}

/// The same, as one of several that can all be on.
fn tile_as(ui: &mut Ui, name: &str, wide: f32, on: bool, role: Role) -> Response {
    let (r, re) = ui.allocate_exact_size(vec2(wide, 36.0), Sense::click());
    re.widget_info(|| WidgetInfo::selected(role, true, on, name));
    let (over, down) = feel(ui, &re);
    ui.painter().rect_filled(r.shrink(down), 12.0, if on { LIGHT } else { DARK.lerp_to_gamma(LIGHT, over * 0.6) });
    if re.has_focus() {
        outline(ui, r, 12.0);
    }
    let ink = if on { Color32::WHITE } else { SOFT.lerp_to_gamma(Color32::WHITE, over) };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, name, FontId::proportional(14.0), ink);
    re.on_hover_cursor(CursorIcon::PointingHand)
}

/// On or off. The whole line can be clicked.
fn switch(ui: &mut Ui, name: &str, on: bool) -> bool {
    let (r, re) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    re.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
    label(ui, r, name);
    let (over, down) = feel(ui, &re);
    let at = ease(ui, re.id.with("on"), on);
    let track = Rect::from_center_size(pos2(r.right() - 29.0, r.center().y), vec2(46.0, 28.0));
    let off = GREY.lerp_to_gamma(LIGHT, over);
    ui.painter().rect_filled(track, 14.0, off.lerp_to_gamma(Color32::from_rgb(52, 211, 153), at));
    let knob = pos2(egui::lerp(track.left() + 14.0..=track.right() - 14.0, at), track.center().y);
    ui.painter().circle_filled(knob, 10.5 - down, SOFT.lerp_to_gamma(Color32::BLACK, at));
    if re.has_focus() {
        outline(ui, track, 14.0);
    }
    re.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The two sliders that open the settings. The knobs slide when you point at them.
fn menu_button(ui: &mut Ui) -> Response {
    let (r, re) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    re.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Settings"));
    let (over, down) = feel(ui, &re);
    ui.painter().circle_filled(r.center(), 15.0 + 4.0 * over - 1.8 * down, GREY.gamma_multiply(over));
    if re.has_focus() {
        outline(ui, r, 19.0);
    }
    let line = Stroke::new(1.8, SOFT.lerp_to_gamma(Color32::WHITE, over));
    let hole = Color32::from_rgb(10, 10, 10).lerp_to_gamma(GREY, over);
    for (y, knob) in [(-4.0, 3.0), (4.0, -3.0)] {
        let c = r.center() + vec2(0.0, y);
        ui.painter().line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], line);
        ui.painter().circle(c + vec2(knob * (1.0 - 2.0 * over), 0.0), 2.8, hole, line);
    }
    re.on_hover_cursor(CursorIcon::PointingHand)
}

/// The time since the last picture. After a slow one it counts less, so a
/// movement waits for it instead of skipping a part.
fn passed(ctx: &Context) -> f32 {
    ctx.input(|i| i.stable_dt).min(0.02)
}

/// Moves `at` towards 1 or 0 in `time` seconds, quickly first and then gently.
fn glide(ctx: &Context, at: &mut f32, on: bool, time: f32) -> f32 {
    let to = on as u8 as f32;
    if time == 0.0 {
        *at = to;
    } else if *at != to {
        let step = passed(ctx) / time;
        *at = if on { (*at + step).min(1.0) } else { (*at - step).max(0.0) };
        ctx.request_repaint();
    }
    emath::easing::cubic_out(*at)
}

/// Your voice, newest on the right. Flat means nothing is being heard.
/// `late` is how far the newest sound still has to slide in, from 0 to 1.
fn wave(p: &Painter, area: Rect, levels: &VecDeque<f32>, late: f32) {
    for i in 0..WAVE {
        let l = (levels.len() + i).checked_sub(WAVE).map_or(0.0, |at| levels[at]);
        let part = i as f32 / (WAVE - 1) as f32;
        let x = egui::lerp(area.left()..=area.right(), part) + late * area.width() / (WAVE - 1) as f32;
        let [r, g, b] = serene_windows::draw::ring_colour(part * 0.6 + 0.2);
        let tall = 3.0 + (area.height() - 3.0) * l;
        // Older sound fades away.
        let ink = Color32::from_rgb(r, g, b).gamma_multiply(0.25 + 0.75 * part);
        p.rect_filled(Rect::from_center_size(pos2(x, area.center().y), vec2(3.0, tall)), 1.5, ink);
    }
}

/// The notch flows out of the edge of the screen instead of ending in a corner.
fn shoulders(p: &Painter, shape: Rect) {
    // They grow with it while it opens.
    let size = (shape.height() * 0.4).min(9.0);
    for (x, side) in [(shape.left(), -1.0), (shape.right(), 1.0)] {
        let centre = pos2(x + side * size, size);
        let curve: Vec<Pos2> = (0..=12)
            .map(|i| {
                let (s, k) = (i as f32 / 12.0 * std::f32::consts::FRAC_PI_2).sin_cos();
                centre - vec2(side * s * size, k * size)
            })
            .collect();
        let mut m = Mesh::default();
        // A little inside the notch, so no line shows where they meet.
        let inside = x - side * 1.5;
        m.colored_vertex(pos2(inside, 0.0), Color32::BLACK);
        curve.iter().for_each(|c| m.colored_vertex(*c, Color32::BLACK));
        m.colored_vertex(pos2(inside, size), Color32::BLACK);
        (1..=curve.len() as u32).for_each(|i| m.add_triangle(0, i, i + 1));
        p.add(m);
        // Smooths the edge of the curve.
        p.add(Shape::line(curve, Stroke::new(1.0, Color32::from_black_alpha(130))));
    }
}

impl Bar {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ctx: &Context,
        hwnd: isize,
        ctl: Arc<Control>,
        shell: Shell,
        jobs: Sender<Work>,
        msgs: Receiver<Msg>,
        saved: Settings,
        chosen: Arc<AtomicUsize>,
        quiet: bool,
        getting: Getting,
        voice: Voice,
    ) -> Self {
        let mut b = Bar::bare(ctx, jobs, msgs);
        *serene_ai::online::MODEL.lock().unwrap_or_else(|e| e.into_inner()) = saved.ollama.clone();
        voice.speak(saved.tongue());
        voice.languages(saved.spoken());
        voice.voices(saved.voices.clone());
        serene_core::spoken::CHOSEN.store(saved.spoken() % 7, SeqCst);
        voice.only_me(saved.only_me);
        serene_core::ALOUD.store(saved.talk, SeqCst);
        (b.hwnd, b.ctl, b.shell, b.saved, b.chosen, b.hide_first) = (hwnd, ctl, Some(shell), saved, chosen, quiet);
        (b.getting, b.voice) = (Some(getting), Some(voice));
        b
    }

    fn bare(ctx: &Context, jobs: Sender<Work>, msgs: Receiver<Msg>) -> Self {
        ctx.set_fonts(fonts(false));
        let mut v = Visuals::dark();
        v.override_text_color = Some(Color32::WHITE);
        v.selection.bg_fill = Color32::from_rgb(52, 74, 160);
        ctx.set_visuals(v);
        ctx.all_styles_mut(|s| s.animation_time = if shell::animations_on() { FADE } else { 0.0 });
        Bar {
            voice: None,
            levels: VecDeque::new(),
            spoken: None,
            over: None,
            fresh: (std::mem::discriminant(&View::Ready), Instant::now()),
            run_at: None,
            so_far: String::new(),
            mic: false,
            began: None,
            interrupted: false,
            queue: VecDeque::new(),
            late: vec![],
            asked: String::new(),
            asked_at: None,
            keyed: Instant::now(),
            pasting: None,
            warmed: None,
            doing: String::new(),
            follows: false,
            last: None,
            getting: None,
            progress: None,
            hwnd: 0,
            ctl: Arc::default(),
            shell: None,
            jobs,
            msgs,
            saved: Settings::default(),
            chosen: Arc::default(),
            login: false,
            more: false,
            view: View::Ready,
            step: (0, 0),
            input: String::new(),
            key: String::new(),
            said: None,
            focus: true,
            home: true,
            tall: 60.0,
            room: 60.0,
            shape: Rect::NOTHING,
            small: false,
            cut: None,
            size: (0, 0),
            every_script: false,
            awake_until: Instant::now(),
            shot_scroll: None,
            learn_heard: None,
            told_wake: 0,
            told_stranger: None,
            also: None,
            drawn: Instant::now(),
            ctx: ctx.clone(),
            key_for: shell::CLAUDE,
            models: Arc::default(),
            ended: Instant::now() - Duration::from_secs(9),
            still: !shell::animations_on(),
            hide_first: false,
            tries: 0,
            again: None,
            out: 0.0,
            grow_at: 1.0,
            open_at: 0.0,
            leaving: None,
            shown: View::Ready,
            away: false,
            blob_at: 0.0,
            begun: false,
            blank: false,
            high: 60.0,
            fill: 1.0,
            turn: 0.0,
            spin: 0.0,
            heard_at: Instant::now(),
        }
    }

    fn say(&mut self, text: impl Into<String>, good: bool) {
        self.said = Some((text.into(), good, Instant::now()));
    }

    fn hear(&mut self, m: Msg) {
        // There's something to read or to answer, so the blob becomes the bar again.
        if matches!(m, Msg::Shown | Msg::Task(Event::Ask(_) | Event::Paused | Event::Done(_) | Event::Stopped(_) | Event::Failed(_))) {
            shell::come_home();
        }
        match m {
            Msg::Shown => {
                self.hide_first = false;
                (self.tries, self.again) = (0, None);
                self.focus = true;
                // Opened by its shortcut, so whatever comes next is for it.
                self.awake_until = Instant::now() + Duration::from_secs(10);
                self.size = (0, 0);
                self.fresh.1 = Instant::now();
                if matches!(self.view, View::Settings | View::MaySee(_)) {
                    self.view = View::Ready;
                }
                self.connect();
                // Offer it once. After that, only when it would have helped.
                if self.saved.ai == 0 && !self.saved.offered && matches!(self.view, View::Ready) && serene_ai::server::folder().is_none() {
                    self.view = View::Offer;
                    self.saved.offered = true;
                    let _ = self.saved.save();
                } else if self.saved.listen
                    && matches!(self.view, View::Ready)
                    && self.input.is_empty()
                    && !self.mic
                    && self.progress.is_none()
                    && self.can_hear()
                {
                    // The keyboard stays here until somebody talks, so typing still works.
                    self.listen();
                }
            }
            Msg::Getting(n) => self.heard_download(n),
            Msg::Hidden => self.stop_listening(),
            Msg::Remind(text) => {
                // In the middle of something, it comes with the result of that.
                if self.ctl.phase() != serene_core::Phase::Idle || self.interrupted {
                    self.late.push(text);
                    return;
                }
                shell::come_home();
                shell::show_bar_quietly(self.hwnd);
                let t = format!("Reminder: {text}");
                self.aloud(&t);
                self.view = self.rest();
                self.say(t, true);
            }
            Msg::SignedIn => {
                self.hide_first = false;
                self.signed_in();
            }
            Msg::Voice(turn, h) if self.voice.as_ref().is_some_and(|v| v.turn == turn) => match h {
                Heard::Level(l) => {
                    self.heard_at = Instant::now();
                    self.levels.push_back(l);
                    if self.levels.len() > WAVE {
                        self.levels.pop_front();
                    }
                    if let View::Listening(old) = self.view {
                        let old = old.max(0.0);
                        self.view = View::Listening(old + (l - old) * 0.35);
                    }
                }
                // While it learns the voice, that screen stays, and shows what it hears.
                Heard::Started if matches!(self.view, View::Learn(_)) => self.so_far.clear(),
                Heard::SoFar(words) if matches!(self.view, View::Learn(_)) => self.so_far = words,
                Heard::Missed | Heard::Working if matches!(self.view, View::Learn(_)) => {}
                Heard::Started => {
                    self.began = Some((Instant::now(), shell::last_front()));
                    // With a question open, this may be the answer.
                    let phase = self.ctl.phase();
                    if phase == Phase::Asking {
                        return;
                    }
                    // What they said just before this still counts.
                    if self.run_at.is_some() {
                        self.submit();
                        if self.run_at.take().is_some() {
                            self.queue.push_back(std::mem::take(&mut self.input));
                        }
                    }
                    self.said = None;
                    self.so_far.clear();
                    self.warm();
                    // It waits until it's clear what they said.
                    if self.ctl.phase() != Phase::Idle {
                        self.ctl.hold();
                        self.view = View::Listening(0.0);
                        return;
                    }
                    self.input.clear();
                    self.view = View::Listening(0.0);
                    shell::give_back(self.hwnd);
                }
                Heard::SoFar(_) if !matches!(self.view, View::Listening(_) | View::Hearing) => {}
                // A worse guess never replaces a fuller one, so the words don't jump about.
                Heard::SoFar(words) => {
                    let count = |t: &str| t.split_whitespace().count();
                    if count(&words) + 1 >= count(&self.so_far) {
                        self.so_far = words;
                    }
                }
                Heard::Working if matches!(self.view, View::Listening(_)) => self.view = View::Hearing,
                Heard::Working => {}
                Heard::Words { text: mut words, clear, also } => {
                    let phase = self.ctl.phase();
                    if phase == Phase::Asking {
                        // What was said before the question came up isn't an answer to it.
                        if let (View::Asking(q, since), Some((began, _))) = (&self.view, self.began) {
                            match spoken_answer(&words, q) {
                                Some(yes) if clear && began > *since => self.ctl.answer(yes),
                                // The rest of the request, said just as the question came up.
                                None if clear && began < *since + Duration::from_secs(5) && self.ctl.add(&words) => self.ctl.answer(false),
                                _ => {}
                            }
                        }
                        return;
                    }
                    // Only what starts with its name is for Serene, unless they were just talking
                    // to it, or something is going on.
                    if self.saved.wake && phase == Phase::Idle && Instant::now() > self.awake_until && self.run_at.is_none() {
                        match serene_core::spoken::after_wake(&words, &self.saved.wake_word) {
                            Some(rest) if rest.trim().is_empty() => {
                                self.awake_until = Instant::now() + Duration::from_secs(8);
                                self.so_far.clear();
                                self.view = View::Listening(0.0);
                                self.aloud("Yes?");
                                return;
                            }
                            Some(rest) => words = rest,
                            None => {
                                crate::history::note(&format!("ignored, without “{}” first: “{words}”", self.saved.wake_word));
                                self.so_far.clear();
                                self.view = self.rest();
                                // Somebody who doesn't know yet thinks it's broken. Later it's
                                // only other people talking, and that must stay quiet.
                                if clear && self.told_wake < 3 {
                                    self.told_wake += 1;
                                    self.say(format!("Say “{}” first, or turn the wake word off in the settings.", self.saved.wake_word), true);
                                }
                                return;
                            }
                        }
                    }
                    // A soft voice works, but it can't disturb a task.
                    if !clear && (phase != Phase::Idle || self.run_at.is_some()) {
                        return;
                    }
                    self.so_far.clear();
                    let mut words = parts::unlinked(&words).to_string();
                    // The AI at work hears the rest of the sentence before it does anything.
                    if phase != Phase::Idle && parts::talk(&words) == Talk::Next && !words.trim_end_matches('.').eq_ignore_ascii_case(self.asked.trim_end_matches('.')) && self.ctl.add(&words) {
                        crate::history::note(&format!("  also said: “{words}”"));
                        self.doing = format!("Also: {words}");
                        return self.go_on();
                    }
                    if let Some(whole) = self.goes_on(&words) {
                        if phase != Phase::Idle {
                            return self.instead(whole);
                        }
                        words = whole;
                    }
                    if phase != Phase::Idle {
                        return self.meanwhile(words);
                    }
                    let now = serene_core::whole_command(&words) || self.again(&words).is_some();
                    self.view = View::Ready;
                    self.focus = true;
                    self.also = also.map(|a| (words.trim().to_string(), a));
                    self.input = words;
                    // Soft words may not be for Serene, so those show for a moment first.
                    if now || clear {
                        return self.submit();
                    }
                    self.run_at = Some(Instant::now() + HEARD);
                }
                Heard::Missed if self.ctl.phase() != Phase::Idle => self.go_on(),
                Heard::Missed => {
                    self.began = None;
                    if matches!(self.view, View::Listening(_) | View::Hearing) {
                        self.so_far.clear();
                        self.view = self.rest();
                        self.say("I didn’t catch that. Try again?", false);
                    }
                }
                Heard::Learned(n, text) if n < 3 => {
                    self.learn_heard = Some((text, true));
                    self.so_far.clear();
                    self.view = View::Learn(n);
                }
                Heard::TooShort(text) => {
                    self.learn_heard = Some((text, false));
                    self.so_far.clear();
                }
                Heard::Learned(..) => {
                    self.learn_heard = None;
                    self.saved.only_me = true;
                    self.keep();
                    self.view = View::Settings;
                    self.say("Done. From now on, only your voice counts.", true);
                }
                // Nothing is done. The notch only gets small again.
                Heard::Stranger(words) => {
                    // Only when it was meant for Serene: its name came first, or the bar was
                    // listening. A TV or people nearby must not make it talk all the time.
                    let meant = if self.saved.wake {
                        serene_core::spoken::after_wake(&words, &self.saved.wake_word).is_some()
                    } else {
                        matches!(self.view, View::Listening(_) | View::Hearing)
                    };
                    let lately = self.told_stranger.is_some_and(|t| t.elapsed() < Duration::from_secs(30));
                    if meant && !lately {
                        self.told_stranger = Some(Instant::now());
                        let said = match serene_core::spoken::language(&words) {
                            "Malayalam" => "ഈ ശബ്ദം എനിക്ക് തിരിച്ചറിയാനാവുന്നില്ല.",
                            "Hindi" => "मैं इस आवाज़ को नहीं पहचानती।",
                            _ => "I don't recognise this voice.",
                        };
                        crate::history::note(&format!("not the owner's voice: “{words}”"));
                        // Heard even with talking back off, or nobody would know why.
                        if let Some(v) = &self.voice {
                            v.aloud(said);
                        }
                        self.say(said, false);
                        return;
                    }
                    self.so_far.clear();
                    if matches!(self.view, View::Listening(_) | View::Hearing) {
                        self.view = self.rest();
                    }
                }
                Heard::Muted => self.say("I hear no sound at all. If you’re talking, check that your microphone is on.", false),
                Heard::Failed(why) => {
                    self.stop_listening();
                    if self.tries > 0 {
                        self.tries -= 1;
                        self.again = Some(Instant::now() + Duration::from_secs(10));
                        return;
                    }
                    self.say(why, false);
                }
            },
            Msg::Voice(..) => {}
            Msg::Task(e) if self.interrupted => {
                if matches!(e, Event::Done(_) | Event::Stopped(_) | Event::Failed(_)) {
                    self.interrupted = false;
                    // A correction goes first. It's waiting in the box.
                    if self.run_at.is_none() {
                        self.next();
                    }
                }
            }
            Msg::Task(Event::Step { n, total, text }) => {
                self.step = (n, total);
                self.doing.clone_from(&text);
                self.view = View::Working(text);
            }
            Msg::Task(Event::Ask(q)) => {
                self.keyed = Instant::now();
                self.aloud(&q.title);
                self.view = View::Asking(q, self.keyed)
            }
            Msg::Task(Event::Paused) => self.view = View::Paused,
            Msg::Task(Event::Done(t)) => {
                self.finished(t, true);
                self.next();
            }
            Msg::Task(Event::Stopped(t)) => {
                self.queue.clear();
                self.finished(t, true)
            }
            // What comes next usually needs what just failed.
            Msg::Task(Event::Failed(t)) => {
                let left: Vec<String> = self.queue.drain(..).map(|q| format!("“{q}”")).collect();
                self.finished(if left.is_empty() { t } else { format!("{t} So I didn’t do {}.", left.join(" or ")) }, false)
            }
            Msg::Signal(s) => {
                match s {
                    Signal::ShortcutTaken(i) => {
                        self.say(format!("Another app uses {}. Pick a different one in the settings.", SHORTCUTS[i].0), false);
                    }
                    Signal::StopListening => {
                        self.stop_listening();
                        self.say("Stopped listening.", true);
                    }
                    Signal::Settings => self.settings(),
                    _ => {}
                }
            }
        }
    }

    fn connect(&self) {
        if self.saved.ai > 0 && self.ctl.phase() == Phase::Idle {
            let _ = self.jobs.send(Work::Connect(self.saved.ai));
        }
    }

    fn settings(&mut self) {
        if self.ctl.phase() != Phase::Idle {
            return self.say("Let me finish this first.", false);
        }
        self.stop_listening();
        shell::show_bar(self.hwnd, true);
        (self.view, self.said, self.over) = (View::Settings, None, None);
        (self.login, self.more) = (login::is_on(login::NAME), false);
    }

    /// Keeps what was just chosen. Tests never touch the real file.
    fn keep(&mut self) {
        self.chosen.store(self.saved.ai, SeqCst);
        if !cfg!(test) && self.saved.save().is_err() {
            self.say("I couldn’t save that choice. It lasts until you quit.", false);
        }
    }

    fn pick_ai(&mut self, i: usize) {
        self.said = None;
        if i == shell::OLLAMA && i != self.saved.ai {
            // Nothing leaves this PC, so there's nothing to allow. Only a model to pick.
            self.find_models();
        } else if i > 0 && i != self.saved.ai {
            self.view = View::MaySee(i);
        } else {
            self.saved.ai = i;
            self.keep();
        }
    }

    fn may_see(&mut self, i: usize) {
        self.saved.ai = i;
        self.view = View::Settings;
        self.keep();
        self.connect();
        if smart::key_name(i).is_some_and(|k| secret::load(k).is_none()) {
            self.ask_key(i);
        }
    }

    /// Asks Ollama what it has, away from the bar, and shows that.
    fn find_models(&mut self) {
        self.view = View::Models;
        *self.models.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (put, ctx) = (self.models.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let all = serene_ai::online::models();
            *put.lock().unwrap_or_else(|e| e.into_inner()) = Some(all);
            ctx.request_repaint();
        });
    }

    fn use_model(&mut self, name: &str) {
        (self.saved.ollama, self.saved.ai) = (name.into(), shell::OLLAMA);
        *serene_ai::online::MODEL.lock().unwrap_or_else(|e| e.into_inner()) = name.into();
        self.view = View::Settings;
        self.keep();
        self.connect();
    }

    fn choices(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        row(ui, "AI", |_| {});
        ui.add_space(2.0);
        for from in [0, 3] {
            ui.horizontal(|ui| {
                ui.add_space(SIDE);
                let w = (ui.available_width() - 6.0 - 16.0) / 3.0;
                for i in from..(from + 3).min(shell::AIS.len()) {
                    if tile(ui, shell::AIS[i], w, i == self.saved.ai).clicked() {
                        self.pick_ai(i);
                    }
                }
            });
            ui.add_space(8.0);
        }
        if smart::key_name(self.saved.ai).is_some() {
            let i = self.saved.ai;
            row(ui, &format!("{} API key", shell::AIS[i]), |ui| {
                if pill(ui, "Change", GREY, Color32::WHITE, false).clicked() {
                    self.ask_key(i);
                }
            });
        }
        if self.saved.ai == shell::ANTIGRAVITY {
            use serene_ai::antigravity::{account, Account};
            let now = account();
            row(ui, "Google account", |ui| {
                if now != Account::Out {
                    ui.label(RichText::new(if now == Account::In { "Signed in" } else { "Checking…" }).size(15.0).color(SOFT));
                    // The answer comes from the program, not from a click.
                    if now == Account::Unknown {
                        ui.ctx().request_repaint_after(Duration::from_millis(400));
                    }
                    return;
                }
                if pill(ui, "Sign in", GREY, Color32::WHITE, false).clicked() {
                    if serene_ai::antigravity::sign_in() {
                        self.say("Sign in in the window that opened. Then ask me again.", true);
                    } else {
                        self.say("Antigravity needs Google’s Antigravity CLI. Install it from antigravity.google first.", false);
                    }
                }
            });
        }
        if self.saved.ai == shell::OLLAMA {
            let now: String = if self.saved.ollama.is_empty() { "Choose".into() } else { self.saved.ollama.chars().take(26).collect() };
            row(ui, "Ollama model", |ui| {
                if pill(ui, &now, GREY, Color32::WHITE, false).on_hover_text("Change").clicked() {
                    self.find_models();
                }
            });
        }
        if self.saved.ai > 0 && switch(ui, "Never send pictures", self.saved.no_pictures) {
            self.saved.no_pictures = !self.saved.no_pictures;
            self.keep();
        }
        if self.saved.ai > 0 && switch(ui, "Learn what works in my apps", self.saved.learn) {
            self.saved.learn = !self.saved.learn;
            serene_core::memory::LEARN.store(self.saved.learn, SeqCst);
            self.keep();
        }
        row(ui, "Ask me before", |ui| {
            if let Some(i) = segments(ui, "Ask me before", &["Risky steps", "Every step"], self.saved.ask_always as usize) {
                self.saved.ask_always = i == 1;
                self.keep();
            }
        });
        row(ui, "Shortcut", |ui| {
            if pill(ui, SHORTCUTS[self.saved.shortcut].0, GREY, Color32::WHITE, false).on_hover_text("Change").clicked() {
                self.more = !self.more;
            }
        });
        if self.more {
            ui.add_space(4.0);
            for two in [0, 2] {
                ui.horizontal(|ui| {
                    ui.add_space(SIDE);
                    let w = (ui.available_width() - 6.0 - 8.0) / 2.0;
                    for i in two..two + 2 {
                        if tile(ui, SHORTCUTS[i].0, w, i == self.saved.shortcut).clicked() {
                            (self.saved.shortcut, self.more, self.said) = (i, false, None);
                            if let Some(s) = self.shell {
                                s.shortcut(i);
                            }
                            self.keep();
                        }
                    }
                });
                ui.add_space(8.0);
            }
        }
        // Only these are listened for and answered in, so it can't take one for another.
        row(ui, "Languages", |_| {});
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(SIDE);
            let w = (ui.available_width() - 6.0 - 16.0) / 3.0;
            for (i, name) in ["English", "Malayalam", "Hindi"].into_iter().enumerate() {
                let on = self.saved.languages[i];
                // One of them always stays on.
                if tile_as(ui, name, w, on, Role::CheckBox).clicked() && !(on && self.saved.languages.iter().filter(|l| **l).count() == 1) {
                    self.saved.languages[i] = !on;
                    self.keep();
                    self.use_languages();
                }
            }
        });
        ui.add_space(8.0);
        // Only the files can be missing.
        if self.saved.tongue() < 2 && self.progress.is_none() {
            row(ui, "Malayalam and Hindi speech", |ui| {
                if pill(ui, "Add", GREY, Color32::WHITE, false).clicked() {
                    self.view = View::GetSpeech(2);
                }
            });
        }
        if switch(ui, "Listen when the bar opens", self.saved.listen) {
            self.saved.listen = !self.saved.listen;
            self.keep();
        }
        if switch(ui, "Talk back", self.saved.talk) {
            self.saved.talk = !self.saved.talk;
            serene_core::ALOUD.store(self.saved.talk, SeqCst);
            self.keep();
            // The English voice comes with Windows. The others can still be missing.
            if !self.saved.talk {
                self.hush();
            } else if self.saved.tongue() > 0 && serene_ai::mouth::folder().is_none() && self.progress.is_none() {
                self.view = View::GetSpeech(3);
            } else {
                self.aloud("I’ll read my answers out loud.");
            }
        }
        // A voice for each language they speak.
        if self.saved.talk {
            for (l, name) in ["English voice", "Malayalam voice", "Hindi voice"].into_iter().enumerate() {
                if !self.saved.languages[l] || crate::voice::voices()[l].len() < 2 {
                    continue;
                }
                let now = crate::voice::in_use(&self.saved.voices[l], l);
                row(ui, name, |ui| {
                    if pill(ui, &now, GREY, Color32::WHITE, false).on_hover_text("Change").clicked() {
                        self.view = View::Voices(l);
                    }
                });
            }
        }
        if self.saved.talk && serene_ai::tonic::folder().is_none() && self.progress.is_none() {
            row(ui, "Better English and Hindi voice", |ui| {
                if pill(ui, "Add", GREY, Color32::WHITE, false).clicked() {
                    self.view = View::GetSpeech(4);
                }
            });
        }
        if switch(ui, "Wake word", self.saved.wake) {
            self.saved.wake = !self.saved.wake;
            self.told_wake = 0;
            self.keep();
        }
        if self.saved.wake {
            row(ui, "Say first", |ui| {
                let before = self.saved.wake_word.clone();
                ui.add(TextEdit::singleline(&mut self.saved.wake_word).desired_width(150.0).char_limit(24).hint_text("Serene"));
                if self.saved.wake_word != before {
                    self.keep();
                }
            });
        }
        if switch(ui, "Only my voice", self.saved.only_me) {
            if self.saved.only_me {
                self.saved.only_me = false;
                if let Some(v) = &self.voice {
                    v.only_me(false);
                }
                self.keep();
            } else if serene_ai::voiceid::folder().is_none() {
                self.view = View::GetSpeech(5);
            } else if serene_ai::voiceid::prints().is_some() {
                self.saved.only_me = true;
                if let Some(v) = &self.voice {
                    v.only_me(true);
                }
                self.keep();
            } else {
                self.start_learning();
            }
        }
        if self.saved.only_me {
            row(ui, "Your voice", |ui| {
                if pill(ui, "Learn again", GREY, Color32::WHITE, false).clicked() {
                    self.start_learning();
                }
            });
        }
        if switch(ui, "Smooth animations", !self.still) {
            self.saved.smooth = Some(self.still);
            shell::set_motion(self.saved.smooth);
            self.still = !self.still;
            self.keep();
        }
        if switch(ui, "Start with Windows", self.login) {
            let on = !self.login;
            self.login = login::set(login::NAME, on) == on;
            if self.login != on {
                self.say("Windows didn’t let me change that.", false);
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if pill(ui, "Quit Serene", Color32::TRANSPARENT, SOFT, false).clicked() {
                if let Some(s) = self.shell {
                    s.quit();
                }
            }
        });
        ui.add_space(2.0);
    }

    /// The key is typed here and goes straight to Windows Credential Manager.
    fn ask_key(&mut self, which: usize) {
        self.key_for = which;
        if self.ctl.phase() != Phase::Idle {
            return self.say("Let me finish this first.", false);
        }
        self.stop_listening();
        shell::show_bar(self.hwnd, true);
        (self.view, self.focus, self.said) = (View::Key, true, None);
        self.key.clear();
        self.pasting = None;
    }

    fn save_key(&mut self) {
        let key = std::mem::take(&mut self.key);
        (self.view, self.focus) = (View::Ready, true);
        match key.trim() {
            "" => {}
            k if self.key_for == shell::CLAUDE && !k.starts_with("sk-ant-") || k.contains(char::is_whitespace) || k.len() < 20 => {
                self.view = View::Key;
                self.say(if self.key_for == shell::CLAUDE { "That isn’t an Anthropic API key. They start with sk-ant-." } else { "That isn’t a Google API key. Make one in Google AI Studio, and copy all of it." }, false);
            }
            k => match secret::save(smart::key_name(self.key_for).unwrap_or(smart::KEY), k) {
                Ok(()) if self.saved.ai == self.key_for => self.say("Saved. Ask for anything.", true),
                Ok(()) => self.say(format!("Saved. Choose {} in the settings to use it.", shell::AIS[self.key_for]), true),
                Err(why) => self.say(why, false),
            },
        }
    }

    fn heard_download(&mut self, n: News) {
        match n {
            News::Here(here) => {
                if let Some(p) = &mut self.progress {
                    p.here = here;
                    p.first.get_or_insert((here, Instant::now()));
                }
            }
            News::Ready if self.progress.is_some_and(|p| p.tongue > 0) => {
                let tongue = self.progress.take().map_or(0, |p| p.tongue);
                if tongue == 5 {
                    return self.start_learning();
                }
                if tongue == 4 {
                    self.aloud("This is my new voice.");
                    return self.say("The new voice is ready.", true);
                }
                if tongue == 3 {
                    self.aloud("ഇനി ഞാൻ ഉറക്കെ സംസാരിക്കാം. अब मैं बोल सकती हूँ।");
                    return self.say("The voices are ready.", true);
                }
                if let Some(v) = &self.voice {
                    v.speak(self.saved.tongue().max(tongue));
                }
                self.say("Ready. Speak English, മലയാളം or हिन्दी, or mix them.", true);
            }
            News::Ready => {
                self.progress = None;
                self.say("Local AI is ready. Ask for anything.", true);
            }
            News::Stopped if self.progress.is_some_and(|p| p.tongue > 0) => {
                self.progress = None;
                self.say("Download stopped. Press Add in the settings to carry on.", true)
            }
            News::Stopped => {
                self.progress = None;
                self.say("Download stopped. Type “get local ai” to carry on.", true);
            }
            News::Failed(why) => {
                self.progress = None;
                self.say(why, false);
            }
        }
    }

    fn finished(&mut self, mut text: String, good: bool) {
        for late in self.late.drain(..) {
            text = format!("{text} Reminder: {late}").trim().into();
        }
        self.ended = Instant::now();
        // A follow-up needs no wake word.
        self.awake_until = Instant::now() + Duration::from_secs(8);
        if !good {
            self.last = None;
        }
        self.view = self.rest();
        self.focus = true;
        // Nothing to tell, so the notch only gets small again.
        if text.is_empty() {
            self.said = None;
        } else {
            self.aloud(&text);
            self.say(text, good);
        }
    }

    /// Reads this out, if they turned that on.
    fn aloud(&self, text: &str) {
        if let Some(v) = self.voice.as_ref().filter(|_| self.saved.talk) {
            v.aloud(text);
        }
    }

    fn hush(&self) {
        if let Some(v) = &self.voice {
            v.hush();
        }
    }

    /// Somebody said this while a task was running.
    fn meanwhile(&mut self, words: String) {
        match parts::talk(&words) {
            Talk::Stop => {
                self.queue.clear();
                self.ctl.stop();
                self.go_on();
            }
            Talk::Instead => self.instead(words),
            Talk::Next => {
                // Saying the same thing again is only impatience.
                let same = |a: &str| a.trim_end_matches('.').eq_ignore_ascii_case(words.trim_end_matches('.'));
                if !same(self.queue.back().unwrap_or(&self.asked)) && self.queue.len() < 8 {
                    self.queue.push_back(words);
                }
                self.go_on();
            }
        }
    }

    /// Drops what's going on for this.
    fn instead(&mut self, words: String) {
        self.queue.clear();
        self.ctl.stop();
        self.ctl.release();
        self.interrupted = true;
        (self.view, self.focus, self.input) = (View::Ready, true, words);
        self.run_at = Some(Instant::now() + Duration::from_millis(40));
    }

    /// “Search for cheap flights”, a breath, “to London”: the whole sentence.
    /// Only while nothing was typed or clicked that would be done twice.
    fn goes_on(&self, words: &str) -> Option<String> {
        let soon = self.asked_at.zip(self.began).is_some_and(|(asked, (began, _))| began < asked + SAME);
        let (steps, _) = self.last.as_ref()?;
        let again = |c: &Command| match c {
            Command::Search { .. } | Command::Inside { .. } => true,
            Command::Visit { address, .. } => !serene_core::site::is_draft(address),
            _ => false,
        };
        (soon && self.queue.is_empty() && parts::continues(words) && steps.iter().all(again)).then(|| {
            let mut c = words.chars();
            let first = c.next().map(|f| f.to_lowercase().to_string()).unwrap_or_default();
            format!("{} {first}{}", self.asked.trim_end_matches('.'), c.as_str())
        })
    }

    /// Whichever AI is chosen gets ready while they're still talking.
    fn warm(&mut self) {
        if self.ctl.phase() == Phase::Idle && self.warmed.is_none_or(|t| t.elapsed() > Duration::from_secs(45)) {
            self.warmed = Some(Instant::now());
            let _ = self.jobs.send(Work::Connect(self.saved.ai));
        }
    }

    /// Back to the task that waited while somebody talked.
    fn go_on(&mut self) {
        self.so_far.clear();
        self.ctl.release();
        if matches!(self.view, View::Listening(_) | View::Hearing) {
            self.view = View::Working(self.doing.clone());
        }
    }

    /// Starts what was said while the last task ran.
    fn next(&mut self) {
        while let Some(next) = self.queue.pop_front() {
            (self.input, self.began, self.follows) = (next, None, true);
            self.submit();
            if self.ctl.phase() != Phase::Idle || self.run_at.is_some() {
                return;
            }
        }
    }

    /// What's on show with nothing going on.
    fn rest(&self) -> View {
        if self.mic {
            View::Listening(0.0)
        } else {
            View::Ready
        }
    }

    fn submit(&mut self) {
        self.run_at = None;
        self.hush();
        let text = self.input.trim().to_string();
        self.focus = true;
        self.said = None;
        self.view = self.rest();
        match text.to_lowercase().trim_end_matches(['?', '.']) {
            "" => return,
            "stop listening" | "stop the microphone" | "turn off the microphone" if self.mic => {
                self.input.clear();
                self.stop_listening();
                return self.say("Stopped listening.", true);
            }
            "help" | "what can you do" | "what can i say" => {
                self.view = View::Help;
                self.input.clear();
                return;
            }
            "get local ai" | "download local ai" | "set up local ai" | "install local ai" => {
                self.input.clear();
                if serene_ai::server::folder().is_some() && serene_ai::whisper::folder().is_some() {
                    return self.say("Local AI is already here.", true);
                }
                if self.progress.is_none() {
                    self.stop_listening();
                    self.view = View::Offer;
                }
                return;
            }
            "stop" | "cancel" => {
                self.input.clear();
                if self.progress.is_some() {
                    return self.stop_download();
                }
                return self.say(if self.mic { "Stopped. I’m still listening." } else { "Nothing is running." }, true);
            }
            _ => {}
        }
        let mut steps = self.again(&text).or_else(|| parse(&text)).unwrap_or_default();
        let ai = self.saved.ai;
        let mut guess = vec![];
        // After “send an email to Sam”, words are for the message, and the AI finds that box.
        let drafting = self.last.as_ref().is_some_and(|(s, t)| t.elapsed() < Duration::from_secs(300) && matches!(s.last(), Some(Command::Visit { address, .. }) if serene_core::site::is_draft(address)));
        let writes = steps.iter().any(|s| matches!(s, Command::Type(_)));
        if ai > 0 && (!smart::at_once(&steps, &text) || (drafting && writes)) {
            guess = std::mem::take(&mut steps);
        }
        if drafting {
            guess.clear();
        }
        if steps.is_empty() && ai == 0 && serene_ai::server::folder().is_none() {
            if self.progress.is_some() {
                return self.say("I need the local AI for that. It’s still downloading.", false);
            }
            self.stop_listening();
            self.view = View::Offer;
            return;
        }
        if !self.ctl.begin() {
            // The task you spoke over is still stopping.
            if self.mic {
                self.view = View::Ready;
                self.run_at = Some(Instant::now() + Duration::from_millis(40));
            }
            return;
        }
        // Words go to the window you were using when you started to say them. If
        // another one is in front by then, nothing is typed.
        let types = steps.iter().any(|s| matches!(s, Command::Type(_))) || (steps.is_empty() && serene_core::assist::wants_typing(&text));
        let target = self.began.take().filter(|_| types).map_or_else(shell::last_front, |(_, w)| w);
        let mode = if self.saved.ask_always { AskMode::Always } else { AskMode::WhenItMatters };
        self.last = Some((steps.clone(), Instant::now()));
        self.step = (1, steps.len());
        self.doing = steps.first().map_or("Thinking".into(), |s| s.doing());
        self.view = View::Working(self.doing.clone());
        self.input.clear();
        self.asked.clone_from(&text);
        self.asked_at = Some(Instant::now());
        let follows = std::mem::take(&mut self.follows);
        // Not if they changed the words since.
        let also = self.also.take().filter(|(t, _)| *t == text).map(|(_, a)| a);
        if self.jobs.send(Work::Do(Job { request: text, steps, guess, target, mode, ai, pictures: !self.saved.no_pictures, follows, also })).is_err() {
            self.ctl.end();
            self.finished("Serene needs a restart. Quit it in the settings and open it again.".into(), false);
        }
    }

    fn again(&self, text: &str) -> Option<Vec<serene_core::Command>> {
        let (steps, when) = self.last.as_ref()?;
        (when.elapsed() < AGAIN).then(|| serene_core::repeat(text, steps)).flatten()
    }

    fn can_hear(&self) -> bool {
        Self::has(self.saved.tongue())
    }

    fn has(tongue: usize) -> bool {
        match tongue {
            0 => serene_ai::whisper::folder().is_some(),
            1 => serene_ai::malayalam::folder().is_some(),
            _ => serene_ai::malayalam::both().is_some(),
        }
    }

    /// The languages chosen in the settings count from now on.
    fn use_languages(&mut self) {
        let mask = self.saved.spoken();
        serene_core::spoken::CHOSEN.store(mask % 7, SeqCst);
        if let Some(v) = &self.voice {
            v.languages(mask);
            v.speak(self.saved.tongue());
        }
        // Listening the other way starts again, so nothing said is lost after this.
        if self.mic {
            self.stop_listening();
            self.listen();
            self.view = View::Settings;
        }
    }

    /// Three sentences, and then only this voice counts.
    fn start_learning(&mut self) {
        (self.learn_heard, self.so_far) = (None, String::new());
        if !self.mic {
            self.listen();
        }
        if let Some(v) = &self.voice {
            v.learn();
        }
        self.view = View::Learn(0);
    }

    /// Windows started it: the small bar shows, without taking the keyboard, and it
    /// listens for its name if that's what they chose.
    fn signed_in(&mut self) {
        self.size = (0, 0);
        self.fresh.1 = Instant::now();
        self.tries = 6;
        self.wait_for_name();
    }

    /// Only with the wake word on: without it, everything said in the room would count.
    fn wait_for_name(&mut self) {
        if self.saved.wake && !self.mic && matches!(self.view, View::Ready) && self.input.is_empty() && self.can_hear() {
            self.listen();
        }
    }

    fn listen(&mut self) {
        self.so_far.clear();
        self.run_at = None;
        self.said = None;
        if !self.can_hear() {
            if self.progress.is_some() {
                return self.say("Voice is still downloading.", false);
            }
            self.view = match self.saved.tongue() {
                0 => View::Offer,
                t => View::GetSpeech(t),
            };
            return;
        }
        if let Some(v) = &mut self.voice {
            v.start();
            (self.mic, self.began) = (true, None);
            self.levels.clear();
            self.input.clear();
            self.view = View::Listening(-1.0);
            if let Some(s) = &self.shell {
                s.listening(true);
            }
        }
    }

    /// Turns the microphone off. Nothing that was said gets used.
    fn stop_listening(&mut self) {
        self.run_at = None;
        // A task may be waiting for somebody to finish talking.
        if self.ctl.phase() != Phase::Idle {
            self.go_on();
        }
        if std::mem::take(&mut self.mic) {
            if let Some(v) = &mut self.voice {
                v.stop();
            }
            if let Some(s) = &self.shell {
                s.listening(false);
            }
            self.began = None;
            self.so_far.clear();
        }
        if matches!(self.view, View::Listening(_) | View::Hearing) {
            self.view = View::Ready;
            self.focus = true;
        }
    }

    fn start_download(&mut self, tongue: usize) {
        self.view = View::Ready;
        self.focus = true;
        // What has to come changes as soon as a part is here, so it's counted once.
        let parts = coming(tongue);
        self.progress = Some(Progress { here: 0, first: None, tongue, total: serene_ai::download::total(&parts) });
        if let Some(g) = &mut self.getting {
            g.start(parts);
        }
    }

    fn stop_download(&mut self) {
        if let Some(g) = &self.getting {
            g.stop();
        }
    }

    fn ring(&self) -> Ring {
        Ring { fill: self.fill, colour: matches!(self.view, View::Asking(..) | View::Paused).then_some(AMBER), turn: self.turn }
    }

    /// Nobody is talking. It's drawn only when a new sound level comes, so
    /// nothing may keep moving by itself.
    fn calm(&self) -> bool {
        self.spoken.is_none() && matches!(self.view, View::Listening(l) if l < 0.15)
    }

    /// While it talks, the wave shows its own voice. The microphone gives no levels then.
    fn follow_voice(&mut self, ctx: &Context) {
        let Some(v) = &self.voice else { return };
        let now = v.talking();
        if now.is_some() != self.spoken.is_some() {
            self.levels.clear();
        }
        self.spoken = now;
        let Some(level) = now else { return };
        let bar = Duration::from_millis(crate::voice::MOMENT as u64);
        if self.heard_at.elapsed() >= bar {
            self.heard_at = Instant::now();
            self.levels.push_back(level);
            if self.levels.len() > WAVE {
                self.levels.pop_front();
            }
        }
        ctx.request_repaint_after(if self.still { bar } else { SLOW });
    }

    /// Moves everything that follows something else a little closer to it.
    fn follow(&mut self, ctx: &Context) {
        let (n, total) = self.step;
        // Nobody knows how many steps the AI will take, so the ring just turns.
        let done = if total == 0 { 1.0 } else { (n.saturating_sub(1) as f32 + 0.5) / total as f32 };
        let (fill, spin) = match &self.view {
            View::Ready | View::Help | View::Listening(_) if self.spoken.is_some() => (0.35 + 0.65 * self.spoken.unwrap_or(0.0), 0.35),
            View::Ready | View::Help | View::Offer | View::Key | View::Settings | View::GetSpeech(_) | View::Learn(_) | View::Voices(_) | View::Models | View::MaySee(_) => (1.0, 0.0),
            View::Listening(l) => (0.12 + 0.88 * l.max(0.0), if self.calm() { 0.0 } else { 0.35 }),
            View::Hearing => (1.0, 1.05),
            View::Working(_) => (done, 0.35),
            View::Asking(_, since) => ((1.0 - since.elapsed().as_secs_f32() / ANSWER).max(0.0), 0.0),
            View::Paused => (done, 0.0),
        };
        if self.still {
            return (self.fill, self.high, self.spin) = (fill, self.tall, 0.0);
        }
        let passed = passed(ctx);
        let mut moving = false;
        let mut to = |now: &mut f32, to: f32, speed: f32, near: f32| {
            *now += (to - *now) * (1.0 - (-speed * passed).exp());
            if (to - *now).abs() > near {
                moving = true;
            } else {
                *now = to;
            }
        };
        to(&mut self.fill, fill, 14.0, 0.02);
        to(&mut self.high, self.tall, 16.0, 0.4);
        to(&mut self.spin, spin, 8.0, 0.02);
        self.turn = (self.turn + self.spin * passed) % 1.0;
        if moving {
            ctx.request_repaint();
        }
    }

    /// Sound levels come about every 60 ms. Between them the wave slides.
    fn late(&self) -> f32 {
        if self.still || self.calm() {
            return 0.0;
        }
        (1.0 - self.heard_at.elapsed().as_secs_f32() / 0.06).max(0.0)
    }

    fn words(&self, ui: &mut Ui, title: &str, steps: bool) {
        ui.vertical(|ui| {
            // New words fade in. The ring and the buttons next to them stay.
            let (id, now) = (Id::unique("words"), ui.input(|i| i.time));
            let since = match ui.data(|d| d.get_temp::<(String, f64)>(id)) {
                Some((old, since)) if old == title => since,
                _ => {
                    ui.data_mut(|d| d.insert_temp(id, (title.to_string(), now)));
                    now
                }
            };
            let part = ((now - since) as f32 / FADE).min(1.0);
            if part < 1.0 && !self.still {
                ui.multiply_opacity(emath::easing::cubic_out(part));
                ui.ctx().request_repaint();
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let two = steps && self.step.1 > 1;
            ui.add_space(if two { 3.0 } else { 11.0 });
            ui.add(Label::new(RichText::new(title).font(semi(16.0))).wrap().selectable(false));
            if two {
                ui.add(Label::new(RichText::new(format!("Step {} of {}", self.step.0, self.step.1)).size(14.0).color(SOFT)).selectable(false));
            }
        });
    }

    fn note(ui: &mut Ui, text: &str, colour: Color32) {
        ui.horizontal_top(|ui| {
            ui.add_space(INDENT);
            ui.add(Label::new(RichText::new(text).size(15.0).color(colour)).wrap().selectable(false));
            ui.add_space(8.0);
        });
    }

    /// Yes and no, by click or by key. `None` until somebody picks one. Esc is
    /// handled where all of Esc is.
    fn choice(&mut self, ui: &mut Ui, yes: &str, no: &str, danger: bool, how: &str) -> Option<bool> {
        let (fill, ink) = if danger { (RED, Color32::from_rgb(28, 0, 2)) } else { (Color32::WHITE, Color32::BLACK) };
        let key = ui.is_enabled() && ui.input(|i| says_yes(&i.events, &mut self.keyed));
        let mut picked = None;
        // A long text above can make this wider than the bar.
        let wide = WIDTH - EDGE * 2.0 - 16.0;
        ui.allocate_ui_with_layout(vec2(wide, 38.0), Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(4.0);
            let yes = pill(ui, yes, fill, ink, false).on_hover_text("Space").clicked();
            let no = pill(ui, no, GREY, Color32::WHITE, false).on_hover_text("Esc");
            // Space on a button you moved to with Tab presses that button.
            if no.clicked() {
                picked = Some(false);
            } else if yes || (key && !no.has_focus()) {
                picked = Some(true);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new(how).size(13.0).color(SOFT)).truncate().selectable(false));
            });
        });
        ui.add_space(2.0);
        picked
    }

    fn contents(&mut self, ui: &mut Ui) {
        let view = self.view.clone();
        let wide = ui.available_width();
        let top = ui.allocate_ui_with_layout(vec2(wide, 44.0), Layout::left_to_right(Align::Min), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(46.0, 44.0), Sense::hover());
            ring::paint(ui.painter(), r.center(), 18.0, self.ring());
            ui.add_space(INDENT - 54.0);
            let right = |ui: &Ui, w: f32| vec2((ui.available_width() - w).max(60.0), 44.0);
            match &view {
                View::Ready | View::Help => {
                    let size = right(ui, 92.0);
                    let hint = self.over.unwrap_or("Ask for anything");
                    let edit = TextEdit::singleline(&mut self.input)
                        .hint_text(RichText::new(hint).size(17.0).color(SOFT))
                        .font(FontId::proportional(17.0))
                        .text_color(Color32::WHITE)
                        .frame(Frame::NONE)
                        .align(Align2::LEFT_CENTER)
                        .char_limit(2000);
                    let re = ui.add_sized(size, edit);
                    // Its own voice, until somebody types.
                    if self.spoken.is_some() && self.input.is_empty() {
                        let room = Rect::from_center_size(pos2(re.rect.right() - 66.0, re.rect.center().y), vec2(116.0, 26.0));
                        wave(ui.painter(), room, &self.levels, self.late());
                    }
                    re.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Ask for anything"));
                    if re.secondary_clicked() {
                        paste(&re);
                    }
                    if re.changed() || re.clicked() {
                        self.run_at = None;
                    }
                    if re.changed() {
                        self.said = None;
                        // Typing instead of talking.
                        self.stop_listening();
                    }
                    let enter = re.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if std::mem::take(&mut self.focus) {
                        re.request_focus();
                        // Carry on from the end of whatever is there.
                        if let Some(mut s) = TextEdit::load_state(ui.ctx(), re.id) {
                            let end = text::CCursor::new(self.input.chars().count());
                            s.cursor.set_char_range(Some(text::CCursorRange::one(end)));
                            s.store(ui.ctx(), re.id);
                        }
                    }
                    let typed = !self.input.trim().is_empty();
                    let (mut menu, mut go) = (None, None);
                    ui.add_space(-2.0);
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        menu = Some(menu_button(ui));
                    });
                    ui.add_space(-2.0);
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        go = Some(main_button(ui, typed));
                    });
                    let (menu, go) = (menu.unwrap(), go.unwrap());
                    let settled = self.ended.elapsed() > Duration::from_millis(500);
                    self.over = if menu.hovered() {
                        Some("Settings")
                    } else if go.hovered() {
                        Some("Talk to Serene")
                    } else {
                        None
                    };
                    if menu.clicked() && settled {
                        self.settings();
                    }
                    if enter || go.clicked() && settled {
                        if typed {
                            self.began = None;
                            self.submit();
                        } else {
                            self.listen();
                            shell::give_back(self.hwnd);
                        }
                    }
                }
                View::Key => {
                    let size = right(ui, 76.0);
                    let edit = TextEdit::singleline(&mut self.key)
                        .password(true)
                        .hint_text(RichText::new(if self.key_for == shell::CLAUDE { "Paste your Anthropic API key" } else { "Paste your Gemini API key" }).size(17.0).color(SOFT))
                        .font(FontId::proportional(17.0))
                        .text_color(Color32::WHITE)
                        .frame(Frame::NONE)
                        .align(Align2::LEFT_CENTER)
                        .char_limit(400);
                    let re = ui.add_sized(size, edit);
                    re.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "API key"));
                    let enter = re.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if std::mem::take(&mut self.focus) {
                        re.request_focus();
                    }
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        let typed = !self.key.trim().is_empty();
                        let clicked = pill(ui, if typed { "Save" } else { "Paste" }, Color32::WHITE, Color32::BLACK, false).clicked();
                        if re.secondary_clicked() || (clicked && !typed) {
                            self.said = None;
                            paste(&re);
                            // Still empty after this, so there was no text to paste.
                            self.pasting = Some(Instant::now());
                        } else if clicked || enter {
                            self.save_key();
                        }
                        if typed {
                            self.pasting = None;
                        } else if self.pasting.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) {
                            self.pasting = None;
                            self.say("There’s no copied text. Copy the key first, then press Paste.", false);
                        } else if self.pasting.is_some() {
                            ui.ctx().request_repaint_after(Duration::from_millis(50));
                        }
                    });
                }
                View::Working(text) => {
                    let size = right(ui, 96.0);
                    ui.allocate_ui(size, |ui| {
                        ui.set_width(size.x);
                        self.words(ui, text, true)
                    });
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        if pill(ui, "Stop", Color32::WHITE, Color32::BLACK, true).clicked() {
                            self.stop_listening();
                            self.ctl.stop();
                        }
                    });
                }
                View::Asking(q, _) => self.words(ui, &q.title, true),
                View::Listening(_) | View::Hearing => {
                    let on = matches!(view, View::Listening(_));
                    let mut size = right(ui, 70.0);
                    if on {
                        let room = Rect::from_min_size(pos2(ui.cursor().left() + size.x - 128.0, ui.cursor().top() + 9.0), vec2(116.0, 26.0));
                        wave(ui.painter(), room, &self.levels, self.late());
                        size.x -= 136.0;
                    }
                    ui.allocate_ui(size, |ui| {
                        ui.set_width(size.x);
                        self.words(ui, match view {
                            View::Listening(_) if self.spoken.is_some() => "Talking",
                            View::Listening(l) if l < 0.0 => "One moment",
                            View::Listening(_) => "I’m listening",
                            _ => "Working out what you said",
                        }, false)
                    });
                    if on {
                        ui.add_space(128.0);
                    }
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        if pill(ui, "Stop", Color32::WHITE, Color32::BLACK, false).on_hover_text("Esc").clicked() {
                            // While it talks, that stops too.
                            self.hush();
                            self.stop_listening();
                        }
                    });
                }
                View::Offer => self.words(ui, "Get local AI?", false),
                View::GetSpeech(1) => self.words(ui, "Get Malayalam speech?", false),
                View::GetSpeech(5) => self.words(ui, "Get the voice model?", false),
                View::Learn(_) => self.words(ui, "Learning your voice", false),
                View::Models => self.words(ui, "Ollama model", false),
                View::Voices(l) => {
                    let l = *l;
                    self.words(ui, ["English voice", "Malayalam voice", "Hindi voice"][l.min(2)], false)
                }
                View::GetSpeech(4) => self.words(ui, "Get a better English and Hindi voice?", false),
                View::GetSpeech(3) => self.words(ui, "Get voices for Malayalam and Hindi?", false),
                View::GetSpeech(_) => self.words(ui, "Get speech for all languages?", false),
                View::MaySee(i) => self.words(ui, &format!("Let {} read your screen?", shell::AIS[*i]), false),
                View::Settings => {
                    let size = right(ui, 86.0);
                    ui.allocate_ui(size, |ui| {
                        ui.set_width(size.x);
                        self.words(ui, "Settings", false)
                    });
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        if pill(ui, "Done", Color32::WHITE, Color32::BLACK, false).on_hover_text("Esc").clicked() {
                            (self.view, self.focus, self.said) = (View::Ready, true, None);
                        }
                    });
                }
                View::Paused => self.words(ui, "Paused. You started typing.", true),
            }
        });
        let _ = top;
        match &view {
            View::Listening(_) | View::Hearing if !self.so_far.is_empty() => {
                Self::note(ui, &self.so_far, Color32::from_rgb(214, 214, 214));
                ui.add_space(8.0);
            }
            View::Working(_) if !self.queue.is_empty() => {
                let all: Vec<&str> = self.queue.iter().map(String::as_str).collect();
                Self::note(ui, &format!("Next: {}", all.join(", then ")), SOFT);
                ui.add_space(8.0);
            }
            View::Asking(q, _) => {
                if !q.detail.is_empty() {
                    ui.add_space(4.0);
                    Self::note(ui, &q.detail, Color32::from_rgb(214, 214, 214));
                }
                ui.add_space(10.0);
                if let Some(yes) = self.choice(ui, &q.yes, &q.no, q.danger, "Space allows. Esc denies.") {
                    self.ctl.answer(yes);
                }
            }
            View::Key if self.said.is_none() => {
                Self::note(ui, &format!("{}It’s kept in Windows Credential Manager on this PC. Esc cancels.", if self.key_for == shell::GEMINI { "Make one at aistudio.google.com, under API keys. " } else { "" }), SOFT);
                ui.add_space(8.0);
            }
            // Taller than the screen allows, so it scrolls, and only then shows a bar for it.
            View::Settings => {
                let mut area = egui::ScrollArea::vertical().max_height(TALL - 110.0);
                if let Some(y) = self.shot_scroll.take() {
                    area = area.vertical_scroll_offset(y);
                }
                area.auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(ui, |ui| self.choices(ui));
            }
            View::GetSpeech(tongue) => {
                let tongue = *tongue;
                let size = serene_ai::download::total(&coming(tongue)) / 1_000_000;
                ui.add_space(4.0);
                if tongue == 5 {
                    Self::note(ui, &format!("Then Serene can tell your voice from others, on this PC. It’s a {size} MB download, once: WeSpeaker’s voice model from Hugging Face. Your voice never leaves this PC."), Color32::from_rgb(214, 214, 214));
                } else if tongue == 4 {
                    Self::note(ui, &format!("It sounds more natural than the voice Windows has. It’s a {size} MB download, once: Supertone’s Supertonic 3 from Hugging Face. Never use it to sound like a real person."), Color32::from_rgb(214, 214, 214));
                } else if tongue == 3 {
                    Self::note(ui, &format!("Then Serene can answer in them out loud, on this PC. It’s a {size} MB download, once: Indic Tiny TTS from Hugging Face. English uses the voice Windows has."), Color32::from_rgb(214, 214, 214));
                } else {
                Self::note(ui, &format!("It turns what you say into words on this PC. It’s a {size} MB download, once: Adalat AI’s Koyal {} from Hugging Face{}.", if tongue == 1 { "model" } else { "models" }, if serene_ai::malayalam::folder().is_some() { "" } else { ", and Microsoft’s engine for it from GitHub" }), Color32::from_rgb(214, 214, 214));
                ui.add_space(6.0);
                Self::note(ui, if self.saved.ai == 0 { "Choose ChatGPT, Claude or Gemini under AI as well. The AI on this PC mostly understands English." } else if tongue == 1 { "English words in between are fine." } else { "English, Malayalam and Hindi, also mixed. Serene hears which one it is." }, SOFT);
                }
                ui.add_space(10.0);
                match self.choice(ui, "Download", "Not now", false, "Space downloads. Esc cancels.") {
                    Some(true) => self.start_download(tongue),
                    Some(false) => self.view = View::Settings,
                    None => {}
                }
            }
            View::MaySee(i) => {
                let (company, cost) = match *i {
                    shell::CLAUDE => ("Anthropic", "Anthropic charges your API account for each request."),
                    shell::GEMINI => ("Google", "It needs a Google API key. With a free key, Google may use what is sent to improve its products, and people there may read it. With a paid one, Google charges for each request."),
                    shell::ANTIGRAVITY => ("Google", "It goes through Google’s Antigravity program, with your own sign-in, and counts towards the limits or credits of your plan. Google may use it to improve its products."),
                    _ => ("OpenAI", "It counts towards the limits of your ChatGPT plan."),
                };
                ui.add_space(4.0);
                let text = format!("With each request, Serene will send {company} what you said, the words in the window you’re using, and the names of your open tabs and windows. If that isn’t enough, it sends a picture of that window too. This includes anything private in them. {cost}");
                Self::note(ui, &text, Color32::from_rgb(214, 214, 214));
                ui.add_space(6.0);
                Self::note(ui, "You can change this here at any time.", SOFT);
                ui.add_space(10.0);
                match self.choice(ui, &format!("Use {}", shell::AIS[*i]), "Not now", false, "Space allows. Esc denies.") {
                    Some(true) => self.may_see(*i),
                    Some(false) => self.view = View::Settings,
                    None => {}
                }
            }
            View::Models => {
                ui.add_space(4.0);
                let all = self.models.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let (text, names) = match all {
                    None => ("Asking Ollama what it has…".to_string(), vec![]),
                    Some(Err(why)) => (why, vec![]),
                    Some(Ok(names)) if names.is_empty() => ("Ollama has no model on this PC that can work it. Get one in the Ollama app that says “tools”, best with “vision” as well.".into(), vec![]),
                    Some(Ok(names)) => ("It runs on this PC, so nothing you say and nothing on your screen leaves it. Small models are slower and make more mistakes than ChatGPT, Claude or Gemini.".into(), names),
                };
                Self::note(ui, &text, SOFT);
                ui.add_space(8.0);
                // The one in use is lit, or the first, and the white button takes that one.
                let lit = names.iter().find(|n| **n == self.saved.ollama).or(names.first()).cloned();
                for name in names.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.add_space(SIDE);
                        let w = ui.available_width() - 6.0;
                        if tile(ui, name, w, Some(name) == lit.as_ref()).clicked() {
                            self.use_model(name);
                        }
                    });
                    ui.add_space(8.0);
                }
                let how = if names.len() > 1 { "Or press another one." } else { "" };
                match self.choice(ui, if lit.is_some() { "Use this model" } else { "Look again" }, "Back", false, how) {
                    Some(true) if lit.is_some() => self.use_model(&lit.unwrap_or_default()),
                    Some(true) => self.find_models(),
                    Some(false) => self.view = View::Settings,
                    None => {}
                }
            }
            View::Voices(l) => {
                let l = (*l).min(2);
                let now = crate::voice::in_use(&self.saved.voices[l], l);
                ui.add_space(4.0);
                Self::note(ui, "Pick one to hear it. It reads every answer in this language from now on.", SOFT);
                ui.add_space(8.0);
                let all = crate::voice::voices()[l].clone();
                for two in all.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.add_space(SIDE);
                        let w = (ui.available_width() - 6.0 - 8.0) / 2.0;
                        for name in two {
                            if tile(ui, name, w, *name == now).clicked() {
                                self.saved.voices[l] = name.clone();
                                self.keep();
                                if let Some(v) = &self.voice {
                                    v.voices(self.saved.voices.clone());
                                    // Heard even with talking back off: that's what this is for.
                                    v.aloud(crate::voice::SAMPLES[l]);
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    ui.add_space(SIDE);
                    if pill(ui, "Done", Color32::WHITE, Color32::BLACK, false).clicked() {
                        self.view = View::Settings;
                    }
                });
                ui.add_space(8.0);
            }
            View::Learn(n) => {
                let n = *n;
                ui.add_space(4.0);
                Self::note(ui, &format!("Say this out loud ({} of 3):", n + 1), SOFT);
                ui.add_space(4.0);
                Self::note(ui, &format!("“{}”", serene_ai::voiceid::LINES[n.min(2)]), Color32::WHITE);
                // What it hears, so they know that it does.
                let heard = if !self.so_far.is_empty() {
                    Some((format!("Hearing: {}", self.so_far), SOFT))
                } else {
                    match &self.learn_heard {
                        Some((t, true)) => Some((format!("Got it: “{t}”"), Color32::from_rgb(120, 220, 160))),
                        Some((t, false)) => Some((format!("That was too short to learn from: “{t}”. Say the whole sentence."), AMBER)),
                        None if self.mic => Some(("Listening…".into(), SOFT)),
                        None => None,
                    }
                };
                if let Some((t, colour)) = heard {
                    ui.add_space(6.0);
                    Self::note(ui, &t, colour);
                }
                ui.add_space(10.0);
                match self.choice(ui, "Start again", "Cancel", false, "Talk normally.") {
                    Some(true) => self.start_learning(),
                    Some(false) => {
                        if let Some(v) = &self.voice {
                            v.stop_learning();
                        }
                        self.view = View::Settings;
                    }
                    None => {}
                }
            }
            View::Offer => {
                ui.add_space(4.0);
                let size = serene_ai::download::total(&serene_ai::download::files()) as f64 / 1e9;
                Self::note(
                    ui,
                    &format!("It understands what you type or say, and all of it stays on this PC. It’s a {size:.1} GB download, once, from Hugging Face and GitHub."),
                    Color32::from_rgb(214, 214, 214),
                );
                ui.add_space(10.0);
                match self.choice(ui, "Download", "Not now", false, "Space downloads. Esc cancels.") {
                    Some(true) => self.start_download(0),
                    Some(false) => (self.view, self.focus) = (View::Ready, true),
                    None => {}
                }
            }
            View::Paused => {
                ui.add_space(10.0);
                // Somebody is typing in another app, and a space there is only a space.
                // It counts here once they've clicked the bar.
                match self.choice(ui, "Carry on", "Stop", false, "Esc stops.") {
                    Some(true) => {
                        self.ctl.carry_on();
                        self.view = View::Working("Carrying on".into());
                    }
                    Some(false) => {
                        self.stop_listening();
                        self.ctl.stop();
                    }
                    None => {}
                }
            }
            View::Help => {
                ui.add_space(6.0);
                for e in EXAMPLES {
                    ui.horizontal(|ui| {
                        ui.add_space(INDENT - 10.0);
                        let words = ui.painter().layout_no_wrap(e.to_string(), FontId::proportional(15.0), Color32::WHITE);
                        let (r, re) = ui.allocate_exact_size(vec2(wide - INDENT, 30.0), Sense::click());
                        re.widget_info(|| WidgetInfo::labeled(Role::Button, true, *e));
                        let (over, down) = feel(ui, &re);
                        ui.painter().rect_filled(r.shrink(down), 9.0, GREY.gamma_multiply(over));
                        let re = re.on_hover_cursor(CursorIcon::PointingHand);
                        ui.painter().galley(r.left_center() + vec2(10.0 + 3.0 * over, -words.size().y / 2.0), words, Color32::WHITE);
                        // Fill it in, but let the person press Enter.
                        if re.clicked() {
                            self.input = e.to_string();
                            self.view = View::Ready;
                            self.focus = true;
                        }
                    });
                }
                ui.add_space(6.0);
            }
            _ => {}
        }
        if let (View::Ready, Some(at)) = (&view, self.run_at) {
            if let Some(left) = at.checked_duration_since(Instant::now()) {
                Self::note(ui, "Running what I heard. Esc stops it.", SOFT);
                ui.add_space(8.0);
                ui.ctx().request_repaint_after(left);
            } else {
                self.submit();
            }
        }
        if let (View::Ready, Some(p)) = (&view, self.progress) {
            self.download_line(ui, p);
        }
        if let (View::Ready | View::Help | View::Key | View::Settings | View::Listening(_), Some((text, good, _)), true) = (&view, &self.said, self.so_far.is_empty()) {
            if let Some(left) = self.said_left() {
                Self::note(ui, text, if *good { Color32::from_rgb(214, 214, 214) } else { AMBER });
                ui.add_space(8.0);
                ui.ctx().request_repaint_after(left);
            }
        }
    }

    /// Progress under the box, so simple commands still work meanwhile.
    fn download_line(&mut self, ui: &mut Ui, p: Progress) {
        let total = p.total.max(1);
        let part = (p.here as f64 / total as f64).min(1.0) as f32;
        let mut text = if p.tongue > 0 { format!("Speech: {} of {} MB", p.here / 1_000_000, total / 1_000_000) } else { format!("Local AI: {:.1} of {:.1} GB", p.here as f64 / 1e9, total as f64 / 1e9) };
        if let Some((n, t)) = p.first {
            let (got, took) = (p.here.saturating_sub(n) as f64, t.elapsed().as_secs_f64());
            if took > 5.0 && got > 0.0 {
                let left = ((total - p.here.min(total)) as f64 / (got / took) / 60.0).ceil() as u64;
                text += &if left > 90 { ", over 1 hour left".to_string() } else { format!(", {left} min left") };
            }
        }
        ui.horizontal(|ui| {
            ui.add_space(INDENT);
            ui.allocate_ui_with_layout(vec2(ui.available_width() - 92.0, 38.0), Layout::top_down(Align::Min), |ui| {
                ui.add_space(5.0);
                ui.add(Label::new(RichText::new(&text).size(14.0).color(SOFT)).selectable(false).truncate());
                let (r, re) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
                re.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &text));
                let line = Rect::from_center_size(r.center(), vec2(r.width(), 4.0));
                ui.painter().rect_filled(line, 2.0, GREY);
                ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(line.width() * part, 4.0)), 2.0, Color32::from_rgb(52, 211, 153));
            });
            if pill(ui, "Stop", GREY, Color32::WHITE, false).clicked() {
                self.stop_download();
            }
        });
        ui.add_space(6.0);
    }

    fn draw(&mut self, ui: &mut Ui) -> f32 {
        let now = std::mem::discriminant(&self.view);
        if now != self.fresh.0 {
            self.fresh = (now, Instant::now());
            // A space that was meant for the last screen doesn't answer this one.
            self.keyed = Instant::now();
            // These are tall, so without them an empty black box would shrink.
            self.leaving = matches!(self.shown, View::Settings | View::MaySee(_) | View::GetSpeech(_) | View::Learn(_) | View::Voices(_) | View::Models | View::Help).then(|| (self.shown.clone(), Instant::now()));
            self.shown = self.view.clone();
        }
        if self.still != (ui.style().animation_time == 0.0) {
            let time = if self.still { 0.0 } else { FADE };
            ui.ctx().all_styles_mut(|s| s.animation_time = time);
        }
        let time = ui.style().animation_time;
        let part = if time > 0.0 { (self.fresh.1.elapsed().as_secs_f32() / time).min(1.0) } else { 1.0 };
        if part < 1.0 {
            ui.ctx().request_repaint();
        }
        let ctx = ui.ctx().clone();
        // In a notch at the top of the screen, unless it was moved.
        let loose = !self.home;
        let top = if loose { EDGE } else { 0.0 };
        let slow = if self.still { 0.0 } else { 0.32 };
        // It comes out of the edge of the screen, and goes back into it. The very
        // first picture is empty, so it opens the first time as well.
        let open = shell::wanted() && self.begun;
        if !self.begun {
            // The window itself takes a picture or two to appear.
            self.begun = self.still || ctx.cumulative_pass_nr() > 2;
            ctx.request_repaint();
        }
        let gone = shell::aside();
        self.away |= gone;
        let blob = glide(&ctx, &mut self.blob_at, gone, if gone { slow } else { slow * 0.5 });
        if self.away && !gone && self.blob_at == 0.0 {
            // The blob is gone, and the bar opens where it belongs.
            (self.away, self.size) = (false, (0, 0));
            if !self.still && self.home {
                self.open_at = 0.0;
            }
            if !self.home {
                shell::go_back(self.hwnd);
            }
            ctx.request_repaint();
        }
        let out = glide(&ctx, &mut self.open_at, open, slow * 0.8);
        self.out = out;
        self.follow(&ctx);
        let big = !self.rests(&ctx);
        let grown = glide(&ctx, &mut self.grow_at, big, slow);
        let tall = self.high;
        let wide = WIDTH - EDGE * 2.0;
        let size = vec2(egui::lerp(REST.x..=wide, grown) * (0.6 + 0.4 * out), egui::lerp(REST.y..=tall, grown) * out);
        CentralPanel::no_frame().show(ui, |ui| {
            let middle = ui.max_rect().center().x;
            let shape = Rect::from_min_size(pos2(middle - size.x / 2.0, top), size);
            self.shape = shape;
            let round = egui::lerp(15.0..=26.0, grown).min(size.y / 2.0);
            let corners = if loose { CornerRadius::same(round as u8) } else { CornerRadius { nw: 0, ne: 0, sw: round as u8, se: round as u8 } };
            if out == 0.0 {
                return;
            }
            let p = ui.painter().clone();
            if self.away {
                return self.small_light(ui, &p, shape, if gone { None } else { Some(blob) }, blob, out);
            }
            p.add(Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha((110.0 * out) as u8) }.as_shape(shape, corners));
            p.rect_filled(shape, corners, Color32::BLACK);
            if loose {
                p.rect_stroke(shape, corners, Stroke::new(1.0, Color32::from_rgb(64, 64, 64)), StrokeKind::Inside);
            } else {
                shoulders(&p, shape);
            }
            // Registered first, so every button on top of it wins.
            let grab = ui.interact(shape, Id::unique("drag"), Sense::drag());
            if grab.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            if grown < 0.98 {
                let mut p = p.with_clip_rect(shape);
                p.set_opacity((1.0 - grown * 2.0).max(0.0) * out);
                ring::paint(&p, pos2(shape.left() + 22.0, shape.center().y), 9.0, self.ring());
                // With the microphone off, the wave is flat and dim.
                let (off, silent) = (matches!(self.view, View::Ready) && self.spoken.is_none(), VecDeque::new());
                p.multiply_opacity(if off { 0.35 } else { 1.0 });
                wave(&p, Rect::from_center_size(pos2(shape.right() - 62.0, shape.center().y), vec2(92.0, 18.0)), if off { &silent } else { &self.levels }, self.late());
            }
            if grown > 0.02 {
                let room = Rect::from_min_size(pos2(middle - wide / 2.0, top), vec2(wide, 600.0)).shrink(8.0);
                // Every screen has buttons of its own. Otherwise a press on Stop could
                // end on whatever is in the same place a moment later.
                let re = ui.scope_builder(UiBuilder::new().id_salt(("screen", now)).max_rect(room), |ui| {
                    ui.set_clip_rect(shape.intersect(ui.clip_rect()));
                    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                    ui.set_width(room.width());
                    // Only the contents fade. The bar itself stays.
                    ui.set_opacity((0.2 + 0.8 * emath::easing::cubic_out(part)) * (grown * 2.0 - 1.0).max(0.0) * (out * 2.0 - 1.0).max(0.0));
                    self.contents(ui)
                });
                if let Some((old, since)) = self.leaving.take() {
                    let left = 1.0 - since.elapsed().as_secs_f32() / FADE;
                    if left > 0.0 && !self.still {
                        // Only a picture of it. Nothing in it can be pressed.
                        let (view, focus) = (std::mem::replace(&mut self.view, old.clone()), self.focus);
                        ui.scope_builder(UiBuilder::new().id_salt("leaving").max_rect(room).disabled(), |ui| {
                            ui.visuals_mut().disabled_alpha = 1.0;
                            ui.set_clip_rect(shape.with_min_y(shape.top() + 60.0).intersect(ui.clip_rect()));
                            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                            ui.set_width(room.width());
                            ui.set_opacity(left * left * out);
                            self.contents(ui)
                        });
                        (self.view, self.focus, self.leaving) = (view, focus, Some((old, since)));
                        ctx.request_repaint();
                    }
                }
                let now = re.response.rect.height() + 16.0;
                if (now - self.tall).abs() > 0.5 {
                    self.tall = now;
                    ctx.request_repaint();
                }
            }
        });
        // The window keeps the bigger size while the bar shrinks inside it.
        self.room = if (tall - self.tall).abs() < 0.5 { self.tall } else { self.room.max(self.tall) };
        // Small and still: the rest of the window lets clicks through.
        self.small = grown < 0.001 && out == 1.0 && !self.away;
        top + self.room + EDGE
    }

    /// The blob, or the bar on its way to becoming one. `leaving` is how much of
    /// it is left when it goes.
    fn small_light(&mut self, ui: &mut Ui, p: &Painter, bar: Rect, leaving: Option<f32>, part: f32, out: f32) {
        let at = pos2(ui.max_rect().center().x, WIDTH * shell::BLOB_AT);
        let (black, dark, light) = blob::between(bar, at, part);
        if leaving.is_none() && dark > 0.0 && part < 1.0 {
            let round = CornerRadius::same((black.height() / 2.0).min(26.0) as u8);
            p.rect_filled(black, round, Color32::BLACK.gamma_multiply(dark * out));
        }
        let (size, strength) = leaving.map_or((0.6 + 0.4 * light, light), |left| (0.5 + 0.5 * left, left));
        self.shape = Rect::from_center_size(at, Vec2::splat(blob::RADIUS * 2.0));
        let re = ui.interact(self.shape, Id::unique("blob"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        re.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Serene is working. Show the bar"));
        let (over, down) = feel(ui, &re);
        let time = if self.still { 0.0 } else { (ui.input(|i| i.time) % 3600.0) as f32 };
        blob::paint(p, at, blob::RADIUS * size * out * (1.0 + 0.06 * over - 0.04 * down), time, strength * out, self.ring());
        if re.clicked() {
            shell::come_home();
            ui.ctx().request_repaint();
        }
    }

    /// Nothing to read and nothing to press: it only listens, or waits with the
    /// microphone off. Pointing at it or typing makes it grow.
    fn rests(&self, ctx: &Context) -> bool {
        let most = match self.view {
            // Long enough to see that it's on.
            View::Listening(_) => 1600,
            // Long enough to start typing.
            View::Ready if self.input.is_empty() && self.run_at.is_none() && self.progress.is_none() => 3000,
            _ => return false,
        };
        if !self.so_far.is_empty() || self.said_left().is_some() {
            return false;
        }
        if let Some(left) = Duration::from_millis(most).checked_sub(self.fresh.1.elapsed()) {
            ctx.request_repaint_after(left);
            return false;
        }
        !ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| self.shape.expand(2.0).contains(p))
    }

    /// How much longer the last answer stays. Long enough to read it.
    fn said_left(&self) -> Option<Duration> {
        let (text, good, since) = self.said.as_ref()?;
        Duration::from_secs(if *good { 4 } else { 10 } + text.chars().count() as u64 / 10).checked_sub(since.elapsed())
    }
}

impl eframe::App for Bar {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        while let Ok(m) = self.msgs.try_recv() {
            self.hear(m);
        }
        self.follow_voice(ctx);
        // Alt + F4 puts the bar away. Quitting is in the settings.
        if self.hwnd != 0 && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.stop_listening();
            shell::show_bar(self.hwnd, false);
        }
        if let Some(at) = self.again {
            match at.checked_duration_since(Instant::now()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => {
                    self.again = None;
                    self.wait_for_name();
                }
            }
        }
        let other = |c: char| c as u32 > 0x24F && !('\u{2000}'..='\u{206F}').contains(&c);
        if !self.every_script && (self.input.chars().any(other) || self.said.as_ref().is_some_and(|s| s.0.chars().any(other)) || self.so_far.chars().any(other) || self.doing.chars().any(other) || matches!(&self.view, View::Asking(q, _) if q.title.chars().chain(q.detail.chars()).any(other))) {
            self.every_script = true;
            ctx.set_fonts(fonts(true));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(early) = FRAME.checked_sub(self.drawn.elapsed()) {
            std::thread::sleep(early);
        }
        self.drawn = Instant::now();
        // Typing before saying anything goes into the box, and turns the microphone off.
        // The small notch has no box, so typing opens it without losing a letter.
        let asleep = self.small && matches!(self.view, View::Ready);
        if asleep || matches!(self.view, View::Listening(_)) && self.so_far.is_empty() {
            self.focus |= asleep;
            let typed: String = ctx.input(|i| {
                let text = |e: &egui::Event| match e {
                    egui::Event::Text(t) | egui::Event::Paste(t) => Some(t.clone()),
                    _ => None,
                };
                i.events.iter().filter_map(text).collect()
            });
            // Each letter comes on its own, so a space alone is part of the words. Only
            // nothing but spaces doesn't count.
            if !typed.trim().is_empty() {
                self.stop_listening();
                self.said = None;
                self.input.push_str(&typed);
            }
        }
        // Like a menu, the settings close when somebody clicks in another app.
        if matches!(self.view, View::Settings | View::MaySee(_)) && ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(false))) && !shell::bar_in_front(self.hwnd) {
            (self.view, self.said) = (View::Ready, None);
        }
        self.home = !shell::dragged();
        let height = self.draw(ui);
        let px = ctx.pixels_per_point();
        let size = ((WIDTH * px).round() as i32, (height * px).round() as i32);
        // As a blob it stays where it went.
        if size != self.size && !self.away && self.hwnd != 0 && !self.hide_first {
            self.size = size;
            shell::place_bar(self.hwnd, size.0, (TALL.max(height) * px).round() as i32, size.1, self.home);
        }
        let s = self.shape.expand2(vec2(12.0, 14.0));
        // Shut, only a single clear dot is left, because Windows stops drawing a
        // window with nothing in it.
        let cut = if self.out == 0.0 {
            [0, 0, 1, 2]
        } else if self.small || self.away && (self.blob_at == 1.0 || !shell::aside()) { [s.left(), s.top(), s.right(), s.bottom()].map(|v| (v * px).round() as i32) } else { [0, 0, 20000, if self.away { 20000 } else { size.1 }] };
        if Some(cut) != self.cut && self.hwnd != 0 {
            self.cut = Some(cut);
            shell::cut_bar(self.hwnd, cut);
        }
        // Closed. The empty picture goes out first, so the next opening starts empty.
        if self.out == 0.0 && !shell::wanted() && self.hwnd != 0 && !self.hide_first {
            if std::mem::replace(&mut self.blank, true) {
                self.blank = false;
                shell::hide_bar(self.hwnd);
            }
            ctx.request_repaint();
        } else {
            self.blank = false;
        }
        // The keyboard watcher can't see keys while the bar itself has the keyboard,
        // so Esc has to work from here too. With nothing running, it closes the bar.
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hush();
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !self.ctl.user_key(true) {
            if matches!(self.view, View::Listening(_) | View::Hearing) {
                self.stop_listening();
            } else if self.run_at.take().is_some() {
                // The words stay, so they can be fixed.
                self.focus = true;
            } else if matches!(self.view, View::MaySee(_) | View::GetSpeech(_) | View::Learn(_) | View::Voices(_) | View::Models) {
                self.view = View::Settings;
            } else if matches!(self.view, View::Help | View::Offer | View::Key | View::Settings) {
                self.view = View::Ready;
                self.focus = true;
            } else if self.hwnd != 0 {
                shell::show_bar(self.hwnd, false);
            }
        }
        match self.view {
            // Nobody is talking. Each new sound level draws it again.
            _ if self.calm() => {}
            View::Working(_) | View::Listening(_) | View::Hearing if !self.still => ctx.request_repaint_after(SLOW),
            View::Asking(..) => ctx.request_repaint_after(Duration::from_millis(100)),
            _ => {}
        }
    }
}

/// Shows the real notch at the top of the screen for a few seconds: small, then
/// working, small again, and then with hearing off. No microphone, and no task runs.
#[cfg(debug_assertions)]
pub fn notch() -> eframe::Result {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::mpsc::channel;
    struct Show(Bar, Instant);
    impl eframe::App for Show {
        fn clear_color(&self, _: &Visuals) -> [f32; 4] {
            [0.0; 4]
        }
        fn logic(&mut self, ctx: &Context, f: &mut eframe::Frame) {
            self.0.logic(ctx, f)
        }
        fn ui(&mut self, ui: &mut egui::Ui, f: &mut eframe::Frame) {
            let t = self.1.elapsed().as_secs_f32();
            self.0.view = if (3.0..5.0).contains(&t) { View::Working("Opening Downloads".into()) } else if t > 8.0 { View::Ready } else { View::Listening(0.05) };
            if (12.8..13.4).contains(&t) && shell::wanted() {
                shell::show_bar(self.0.hwnd, false);
            }
            self.0.ui(ui, f);
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
    eframe::run_native(
        "Serene notch",
        crate::options(true),
        Box::new(|cc| {
            let mut b = Bar::bare(&cc.egui_ctx, channel().0, channel().1);
            if let RawWindowHandle::Win32(h) = cc.window_handle()?.as_raw() {
                b.hwnd = h.hwnd.get();
            }
            shell::plain_window(b.hwnd);
            shell::set_motion(Some(true));
            b.still = false;
            // A hidden window is never drawn, so it can't end by itself.
            let h = b.hwnd;
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(13600));
                shell::show_bar(h, true);
                std::thread::sleep(Duration::from_millis(1400));
                std::process::exit(0)
            });
            b.levels = (0..WAVE).map(|i| ((i as f32 * 0.9).sin() * 0.5 + 0.5) * 0.3).collect();
            Ok(Box::new(Show(b, Instant::now())))
        }),
    )
}

/// Draws every state to a picture, to compare with the design. Nothing is
/// clicked and no task runs.
#[cfg(debug_assertions)]
pub fn shots(folder: std::path::PathBuf) -> eframe::Result {
    use std::sync::mpsc::channel;
    struct Shots {
        bar: Bar,
        scenes: Vec<(&'static str, Box<dyn Fn(&mut Bar)>)>,
        at: usize,
        frame: usize,
        folder: std::path::PathBuf,
    }
    impl eframe::App for Shots {
        fn clear_color(&self, _: &Visuals) -> [f32; 4] {
            [0.16, 0.2, 0.42, 1.0]
        }
        fn logic(&mut self, ctx: &Context, f: &mut eframe::Frame) {
            self.bar.logic(ctx, f)
        }
        fn raw_input_hook(&mut self, _: &Context, i: &mut RawInput) {
            let Some((name, _)) = self.scenes.get(self.at) else { return };
            let x = if name.contains("talk") { 430.0 } else if name.contains("menu") { 384.0 } else { -50.0 };
            i.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone));
            i.events.push(egui::Event::PointerMoved(pos2(x, 30.0)));
        }
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            if self.frame == 0 {
                (self.bar.view, self.bar.said, self.bar.step) = (View::Ready, None, (0, 0));
                (self.bar.progress, self.bar.run_at) = (None, None);
                self.bar.fresh.1 = Instant::now();
                self.bar.mic = false;
                self.bar.still = !shell::animations_on();
                self.bar.home = true;
                shell::come_home();
                self.bar.queue.clear();
                self.bar.so_far.clear();
                self.bar.input.clear();
                (self.scenes[self.at].1)(&mut self.bar);
            }
            self.bar.draw(ui);
            self.frame += 1;
            // The settings need longer, because they open smoothly.
            let wait = if self.bar.still { 40 } else { 150 };
            if self.frame == wait {
                let file = self.folder.join(format!("{}.png", self.scenes[self.at].0));
                ctx.request_screenshot(move |image| {
                    let mut p = tiny_skia::Pixmap::new(image.width() as u32, image.height() as u32).unwrap();
                    p.data_mut().copy_from_slice(image.as_raw());
                    p.save_png(file).unwrap();
                });
            }
            if self.frame > wait + 4 {
                (self.at, self.frame) = (self.at + 1, 0);
                if self.at == self.scenes.len() {
                    std::process::exit(0);
                }
            }
            ctx.request_repaint();
        }
    }
    fn question(step: &str, name: &str) -> Question {
        serene_core::review::review(&parse(step).unwrap()[0], Some(name), AskMode::WhenItMatters).unwrap()
    }
    let scenes: Vec<(&'static str, Box<dyn Fn(&mut Bar)>)> = vec![
        ("1-idle", Box::new(|_| {})),
        ("2-typing", Box::new(|b| b.input = "open notepad then type Hello".into())),
        ("3-working", Box::new(|b| (b.view, b.step) = (View::Working("Opening Downloads".into()), (2, 4)))),
        ("3b-next", Box::new(|b| {
            (b.view, b.step) = (View::Working("Opening my browser".into()), (1, 1));
            b.queue = ["open my Gmail".to_string(), "send an email to sam@example.com".to_string()].into();
        })),
        ("4-asking", Box::new(|b| (b.view, b.step) = (View::Asking(question("click x", "Install"), Instant::now() - Duration::from_secs(6)), (3, 4)))),
        ("5-danger", Box::new(|b| (b.view, b.step) = (View::Asking(question("click x", "Delete file"), Instant::now()), (1, 1)))),
        ("6-paused", Box::new(|b| (b.view, b.step) = (View::Paused, (2, 4)))),
        ("7-done", Box::new(|b| b.say("Opened Downloads", true))),
        ("8-unknown", Box::new(|b| {
            b.input = "what's the weather".into();
            b.say("I don’t know that one yet. Type “help” to see what works.", false)
        })),
        ("9-help", Box::new(|b| b.view = View::Help)),
        ("11-offer", Box::new(|b| b.view = View::Offer)),
        ("21-key", Box::new(|b| b.view = View::Key)),
        ("22-key-typed", Box::new(|b| (b.view, b.key) = (View::Key, "sk-ant-pretend-key".into()))),
        ("27-settings", Box::new(|b| (b.view, b.saved.ai, b.still) = (View::Settings, 1, false))),
        ("28-settings-shortcut", Box::new(|b| (b.view, b.saved.ai, b.more, b.still) = (View::Settings, 2, true, false))),
        ("31-get-malayalam", Box::new(|b| b.view = View::GetSpeech(1))),
        ("34-get-all", Box::new(|b| b.view = View::GetSpeech(2))),
        ("36-get-voices", Box::new(|b| b.view = View::GetSpeech(3))),
        ("37-get-better-voice", Box::new(|b| b.view = View::GetSpeech(4))),
        ("38-learn-voice", Box::new(|b| {
            b.view = View::Learn(1);
            b.learn_heard = Some(("Open my email and read the newest message.".into(), true));
        })),
        ("41-learn-hearing", Box::new(|b| {
            b.view = View::Learn(2);
            b.so_far = "Search YouTube for some".into();
        })),
        ("42-learn-short", Box::new(|b| {
            b.view = View::Learn(0);
            b.learn_heard = Some(("Open my".into(), false));
        })),
        ("40-settings-end", Box::new(|b| {
            (b.saved.wake, b.saved.only_me, b.saved.talk) = (true, true, true);
            b.view = View::Settings;
            b.shot_scroll = Some(300.0);
        })),
        ("44-voices", Box::new(|b| b.view = View::Voices(0))),
        ("48-may-see-gemini", Box::new(|b| b.view = View::MaySee(shell::GEMINI))),
        ("53-settings-antigravity", Box::new(|b| {
            serene_ai::antigravity::set_account(serene_ai::antigravity::Account::Out);
            b.shot_scroll = Some(0.0);
            (b.view, b.saved.ai) = (View::Settings, shell::ANTIGRAVITY)
        })),
        ("54-antigravity-signed-in", Box::new(|b| {
            serene_ai::antigravity::set_account(serene_ai::antigravity::Account::In);
            b.shot_scroll = Some(0.0);
            (b.view, b.saved.ai) = (View::Settings, shell::ANTIGRAVITY)
        })),
        ("49-gemini-key", Box::new(|b| (b.view, b.key_for) = (View::Key, shell::GEMINI))),
        ("50-models", Box::new(|b| {
            b.view = View::Models;
            *b.models.lock().unwrap() = Some(Ok(vec!["bonsai-2:4b".into(), "another-model:2b".into()]));
        })),
        ("51-no-ollama", Box::new(|b| {
            b.view = View::Models;
            *b.models.lock().unwrap() = Some(Err("I can’t reach Ollama. Install it from ollama.com, or start the Ollama app.".into()));
        })),
        ("52-settings-ollama", Box::new(|b| {
            (b.saved.ai, b.saved.ollama) = (shell::OLLAMA, "bonsai-2:4b".into());
            b.view = View::Settings;
        })),
        ("45-settings-voices", Box::new(|b| {
            b.saved.talk = true;
            b.view = View::Settings;
            b.shot_scroll = Some(300.0);
        })),
        ("43-languages", Box::new(|b| {
            b.saved.languages = [true, true, false];
            b.view = View::Settings;
        })),
        ("39-settings-wake", Box::new(|b| {
            (b.saved.wake, b.saved.only_me, b.saved.talk) = (true, true, true);
            b.view = View::Settings;
        })),
        ("35-hindi-answer", Box::new(|b| b.say("गाना बंद हो गया। അതുപോലെ ഇതും.", true))),
        ("32-malayalam", Box::new(|b| {
            b.view = View::Listening(0.2);
            b.so_far = "യൂട്യൂബ് ഒഴികെ ബാക്കി എല്ലാം ക്ലോസ് ചെയ്യും".into();
        })),
        ("33-malayalam-answer", Box::new(|b| b.say("യൂട്യൂബ് ഒഴികെ ബാക്കി എല്ലാ ടാബുകളും അടച്ചു.", true))),
        ("29-may-see", Box::new(|b| (b.view, b.more) = (View::MaySee(1), false))),
        ("23-answer", Box::new(|b| b.say("Found it. The pink Instax Mini 13 is $139 and it’s in stock, with free delivery to your area this week.", true))),
        ("12-getting", Box::new(|b| b.progress = Some(Progress { here: 840_000_000, first: Some((0, Instant::now() - Duration::from_secs(240))), tongue: 0, total: serene_ai::download::total(&coming(0)) }))),
        ("46-talking", Box::new(|b| {
            b.say("Amazon and Flipkart are open.", true);
            b.spoken = Some(0.7);
            b.levels = (0..WAVE).map(|i| ((i as f32 * 0.9).sin() * 0.5 + 0.5) * ((i as f32 * 0.31).cos().abs())).collect();
        })),
        ("47-talking-mic-on", Box::new(|b| {
            b.view = View::Listening(0.0);
            b.say("Amazon and Flipkart are open.", true);
            b.spoken = Some(0.7);
            b.levels = (0..WAVE).map(|i| ((i as f32 * 0.9).sin() * 0.5 + 0.5) * ((i as f32 * 0.31).cos().abs())).collect();
        })),
        ("13-listening", Box::new(|b| {
            b.view = View::Listening(0.55);
            b.levels = (0..WAVE).map(|i| ((i as f32 * 0.9).sin() * 0.5 + 0.5) * ((i as f32 * 0.31).cos().abs())).collect();
        })),
        ("24-resting", Box::new(|b| {
            b.view = View::Listening(0.05);
            b.fresh = (std::mem::discriminant(&b.view), Instant::now() - Duration::from_secs(9));
            b.levels = (0..WAVE).map(|i| ((i as f32 * 0.9).sin() * 0.5 + 0.5) * 0.3).collect();
        })),
        ("26-hearing-off", Box::new(|b| b.fresh = (std::mem::discriminant(&View::Ready), Instant::now() - Duration::from_secs(9)))),
        ("25-moved", Box::new(|b| {
            (b.view, b.home) = (View::Working("Clicking".into()), false);
        })),
        ("30-blob", Box::new(|b| {
            b.still = false;
            b.view = View::Working("Clicking".into());
            shell::make_way(0, (0, 0));
        })),
        ("18-so-far", Box::new(|b| {
            b.view = View::Listening(0.2);
            b.so_far = "Find the cheapest flight to London and put the times in a".into();
            b.levels = (0..WAVE).map(|i| if i < 18 { ((i as f32 * 0.9).sin() * 0.5 + 0.5) * 0.8 } else { 0.0 }).collect();
        })),
        ("16-hover-talk", Box::new(|_| {})),
        ("17-hover-menu", Box::new(|_| {})),
        ("14-heard", Box::new(|b| {
            b.input = "Open YouTube in a new tab".into();
            b.run_at = Some(Instant::now() + Duration::from_secs(60));
        })),
        ("19-missed", Box::new(|b| {
            (b.view, b.mic) = (View::Listening(0.0), true);
            b.say("I didn’t catch that. Try again?", false);
        })),
        ("20-still-on", Box::new(|b| {
            (b.view, b.mic) = (View::Listening(0.0), true);
            b.say("Opened YouTube", true);
        })),
        ("15-hearing", Box::new(|b| b.view = View::Hearing)),
        ("10-languages", Box::new(|b| b.input = "type 你好 안녕 नमस्ते مرحبا".into())),
    ];
    let mut o = crate::options(true);
    o.viewport = o.viewport.with_inner_size([WIDTH, 560.0]).with_active(false);
    eframe::run_native(
        "Serene pictures",
        o,
        Box::new(move |cc| Ok(Box::new(Shots { bar: Bar::bare(&cc.egui_ctx, channel().0, channel().1), scenes, at: 0, frame: 0, folder }))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// A bar with ChatGPT chosen and the microphone on, and what it wants done.
    fn bar() -> (Bar, Receiver<Work>) {
        let ctx = Context::default();
        let (jobs, todo) = channel();
        let mut b = Bar::bare(&ctx, jobs, channel().1);
        b.voice = Some(Voice::silent(ctx));
        (b.mic, b.saved.ai) = (true, 1);
        (b, todo)
    }

    fn begin(b: &mut Bar) {
        b.hear(Msg::Voice(0, Heard::Started));
    }

    fn say(b: &mut Bar, t: &str) {
        begin(b);
        b.hear(Msg::Voice(0, Heard::Words { text: t.into(), clear: true, also: None }));
        // The bar shows the words for a moment before it runs them.
        if b.run_at.is_some() && b.ctl.phase() == Phase::Idle {
            b.submit();
        }
    }

    #[test]
    fn the_other_hearing_goes_with_its_own_words_only() {
        let (mut b, todo) = bar();
        let also = |todo: &Receiver<Work>| todo.try_iter().find_map(|w| if let Work::Do(j) = w { Some(j.also) } else { None });
        for typed in [false, true] {
            begin(&mut b);
            b.hear(Msg::Voice(0, Heard::Words { text: "what about that town".into(), clear: false, also: Some("പത്തനംതിട്ട".into()) }));
            if typed {
                b.input = "something else entirely".into();
            }
            b.submit();
            assert_eq!(also(&todo).unwrap().is_some(), !typed);
            end(&mut b, Event::Done(String::new()));
        }
    }

    fn end(b: &mut Bar, e: Event) {
        b.ctl.end();
        b.hear(Msg::Task(e));
    }

    fn started(todo: &Receiver<Work>) -> Vec<String> {
        todo.try_iter().filter_map(|w| if let Work::Do(j) = w { Some(j.request) } else { None }).collect()
    }

    fn done() -> Event {
        Event::Done("Done".into())
    }

    #[test]
    fn a_reminder_waits_until_the_work_is_done() {
        let (mut b, _todo) = bar();
        say(&mut b, "open browser");
        b.hear(Msg::Remind("check the oven".into()));
        assert!(matches!(b.view, View::Working(_)), "the work goes on");
        end(&mut b, Event::Done(String::new()));
        assert_eq!(b.said.as_ref().map(|s| s.0.clone()).as_deref(), Some("Reminder: check the oven"));
        assert!(b.late.is_empty());
    }

    #[test]
    fn one_thing_after_another_is_all_done() {
        let (mut b, todo) = bar();
        say(&mut b, "open browser");
        say(&mut b, "open my gmail");
        say(&mut b, "and then send an email to sam@example.com");
        assert_eq!(started(&todo), ["open browser"]);
        assert!(b.ctl.checkpoint(|| {}).is_ok(), "the first one was never stopped");
        assert!(matches!(b.view, View::Working(_)));
        end(&mut b, done());
        assert_eq!(started(&todo), ["open my gmail"]);
        end(&mut b, done());
        assert_eq!(started(&todo), ["send an email to sam@example.com"]);
        end(&mut b, done());
        assert!(started(&todo).is_empty() && b.ctl.phase() == Phase::Idle);
        // Now the words are for the message, so the AI finds the right box.
        say(&mut b, "type hello Sam");
        assert!(matches!(todo.try_recv(), Ok(Work::Do(j)) if j.steps.is_empty()));
    }

    /// Presses what has this name in the settings, like a screen reader would find it.
    fn press(b: &mut Bar, ctx: &Context, at: Pos2) {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for events in [vec![], vec![], vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            let input = RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, 560.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                b.draw(ui);
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn a_press_on_stop_never_lands_on_what_comes_next() {
        let button = |pressed| egui::Event::PointerButton { pos: pos2(WIDTH - 65.0, 30.0), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let danger = serene_core::review::review(&parse("click x").unwrap()[0], Some("Delete file"), AskMode::WhenItMatters).unwrap();
        for next in [View::Ready, View::Listening(0.0), View::Help, View::Paused, View::Asking(danger, Instant::now())] {
            let (mut b, _todo) = bar();
            let ctx = Context::default();
            ctx.set_fonts(fonts(false));
            b.still = true;
            b.view = View::Working("Typing".into());
            let show = |b: &mut Bar, events: Vec<egui::Event>| {
                let input = RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, 560.0))), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    b.draw(ui);
                });
                out.textures_delta.clear();
            };
            show(&mut b, vec![]);
            show(&mut b, vec![]);
            show(&mut b, vec![egui::Event::PointerMoved(pos2(WIDTH - 65.0, 30.0))]);
            show(&mut b, vec![button(true)]);
            // The press alone stops the typing, so the bar changes before the button is let go.
            b.view = next.clone();
            show(&mut b, vec![button(false)]);
            show(&mut b, vec![]);
            assert_eq!(std::mem::discriminant(&b.view), std::mem::discriminant(&next), "nothing else was pressed");
        }
    }

    #[test]
    fn another_ai_sees_the_screen_only_after_a_yes() {
        let (mut b, _todo) = bar();
        let ctx = Context::default();
        ctx.set_fonts(fonts(false));
        b.saved.ai = 0;
        b.still = true;
        b.settings();
        assert!(matches!(b.view, View::Settings) && !b.mic);
        // ChatGPT is in the middle of the first row, under the word AI.
        press(&mut b, &ctx, pos2(WIDTH / 2.0, 126.0));
        assert!(matches!(b.view, View::MaySee(1)), "it asks first");
        assert_eq!(b.saved.ai, 0);
        b.may_see(1);
        assert!(matches!(b.view, View::Settings) && b.saved.ai == 1 && b.chosen.load(SeqCst) == 1);
        // Gemini is asked about as well. Ollama sends nothing away, so it only needs a model.
        b.pick_ai(shell::GEMINI);
        assert!(matches!(b.view, View::MaySee(shell::GEMINI)) && b.saved.ai == 1);
        b.use_model("small:4b");
        assert!(matches!(b.view, View::Settings) && b.saved.ai == shell::OLLAMA && b.saved.ollama == "small:4b");
        // Going back to this PC needs no question.
        b.pick_ai(0);
        assert!(matches!(b.view, View::Settings) && b.chosen.load(SeqCst) == 0);
        // Done.
        press(&mut b, &ctx, pos2(WIDTH - 50.0, 30.0));
        assert!(matches!(b.view, View::Ready));
    }

    #[test]
    fn a_pasted_key_lands_in_the_box() {
        let (mut b, _todo) = bar();
        let ctx = Context::default();
        ctx.set_fonts(fonts(false));
        (b.view, b.focus) = (View::Key, true);
        let mut show = |events: Vec<egui::Event>| {
            let input = RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, 300.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                b.draw(ui);
            });
            out.textures_delta.clear();
            let asked = out.viewport_output.values().any(|v| v.commands.contains(&ViewportCommand::RequestPaste));
            (b.key.clone(), asked)
        };
        show(vec![]);
        show(vec![]);
        // The Paste button, as in the picture of this screen.
        let at = pos2(WIDTH - 60.0, 44.0);
        let click = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        show(vec![egui::Event::PointerMoved(at)]);
        show(vec![click(true)]);
        assert!(show(vec![click(false)]).1, "the button asks Windows for the copied text");
        // Copying from a web page often brings a line break along.
        let got = show(vec![egui::Event::Paste("sk-ant-pretend-key\n".into())]);
        assert_eq!(got.0.trim(), "sk-ant-pretend-key");
    }

    #[test]
    fn space_allows_but_never_by_accident() {
        let press = |key, modifiers, repeat| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat, modifiers }];
        let (none, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::CTRL);
        let long_ago = || Instant::now() - Duration::from_secs(2);
        let space = press(Key::Space, none, false);
        assert!(says_yes(&space, &mut long_ago()));
        assert!(!says_yes(&space, &mut Instant::now()), "the question only just came up");
        assert!(!says_yes(&press(Key::Space, none, true), &mut long_ago()), "held down since before");
        assert!(!says_yes(&press(Key::Space, ctrl, false), &mut long_ago()), "that's the shortcut");
        assert!(!says_yes(&press(Key::Enter, none, false), &mut long_ago()));
        // Still typing a message: the space between two words isn't an answer.
        let mut keyed = long_ago();
        assert!(!says_yes(&press(Key::O, none, false), &mut keyed) && !says_yes(&space, &mut keyed));
        assert!(says_yes(&press(Key::Enter, ctrl, false), &mut Instant::now()));
    }

    /// Every screen that asks something, with real key presses.
    #[test]
    fn space_says_yes_and_esc_says_no_on_every_question() {
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let danger = || serene_core::review::review(&parse("click x").unwrap()[0], Some("Delete file"), AskMode::WhenItMatters).unwrap();
        let show = |b: &mut Bar, ctx: &Context, events: Vec<egui::Event>| {
            let input = RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, 560.0))), ..Default::default() };
            ctx.run_ui(input, |ui| {
                b.draw(ui);
            })
            .textures_delta
            .clear();
        };
        let open = |view: View| {
            let (mut b, todo) = bar();
            let ctx = Context::default();
            ctx.set_fonts(fonts(false));
            (b.still, b.view) = (true, view);
            show(&mut b, &ctx, vec![]);
            show(&mut b, &ctx, vec![]);
            (b, ctx, todo)
        };
        // A space right as the question comes up doesn't count. One a moment later does.
        let press = |b: &mut Bar, ctx: &Context| {
            show(b, ctx, vec![key(Key::Space)]);
            // Holding it down doesn't count, so it's let go first.
            show(b, ctx, vec![egui::Event::Key { key: Key::Space, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE }]);
            let early = b.view.clone();
            b.keyed = Instant::now() - Duration::from_secs(2);
            show(b, ctx, vec![key(Key::Space)]);
            early
        };
        let (mut b, ctx, _todo) = open(View::MaySee(2));
        b.saved.ai = 0;
        b.view = View::MaySee(1);
        assert!(matches!(press(&mut b, &ctx), View::MaySee(1)));
        assert!(matches!(b.view, View::Settings) && b.saved.ai == 1);
        for view in [View::GetSpeech(1), View::GetSpeech(2), View::Offer] {
            let (mut b, ctx, _todo) = open(view.clone());
            press(&mut b, &ctx);
            assert!(b.progress.is_some_and(|p| p.tongue == if let View::GetSpeech(t) = view { t } else { 0 }));
        }
        // Deleting something is a real question to a task that waits for the answer.
        for (press_it, want) in [(true, Ok(())), (false, Err(serene_core::Halt::NoAnswer))] {
            let (mut b, ctx, _todo) = open(View::Asking(danger(), Instant::now()));
            assert!(b.ctl.begin());
            std::thread::scope(|s| {
                let ctl = b.ctl.clone();
                let asked = s.spawn(move || ctl.ask(Duration::from_millis(400), || {}));
                while b.ctl.phase() != Phase::Asking {
                    std::thread::sleep(Duration::from_millis(1));
                }
                b.keyed = Instant::now() - Duration::from_secs(2);
                show(&mut b, &ctx, vec![key(if press_it { Key::Space } else { Key::Enter })]);
                assert_eq!(asked.join().unwrap(), want, "Enter alone never counts");
            });
        }
    }

    #[test]
    fn started_by_windows_it_listens_only_for_its_name() {
        // Without the wake word, the microphone stays off.
        let (mut b, _todo) = bar();
        (b.mic, b.saved.wake) = (false, false);
        b.signed_in();
        assert!(!b.mic && matches!(b.view, View::Ready));
        // The microphone isn't there yet: it tries again, and says nothing.
        (b.mic, b.view) = (true, View::Listening(0.0));
        b.hear(Msg::Voice(0, Heard::Failed("No microphone.".into())));
        assert!(!b.mic && b.again.is_some() && b.said.is_none() && b.tries == 5);
        // Once somebody opens it, they hear about it.
        b.saved.listen = false;
        b.hear(Msg::Shown);
        assert!(b.again.is_none() && b.tries == 0);
        b.mic = true;
        let turn = b.voice.as_ref().unwrap().turn;
        b.hear(Msg::Voice(turn, Heard::Failed("No microphone.".into())));
        assert!(b.again.is_none() && b.said.is_some());
    }

    #[test]
    fn a_breath_in_the_middle_is_one_sentence() {
        let (mut b, todo) = bar();
        say(&mut b, "find cheap flights");
        assert_eq!(started(&todo), ["find cheap flights"], "clear words start at once");
        say(&mut b, "To London");
        end(&mut b, Event::Stopped("Stopped.".into()));
        b.submit();
        assert_eq!(started(&todo), ["find cheap flights to London"]);
        end(&mut b, done());
        // Much later, or after typing, it's something new.
        b.asked_at = Some(Instant::now() - Duration::from_secs(5));
        say(&mut b, "in Kerala");
        assert_eq!(started(&todo), ["in Kerala"]);
        end(&mut b, done());
        say(&mut b, "type hello");
        end(&mut b, done());
        say(&mut b, "to everyone");
        assert_eq!(started(&todo), ["type hello", "to everyone"]);
    }

    #[test]
    fn the_rest_of_a_sentence_goes_to_the_ai_at_work() {
        let (mut b, todo) = bar();
        say(&mut b, "close all tabs");
        assert_eq!(started(&todo), ["close all tabs"]);
        // What the AI's part does when it begins.
        b.ctl.listen();
        say(&mut b, "and just keep YouTube open");
        assert_eq!(b.ctl.take_added(), ["just keep YouTube open"]);
        assert!(b.queue.is_empty() && matches!(b.view, View::Working(_)));
        end(&mut b, done());
        assert!(started(&todo).is_empty(), "never a request of its own");
        // Said while the question is there, it belongs to the request too.
        say(&mut b, "close all tabs");
        b.ctl.listen();
        b.view = View::Asking(Question { title: "Close all 5 tabs?".into(), detail: String::new(), yes: String::new(), no: String::new(), danger: false }, Instant::now());
        std::thread::scope(|s| {
            let ctl = b.ctl.clone();
            let asked = s.spawn(move || ctl.ask(Duration::from_secs(5), || {}));
            while b.ctl.phase() != Phase::Asking {
                std::thread::sleep(Duration::from_millis(1));
            }
            say(&mut b, "just keep YouTube open");
            assert_eq!(asked.join().unwrap(), Err(serene_core::Halt::Declined));
        });
        assert_eq!(b.ctl.take_added(), ["just keep YouTube open"]);
    }

    #[test]
    fn every_ai_gets_ready_while_you_talk() {
        for ai in 0..3 {
            let (mut b, todo) = bar();
            b.saved.ai = ai;
            begin(&mut b);
            begin(&mut b);
            let all: Vec<usize> = todo.try_iter().filter_map(|w| if let Work::Connect(i) = w { Some(i) } else { None }).collect();
            assert_eq!(all, [ai], "once, and the chosen one");
        }
    }

    #[test]
    fn a_named_button_is_tried_before_the_ai() {
        let (mut b, todo) = bar();
        say(&mut b, "click save");
        let job = todo.try_iter().find_map(|w| if let Work::Do(j) = w { Some(j) } else { None }).unwrap();
        assert!(job.steps.is_empty() && matches!(&job.guess[..], [Command::ClickNamed(n)] if n == "save"));
    }

    #[test]
    fn words_still_on_show_are_not_lost() {
        let (mut b, todo) = bar();
        begin(&mut b);
        b.hear(Msg::Voice(0, Heard::Words { text: "find the cheapest one".into(), clear: false, also: None }));
        assert!(started(&todo).is_empty());
        begin(&mut b);
        assert_eq!(started(&todo), ["find the cheapest one"]);
    }

    #[test]
    fn stop_and_corrections_still_interrupt() {
        let (mut b, todo) = bar();
        say(&mut b, "open browser");
        say(&mut b, "open my gmail");
        say(&mut b, "stop");
        assert_eq!(b.ctl.checkpoint(|| {}), Err(serene_core::Halt::Stopped));
        end(&mut b, Event::Stopped("Stopped.".into()));
        assert_eq!(started(&todo), ["open browser"]);

        say(&mut b, "open notepad");
        say(&mut b, "no, I meant the calculator");
        assert_eq!(b.ctl.checkpoint(|| {}), Err(serene_core::Halt::Stopped));
        end(&mut b, Event::Stopped("Stopped.".into()));
        b.submit();
        assert_eq!(started(&todo), ["open notepad", "no, I meant the calculator"]);
    }

    #[test]
    fn a_cough_stops_nothing_and_a_failure_stops_the_rest() {
        let (mut b, todo) = bar();
        say(&mut b, "open browser");
        begin(&mut b);
        b.hear(Msg::Voice(0, Heard::Missed));
        assert_eq!(b.ctl.checkpoint(|| {}), Ok(false));
        assert!(matches!(b.view, View::Working(_)));
        // Impatience isn't a second request.
        say(&mut b, "Open browser.");
        assert!(b.queue.is_empty());
        say(&mut b, "open my gmail");
        end(&mut b, Event::Failed("I can’t find a browser.".into()));
        assert_eq!(started(&todo), ["open browser"]);
        assert!(b.said.as_ref().unwrap().0.contains("open my gmail") && b.queue.is_empty());
        // Turning the microphone off mid-word lets the task go on.
        say(&mut b, "open notepad");
        begin(&mut b);
        b.stop_listening();
        assert_eq!(b.ctl.checkpoint(|| {}), Ok(false));
        assert!(matches!(b.view, View::Working(_)));
    }
}
