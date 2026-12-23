//! Setup is one dive down a rope. Every screen asks one thing and has one main
//! button, and every screen but the first has a way back.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod install;
mod sea;

use eframe::egui::{self, *};
use serene_windows::{draw, shell};
use install::{Choices, Places};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sea::Sea;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;

static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.bin"));

const SIZE: Vec2 = vec2(720.0, 540.0);
/// The words start here. The rope is to the left.
const LEFT: f32 = 112.0;
const RIGHT: f32 = 672.0;
const SOFT: Color32 = Color32::from_rgb(200, 232, 218);
const SKY: Color32 = Color32::from_rgb(52, 211, 153);
const INK: Color32 = Color32::from_rgb(3, 26, 20);
const RED: Color32 = Color32::from_rgb(255, 120, 120);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Welcome,
    Options,
    Ai,
    Keys,
    Working,
    Ready,
    Remove,
    Removed,
}
use Step::*;

enum News {
    At(f32, String),
    End(Result<(), String>),
}

struct Setup {
    places: Places,
    me: PathBuf,
    step: Step,
    since: Instant,
    picked: Choices,
    update: bool,
    everything: bool,
    sea: Sea,
    news: Option<Receiver<News>>,
    part: f32,
    doing: String,
    wrong: Option<String>,
    logo: Option<TextureHandle>,
    still: bool,
    began: Instant,
}

fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    let base = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, file) in [(FontFamily::Proportional, "segoeui.ttf"), (FontFamily::Name("semi".into()), "seguisb.ttf")] {
        let mut list = base.clone();
        if let Ok(data) = std::fs::read(dir.join(file)) {
            f.font_data.insert(file.into(), Arc::new(FontData::from_owned(data)));
            list.insert(0, file.into());
        }
        f.families.insert(family, list);
    }
    f
}

fn words(ui: &Ui, at: Pos2, text: &str, font: FontId, colour: Color32, wide: f32) -> f32 {
    let g = ui.painter().layout(text.into(), font, colour, wide);
    let high = g.size().y;
    ui.painter().galley(at, g, colour);
    high
}

/// How much something is pointed at, from 0 to 1.
fn over(ui: &Ui, re: &Response) -> f32 {
    ui.ctx().animate_bool_with_time(re.id.with("over"), re.hovered() || re.has_focus(), ui.style().animation_time)
}

fn ringed(ui: &Ui, re: &Response, corner: f32) {
    if re.has_focus() {
        ui.painter().rect_stroke(re.rect.expand(3.0), corner + 3.0, Stroke::new(2.0, SKY), StrokeKind::Middle);
    }
}

/// The main button, at the bottom right. Enter presses it too.
fn main_button(ui: &mut Ui, text: &str, fill: Color32) -> bool {
    let g = ui.painter().layout_no_wrap(text.into(), semi(16.0), INK);
    let wide = g.size().x + 52.0;
    let r = Rect::from_min_size(pos2(RIGHT - wide, SIZE.y - 72.0), vec2(wide, 44.0));
    let re = ui.interact(r, Id::unique("main"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    re.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let o = over(ui, &re);
    let down = re.is_pointer_button_down_on() as u8 as f32;
    ui.painter().rect_filled(r.shrink(1.5 * down), 22.0, fill.lerp_to_gamma(INK, 0.12 * o));
    ui.painter().galley(r.center() - g.size() / 2.0, g, INK);
    ringed(ui, &re, 22.0);
    let nobody = ui.memory(|m| m.focused().is_none());
    re.clicked() || (nobody && ui.input(|i| i.key_pressed(Key::Enter)))
}

/// A quieter choice, such as Back.
fn quiet_button(ui: &mut Ui, x: f32, text: &str) -> bool {
    let g = ui.painter().layout_no_wrap(text.into(), semi(15.0), Color32::WHITE);
    let r = Rect::from_min_size(pos2(x, SIZE.y - 72.0), vec2(g.size().x + 36.0, 44.0));
    let re = ui.interact(r, Id::unique(text), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    re.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    ui.painter().rect_filled(r, 22.0, Color32::from_white_alpha((18.0 + 24.0 * over(ui, &re)) as u8));
    ui.painter().galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    ringed(ui, &re, 22.0);
    re.clicked()
}

/// A whole row that works as a switch.
fn switch(ui: &mut Ui, r: Rect, title: &str, detail: &str, on: &mut bool) {
    let re = ui.interact(r, Id::unique(title), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if re.clicked() {
        *on = !*on;
    }
    let now = *on;
    re.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, now, title));
    ui.painter().rect_filled(r, 14.0, Color32::from_white_alpha((14.0 + 14.0 * over(ui, &re)) as u8));
    ringed(ui, &re, 14.0);
    words(ui, r.min + vec2(20.0, 13.0), title, semi(16.0), Color32::WHITE, r.width() - 110.0);
    words(ui, r.min + vec2(20.0, 36.0), detail, FontId::proportional(14.0), SOFT, r.width() - 110.0);
    let t = ui.ctx().animate_bool_with_time(re.id.with("on"), now, ui.style().animation_time);
    let s = Rect::from_center_size(pos2(r.right() - 44.0, r.center().y), vec2(46.0, 26.0));
    ui.painter().rect_filled(s, 13.0, Color32::from_white_alpha(60).lerp_to_gamma(SKY, t));
    ui.painter().circle_filled(pos2(egui::lerp(s.left() + 13.0..=s.right() - 13.0, t), s.center().y), 9.5, Color32::WHITE);
}

/// One of a few, with a dot that fills.
fn choice(ui: &mut Ui, r: Rect, title: &str, detail: &str, chosen: bool) -> bool {
    let re = ui.interact(r, Id::unique(title), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    re.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, title));
    let t = ui.ctx().animate_bool_with_time(re.id.with("on"), chosen, ui.style().animation_time);
    ui.painter().rect_filled(r, 14.0, Color32::from_white_alpha((14.0 + 14.0 * over(ui, &re).max(t)) as u8));
    if t > 0.0 {
        ui.painter().rect_stroke(r, 14.0, Stroke::new(2.0, SKY.gamma_multiply(t)), StrokeKind::Inside);
    }
    ringed(ui, &re, 14.0);
    let c = pos2(r.left() + 30.0, r.center().y);
    ui.painter().circle_stroke(c, 9.0, Stroke::new(2.0, SOFT.lerp_to_gamma(SKY, t)));
    ui.painter().circle_filled(c, 5.0 * t, SKY);
    if detail.is_empty() {
        let g = ui.painter().layout_no_wrap(title.into(), semi(16.0), Color32::WHITE);
        ui.painter().galley(pos2(r.left() + 54.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
    } else {
        words(ui, r.min + vec2(54.0, 11.0), title, semi(16.0), Color32::WHITE, r.width() - 74.0);
        words(ui, r.min + vec2(54.0, 34.0), detail, FontId::proportional(14.0), SOFT, r.width() - 74.0);
    }
    re.clicked()
}

impl Setup {
    fn new(ctx: &Context, places: Places, me: PathBuf, removing: bool) -> Self {
        ctx.set_fonts(fonts());
        ctx.set_visuals(Visuals::dark());
        shell::set_motion(places.smooth());
        let still = !shell::animations_on();
        ctx.all_styles_mut(|s| s.animation_time = if still { 0.0 } else { 0.1 });
        let (picked, update) = (places.choices(), places.updating());
        Setup {
            places,
            me,
            step: if removing { Remove } else { Welcome },
            since: Instant::now(),
            picked,
            update,
            everything: false,
            sea: Sea::new(still),
            news: None,
            part: 0.0,
            doing: String::new(),
            wrong: None,
            logo: None,
            still,
            began: Instant::now(),
        }
    }

    fn go(&mut self, ctx: &Context, step: Step) {
        (self.step, self.since) = (step, Instant::now());
        // The next screen starts with its own main button.
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    /// How deep each screen is, from the surface to the bottom.
    fn depth(&self) -> f32 {
        match self.step {
            Welcome => 0.0,
            Options => 0.22,
            Ai => 0.44,
            Keys => 0.64,
            Working => 0.64 + 0.3 * self.part,
            Ready => 1.0,
            Remove => 0.5,
            Removed => 0.0,
        }
    }

    fn work(&mut self, ctx: &Context, removing: bool) {
        let (tx, rx) = channel();
        (self.news, self.wrong, self.part) = (Some(rx), None, 0.0);
        self.doing = if removing { "Removing Serene".into() } else { "Starting".into() };
        let (places, me, picked, everything, ctx) = (self.places.clone(), self.me.clone(), self.picked, self.everything, ctx.clone());
        std::thread::spawn(move || {
            let end = if removing {
                install::remove(&places, &me, everything)
            } else {
                install::install(&places, picked, PAYLOAD, &me, &|n, what| {
                    let _ = tx.send(News::At(n, what.into()));
                    ctx.request_repaint();
                })
            };
            let _ = tx.send(News::End(end));
            ctx.request_repaint();
        });
    }

    fn hear(&mut self, ctx: &Context) {
        while let Some(n) = self.news.as_ref().and_then(|r| r.try_recv().ok()) {
            match n {
                News::At(part, what) => (self.part, self.doing) = (part, what),
                News::End(end) => {
                    self.news = None;
                    match end {
                        Ok(()) => self.go(ctx, if self.step == Remove { Removed } else { Ready }),
                        Err(why) => self.wrong = Some(why),
                    }
                }
            }
        }
    }

    fn title(&self, ui: &Ui, y: f32, title: &str, detail: &str) {
        let h = words(ui, pos2(LEFT, y), title, semi(34.0), Color32::WHITE, RIGHT - LEFT);
        words(ui, pos2(LEFT, y + h + 8.0), detail, FontId::proportional(17.0), SOFT, RIGHT - LEFT);
    }

    /// The bar, as it will look on the desktop, with a request being typed.
    fn sample(&self, ui: &Ui) {
        const SAY: [&str; 3] = ["Open WhatsApp and message Alina", "Find me a pink Instax Mini", "Open the invoices folder"];
        let t = if self.still { 1.6 } else { self.began.elapsed().as_secs_f32() };
        let (which, t) = ((t / 3.4) as usize % SAY.len(), t % 3.4);
        let text = SAY[which];
        let n = ((t * 30.0) as usize).min(text.len());
        let r = Rect::from_min_size(pos2(LEFT, 138.0), vec2(430.0, 62.0));
        ui.painter().rect_filled(r.translate(vec2(0.0, 5.0)).expand(1.0), 31.0, Color32::from_black_alpha(60));
        ui.painter().rect_filled(r, 31.0, Color32::from_rgb(10, 10, 10));
        let c = pos2(r.left() + 32.0, r.center().y);
        let part = (n as f32 / text.len() as f32).max(0.02);
        for i in 0..64 {
            let (a, b) = (i as f32 / 64.0, (i + 1) as f32 / 64.0);
            let at = |t: f32| c + Vec2::angled(t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2) * 14.5;
            let [x, y, z] = draw::ring_colour(a);
            let ink = if a < part { Color32::from_rgb(x, y, z) } else { Color32::from_gray(64) };
            ui.painter().line_segment([at(a), at(b + 0.004)], Stroke::new(6.0, ink));
        }
        let g = ui.painter().layout_no_wrap(text[..n].into(), FontId::proportional(17.0), Color32::WHITE);
        let end = r.left() + 62.0 + g.size().x;
        ui.painter().galley(pos2(r.left() + 62.0, c.y - g.size().y / 2.0), g, Color32::WHITE);
        if n < text.len() {
            ui.painter().line_segment([pos2(end + 2.0, c.y - 10.0), pos2(end + 2.0, c.y + 10.0)], Stroke::new(1.5, SKY));
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        self.sample(ui);
        if self.update {
            self.title(ui, 262.0, "A new Serene", "Serene is already on this PC. Your choices stay as they are, and you can change them on the way.");
        } else {
            self.title(ui, 262.0, "Your computer, by voice", "Say what you want, or type it. Serene sees your screen and does the clicking.");
        }
        if main_button(ui, if self.update { "Update now" } else { "Set up Serene" }, Color32::WHITE) {
            let next = if self.update { Working } else { Options };
            self.go(ui.ctx(), next);
            if self.update {
                self.work(ui.ctx(), false);
            }
        }
        if self.update && quiet_button(ui, LEFT, "Change my choices") {
            self.go(ui.ctx(), Options);
        }
    }

    fn options(&mut self, ui: &mut Ui) {
        self.title(ui, 56.0, "Make it yours", "You can change all of this later.");
        let row = |i: usize| Rect::from_min_size(pos2(LEFT, 162.0 + i as f32 * 78.0), vec2(RIGHT - LEFT, 68.0));
        switch(ui, row(0), "Add it to the desktop", "It’s always in the Start menu too.", &mut self.picked.desktop);
        switch(ui, row(1), "Start with Windows", "It waits out of sight until you call it.", &mut self.picked.login);
        switch(ui, row(2), "Listen when it opens", "The microphone turns on with the bar, and Esc turns it off.", &mut self.picked.listen);
        let size = (PAYLOAD.len() as f32 * 2.0 / 1e6).ceil().max(1.0);
        words(ui, pos2(LEFT, 408.0), &format!("Takes {size:.0} MB. Only for you on this PC, so no administrator is needed."), FontId::proportional(14.0), SOFT, RIGHT - LEFT);
        self.ways(ui, "Continue", Welcome, Ai);
    }

    fn ai(&mut self, ui: &mut Ui) {
        self.title(ui, 56.0, "Choose your AI", "It works out the harder requests. Simple ones always stay on this PC.");
        let row = |i: usize| Rect::from_min_size(pos2(LEFT, 148.0 + i as f32 * 39.0), vec2(RIGHT - LEFT, 35.0));
        for (at, i) in [1, shell::CLAUDE, shell::GEMINI, shell::ANTIGRAVITY, shell::OLLAMA, 0].into_iter().enumerate() {
            if choice(ui, row(at), shell::AIS[i], "", self.picked.ai == i) {
                self.picked.ai = i;
            }
        }
        let note = match self.picked.ai {
            1 => "Uses your ChatGPT plan, through OpenAI’s Codex app. With each request, Serene sends OpenAI what you said and what’s in the window you’re using, including anything private in it.",
            shell::CLAUDE => "Uses an Anthropic API key, which you add later. They charge for each request. Serene sends them what you said and what’s in the window you’re using, including anything private in it.",
            shell::GEMINI => "Uses a Google API key, which you add later. Serene sends Google what you said and what’s in the window you’re using, including anything private in it. With a free key, they may use that to improve their products.",
            shell::ANTIGRAVITY => "Uses your Google Antigravity plan, through Google’s Antigravity CLI, signed in. Serene sends Google what you said and what’s in the window you’re using, including anything private in it.",
            shell::OLLAMA => "Uses a model you have in the Ollama app. Nothing you say and nothing on your screen leaves this PC. Choose the model in the settings.",
            _ => "Free and private, and less clever. Serene offers the 1.9 GB download. Nothing you say and nothing on your screen leaves this PC.",
        };
        words(ui, pos2(LEFT, 384.0), note, FontId::proportional(15.0), Color32::WHITE, RIGHT - LEFT);
        let go = ["Keep it on this PC", "Allow and use ChatGPT", "Allow and use Claude", "Allow and use Gemini", "Use Ollama", "Allow and use Antigravity"][self.picked.ai.min(5)];
        self.ways(ui, go, Options, Keys);
    }

    fn keys(&mut self, ui: &mut Ui) {
        self.title(ui, 56.0, "Call it from anywhere", "Press these keys in any app to open the bar.");
        // The keys go down when you press them.
        let name = shell::SHORTCUTS[self.picked.shortcut].0;
        let mut x = LEFT;
        for k in name.split(" + ") {
            let down = ui.input(|i| match k {
                "Ctrl" => i.modifiers.ctrl,
                "Shift" => i.modifiers.shift,
                "Alt" => i.modifiers.alt,
                "Space" => i.key_down(Key::Space),
                _ => i.key_down(Key::F),
            });
            let t = ui.ctx().animate_bool_with_time(Id::unique(("key", k)), down, ui.style().animation_time * 0.7);
            let wide = if k == "Space" { 190.0 } else { 88.0 };
            let top = Rect::from_min_size(pos2(x, 158.0 + 8.0 * t), vec2(wide, 70.0));
            ui.painter().rect_filled(Rect::from_min_max(top.min, pos2(top.right(), 238.0)), 14.0, Color32::from_rgb(134, 182, 162));
            ui.painter().rect_filled(top, 14.0, Color32::WHITE.lerp_to_gamma(SKY, t));
            ui.painter().text(top.center(), Align2::CENTER_CENTER, k, semi(19.0), INK);
            x += wide + 12.0;
        }
        for (i, s) in shell::SHORTCUTS.iter().enumerate() {
            let (c, r) = ((i % 2) as f32, (i / 2) as f32);
            let wide = (RIGHT - LEFT - 12.0) / 2.0;
            let at = Rect::from_min_size(pos2(LEFT + c * (wide + 12.0), 276.0 + r * 64.0), vec2(wide, 54.0));
            if choice(ui, at, s.0, "", self.picked.shortcut == i) {
                self.picked.shortcut = i;
                // Trying the keys mustn't press this row again.
                ui.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
        }
        let go = if self.update { "Update Serene" } else { "Install Serene" };
        if self.ways(ui, go, Ai, Working) {
            self.work(ui.ctx(), false);
        }
    }

    /// True when they went on.
    fn ways(&mut self, ui: &mut Ui, go: &str, back: Step, next: Step) -> bool {
        if quiet_button(ui, LEFT, "Back") {
            self.go(ui.ctx(), back);
            return false;
        }
        let on = main_button(ui, go, Color32::WHITE);
        if on {
            self.go(ui.ctx(), next);
        }
        on
    }

    fn working(&mut self, ui: &mut Ui) {
        if let Some(why) = self.wrong.clone() {
            self.title(ui, 200.0, "That didn’t work", &why);
            if quiet_button(ui, LEFT, "Back") {
                self.go(ui.ctx(), Keys);
            } else if main_button(ui, "Try again", Color32::WHITE) {
                self.work(ui.ctx(), false);
            }
            return;
        }
        self.title(ui, 200.0, if self.update { "Updating Serene" } else { "Installing Serene" }, &self.doing);
        let r = Rect::from_min_size(pos2(LEFT, 304.0), vec2(RIGHT - LEFT, 6.0));
        let part = ui.ctx().animate_value_with_time(Id::unique("part"), self.part, if self.still { 0.0 } else { 0.15 });
        ui.painter().rect_filled(r, 3.0, Color32::from_white_alpha(36));
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2((r.width() * part).max(6.0), 6.0)), 3.0, SKY);
        let re = ui.interact(r, Id::unique("progress"), Sense::hover());
        re.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &self.doing));
    }

    fn ready(&mut self, ui: &mut Ui) {
        let logo = self.logo.get_or_insert_with(|| {
            let p = draw::icon(256);
            let image = ColorImage::from_rgba_premultiplied([256, 256], p.data());
            ui.ctx().load_texture("logo", image, TextureOptions::LINEAR)
        });
        let r = Rect::from_min_size(pos2(LEFT, 92.0), vec2(112.0, 112.0));
        ui.painter().image(logo.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        let keys = shell::SHORTCUTS[self.picked.shortcut].0;
        let mut text = format!("Press {keys} in any app, then say or type what you want.");
        match self.picked.ai {
            shell::CLAUDE => text += " Add your Claude key in the settings, under AI.",
            shell::GEMINI => text += " Add your Gemini key in the settings, under AI.",
            shell::OLLAMA => text += " Choose an Ollama model in the settings, under AI.",
            _ => {}
        }
        self.title(ui, 250.0, "Serene is ready", &text);
        if quiet_button(ui, LEFT, "Close") {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if main_button(ui, "Open Serene", Color32::WHITE) {
            match std::process::Command::new(self.places.app()).spawn() {
                Ok(_) => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                Err(_) => {
                    self.wrong = Some("Serene didn’t start. Install it once more.".into());
                    self.go(ui.ctx(), Working);
                }
            }
        }
    }

    fn remove(&mut self, ui: &mut Ui) {
        let why = self.wrong.clone().unwrap_or("The app and its shortcuts go. Your choices stay in case you come back.".into());
        self.title(ui, 120.0, "Remove Serene?", &why);
        let r = Rect::from_min_size(pos2(LEFT, 262.0), vec2(RIGHT - LEFT, 68.0));
        switch(ui, r, "Delete everything else too", "Your choices, the Claude key and the local AI. This can’t be undone.", &mut self.everything);
        if self.news.is_some() {
            words(ui, pos2(LEFT, SIZE.y - 60.0), &self.doing, FontId::proportional(15.0), SOFT, 400.0);
            return;
        }
        if quiet_button(ui, LEFT, "Keep it") {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if main_button(ui, "Remove", RED) {
            self.work(ui.ctx(), true);
        }
    }

    fn removed(&mut self, ui: &mut Ui) {
        self.title(ui, 262.0, "Serene is removed", if self.everything { "Nothing of it is left on this PC." } else { "Your choices are still here if you install it again." });
        if main_button(ui, "Close", Color32::WHITE) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn close_button(&self, ui: &mut Ui) {
        let r = Rect::from_min_size(pos2(SIZE.x - 46.0, 0.0), vec2(46.0, 36.0));
        let re = ui.interact(r, Id::unique("close"), Sense::click());
        re.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close setup"));
        ui.painter().rect_filled(r, 0.0, Color32::from_white_alpha((40.0 * over(ui, &re)) as u8));
        let c = r.center();
        for d in [vec2(5.0, 5.0), vec2(5.0, -5.0)] {
            ui.painter().line_segment([c - d, c + d], Stroke::new(1.4, Color32::WHITE));
        }
        // Halfway through copying is no time to leave.
        if re.clicked() && self.news.is_none() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        let depth = self.depth();
        self.sea.paint(ui, SIZE, depth);
        let grab = ui.interact(Rect::from_min_size(Pos2::ZERO, vec2(SIZE.x - 46.0, 48.0)), Id::unique("move"), Sense::drag());
        if grab.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        // Going down, so the next screen comes up from below. Short, and once.
        let t = if self.still { 1.0 } else { (self.since.elapsed().as_secs_f32() / 0.22).min(1.0) };
        let e = 1.0 - (1.0 - t).powi(3);
        let area = Rect::from_min_size(Pos2::ZERO, SIZE);
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.set_opacity(e);
            let layer = ui.layer_id();
            let from = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
            match self.step {
                Welcome => self.welcome(ui),
                Options => self.options(ui),
                Ai => self.ai(ui),
                Keys => self.keys(ui),
                Working => self.working(ui),
                Ready => self.ready(ui),
                Remove => self.remove(ui),
                Removed => self.removed(ui),
            }
            if e < 1.0 {
                let to = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
                ui.ctx().graphics_mut(|g| g.entry(layer).transform_range(from, to, emath::TSTransform::from_translation(vec2(0.0, 18.0 * (1.0 - e)))));
            }
        });
        self.close_button(ui);
    }
}

impl eframe::App for Setup {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.hear(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
        if !self.still {
            ui.ctx().request_repaint();
        }
    }
}

fn round_corners(cc: &eframe::CreationContext<'_>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::*;
    let Ok(h) = cc.window_handle() else { return };
    if let RawWindowHandle::Win32(h) = h.as_raw() {
        let round = DWMWCP_ROUND.0;
        let _ = unsafe { DwmSetWindowAttribute(HWND(h.hwnd.get() as *mut _), DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4) };
    }
}

fn options() -> eframe::NativeOptions {
    let icon = draw::icon(64);
    let viewport = ViewportBuilder::default()
        .with_title("Serene Setup")
        .with_inner_size(SIZE)
        .with_decorations(false)
        .with_resizable(false)
        .with_icon(IconData { rgba: icon.data().to_vec(), width: 64, height: 64 });
    eframe::NativeOptions { viewport, centered: true, ..Default::default() }
}

fn main() -> eframe::Result {
    serene_windows::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(debug_assertions)]
    if let [flag, folder] = &args[..] {
        if flag == "--shots" {
            return shots(folder.into());
        }
    }
    let (Some(places), Ok(me)) = (Places::real(), std::env::current_exe()) else { return Ok(()) };
    let removing = args.iter().any(|a| a == "--remove");
    eframe::run_native(
        "Serene Setup",
        options(),
        Box::new(move |cc| {
            round_corners(cc);
            Ok(Box::new(Setup::new(&cc.egui_ctx, places, me, removing)))
        }),
    )
}

/// Saves a picture of every screen. Nothing is installed.
#[cfg(debug_assertions)]
fn shots(folder: PathBuf) -> eframe::Result {
    struct Shots(Setup, usize, usize, PathBuf);
    type Scene = (&'static str, Step, fn(&mut Setup));
    const SCENES: [Scene; 12] = [
        ("1-welcome", Welcome, |_| {}),
        ("2-options", Options, |_| {}),
        ("3-ai-local", Ai, |s| s.picked.ai = 0),
        ("4-ai-chatgpt", Ai, |s| s.picked.ai = 1),
        ("4-ai-gemini", Ai, |s| s.picked.ai = shell::GEMINI),
        ("5-keys", Keys, |_| {}),
        ("6-working", Working, |s| (s.part, s.doing) = (0.55, "Copying Serene".into())),
        ("7-wrong", Working, |s| s.wrong = Some("Serene is still open. Quit it from its menu, then try again.".into())),
        ("8-ready", Ready, |_| {}),
        ("9-update", Welcome, |s| s.update = true),
        ("10-remove", Remove, |_| {}),
        ("11-removed", Removed, |_| {}),
    ];
    impl eframe::App for Shots {
        fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
            let (name, step, set) = SCENES[self.1];
            if self.2 == 0 {
                (self.0.wrong, self.0.update, self.0.part) = (None, false, 0.0);
                (self.0.step, self.0.since) = (step, Instant::now());
                set(&mut self.0);
            }
            self.0.draw(ui);
            self.2 += 1;
            if self.2 == 70 {
                let file = self.3.join(format!("{name}.png"));
                ui.ctx().request_screenshot(move |image| {
                    let mut p = tiny_skia::Pixmap::new(image.width() as u32, image.height() as u32).unwrap();
                    p.data_mut().copy_from_slice(image.as_raw());
                    p.save_png(file).unwrap();
                });
            }
            if self.2 > 75 {
                (self.1, self.2) = (self.1 + 1, 0);
                if self.1 == SCENES.len() {
                    std::process::exit(0);
                }
            }
            ui.ctx().request_repaint();
        }
    }
    std::fs::create_dir_all(&folder).unwrap();
    // Made-up places, so the pictures don't depend on this PC.
    let none = folder.join("none");
    let places = Places {
        folder: none.clone(),
        start_menu: none.clone(),
        desktop: none.clone(),
        settings: none.clone(),
        data: none,
        entry: "Software\\Serene pictures".into(),
        login: "Serene pictures".into(),
        claude_key: "Serene pictures".into(),
        real: false,
    };
    let mut o = options();
    o.viewport = o.viewport.with_active(false);
    eframe::run_native("Serene Setup pictures", o, Box::new(move |cc| Ok(Box::new(Shots(Setup::new(&cc.egui_ctx, places, PathBuf::new(), false), 0, 0, folder)))))
}
