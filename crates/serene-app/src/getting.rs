//! The local AI download, running beside everything else.
use crate::bar::Msg;
use serene_ai::download::{self, Trouble};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum News {
    Here(u64),
    Ready,
    Stopped,
    Failed(String),
}

pub struct Getting {
    tx: Sender<Msg>,
    ctx: eframe::egui::Context,
    warm: Sender<()>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Getting {
    pub fn new(tx: Sender<Msg>, ctx: eframe::egui::Context, warm: Sender<()>) -> Self {
        Getting { tx, ctx, warm, stop: Arc::default(), thread: None }
    }

    pub fn start(&mut self, files: Vec<download::Part>) {
        let before = self.thread.take();
        self.stop = Arc::default();
        let (tx, ctx, warm, stop) = (self.tx.clone(), self.ctx.clone(), self.warm.clone(), self.stop.clone());
        self.thread = Some(std::thread::spawn(move || {
            // Two downloads must never write to the same file.
            if let Some(b) = before {
                let _ = b.join();
            }
            let tell = |n| {
                let _ = tx.send(Msg::Getting(n));
                ctx.request_repaint();
            };
            let Some(folder) = download::home() else {
                return tell(News::Failed("Windows didn’t say where to save the download.".into()));
            };
            if let Err(why) = download::check_pc(&folder, &files) {
                return tell(News::Failed(why));
            }
            let mut last: Option<Instant> = None;
            let end = download::get(&files, &folder, &stop, &mut |n| {
                if last.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
                    last = Some(Instant::now());
                    tell(News::Here(n));
                }
            });
            tell(match end {
                Ok(()) => {
                    let _ = warm.send(());
                    News::Ready
                }
                Err(Trouble::Stopped) => News::Stopped,
                Err(Trouble::Failed(why)) => News::Failed(why),
            });
        }));
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
