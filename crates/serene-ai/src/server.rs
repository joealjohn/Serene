//! Starts the engine that runs the model on this PC, and talks to it. It only
//! listens on this PC, on a random port, and needs a password made each time.
use serene_core::{Control, Halt};
use serde_json::Value;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const MODEL: &str = "Qwen3VL-2B-Instruct-Q4_K_M.gguf";
pub const EYES: &str = "mmproj-Qwen3VL-2B-Instruct-F16.gguf";
/// Seconds without a request before it gives the graphics memory back.
const QUIET: u64 = 600;
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The folder with the model and the engine, if everything is there.
pub fn folder() -> Option<PathBuf> {
    find(&[MODEL, EYES, "engine/llama-server.exe"])
}

/// The first local AI folder that has all of these files.
pub(crate) fn find(files: &[&str]) -> Option<PathBuf> {
    let whole = |p: &Path| files.iter().all(|f| p.join(f).is_file());
    let exe = std::env::current_exe().ok();
    let near = exe.iter().flat_map(|e| e.ancestors().skip(1)).map(|p| p.join("local-ai"));
    let home = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Serene").join("local-ai"));
    // The installer writes down where it found one, so it isn't downloaded twice.
    let told = home.as_ref().and_then(|h| std::fs::read_to_string(h.with_extension("txt")).ok()).map(|t| PathBuf::from(t.trim())).filter(|p| p.is_absolute());
    near.chain(home).chain(told).find(|p| whole(p))
}

pub(crate) struct Running {
    pub child: Child,
    pub port: u16,
    pub password: String,
}

pub(crate) fn free_port() -> Option<u16> {
    Some(TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port())
}

pub(crate) fn secret() -> String {
    let part = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", part(), part())
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Server {
    folder: PathBuf,
    running: Option<Running>,
    used: Option<Instant>,
    /// The graphics card didn't work, so use the processor.
    plain: bool,
    /// Extra engine options, used for measuring.
    pub options: Vec<String>,
}

fn failed(text: &str) -> Halt {
    Halt::Failed(text.into())
}

impl Server {
    pub fn new(folder: PathBuf) -> Self {
        Server { folder, running: None, used: None, plain: false, options: vec![] }
    }

    /// Loaded, and not about to give its memory back.
    pub fn awake(&mut self) -> bool {
        self.alive() && self.used.is_some_and(|t| t.elapsed() < Duration::from_secs(QUIET - 60))
    }

    fn alive(&mut self) -> bool {
        self.running.as_mut().is_some_and(|r| matches!(r.child.try_wait(), Ok(None)))
    }

    /// Loads the model if it isn't loaded. Stop works while it loads.
    pub fn ready(&mut self, ctl: &Control) -> Result<(), Halt> {
        if self.alive() {
            return Ok(());
        }
        self.running = None;
        match self.launch(ctl) {
            Err(Halt::Failed(_)) if !self.plain => {
                self.plain = true;
                self.launch(ctl)
            }
            other => other,
        }
    }

    fn launch(&mut self, ctl: &Control) -> Result<(), Halt> {
        let port = free_port().ok_or_else(|| failed("I couldn’t start the local AI."))?;
        let password = secret();
        let child = Command::new(self.folder.join("engine").join("llama-server.exe"))
            // Short names, because the engine can't open every kind of path.
            .current_dir(&self.folder)
            .args(["--host", "127.0.0.1", "--port", &port.to_string(), "--model", MODEL, "--mmproj", EYES])
            .args(["--ctx-size", "8192", "--parallel", "2", "--kv-unified", "--offline", "--no-webui", "--no-slots", "--jinja"])
            // Give the graphics memory back after ten quiet minutes.
            .args(["--sleep-idle-seconds", &QUIET.to_string(), "--cache-ram", "0"])
            .args(if self.plain { &["--device", "none"][..] } else { &[] })
            .args(&self.options)
            .env("LLAMA_API_KEY", &password)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(self.folder.join("engine.log")).map_or_else(|_| Stdio::null(), Stdio::from))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|_| failed("I couldn’t start the local AI."))?;
        serene_windows::end_with_us(&child);
        let mut r = Running { child, port, password };
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            ctl.wait(Duration::from_millis(60))?;
            if !matches!(r.child.try_wait(), Ok(None)) {
                return Err(failed("The local AI stopped while loading. Close some apps and try again."));
            }
            if matches!(send(&r, "GET", "/health", "text/plain", b"", ctl, until), Ok((200, _))) {
                break;
            }
            if Instant::now() > until {
                return Err(failed("The local AI took too long to load."));
            }
        }
        self.running = Some(r);
        Ok(())
    }

    /// Sends one chat request and returns the whole reply.
    pub fn chat(&mut self, body: &Value, ctl: &Control) -> Result<Value, Halt> {
        self.ready(ctl)?;
        let r = self.running.as_ref().unwrap();
        let until = Instant::now() + Duration::from_secs(90);
        let (code, text) = send(r, "POST", "/v1/chat/completions", "application/json", body.to_string().as_bytes(), ctl, until)?;
        self.used = Some(Instant::now());
        if code != 200 {
            return Err(failed("The local AI couldn’t handle that. Try a shorter request."));
        }
        serde_json::from_str(&text).map_err(|_| failed("The local AI sent back something I can’t read."))
    }

    pub fn words(&mut self, body: &Value, ctl: &Control) -> Result<String, Halt> {
        let v = self.chat(body, ctl)?;
        let c = &v["choices"][0];
        if c["finish_reason"] != "stop" {
            return Err(failed("The local AI didn’t finish its answer. Try a simpler request."));
        }
        c["message"]["content"].as_str().map(str::to_string).ok_or_else(|| failed("The local AI didn’t answer."))
    }
}

/// Closing the connection is what makes the engine stop, so this keeps checking
/// for Stop while it waits.
pub(crate) fn send(r: &Running, how: &str, path: &str, kind: &str, body: &[u8], ctl: &Control, until: Instant) -> Result<(u16, String), Halt> {
    let lost = || failed("I lost touch with the local AI. Try again.");
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], r.port).into(), Duration::from_secs(2)).map_err(|_| lost())?;
    s.set_read_timeout(Some(Duration::from_millis(40))).map_err(|_| lost())?;
    let head = format!(
        "{how} {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n",
        r.password,
        body.len()
    );
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(body)).map_err(|_| lost())?;
    let (mut all, mut buf) = (vec![], [0u8; 16384]);
    loop {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => all.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                ctl.wait(Duration::ZERO)?;
                if Instant::now() > until {
                    return Err(failed("The local AI took too long."));
                }
            }
            Err(_) => return Err(lost()),
        }
        if all.len() > 4_000_000 {
            return Err(lost());
        }
    }
    let text = String::from_utf8_lossy(&all);
    let (head, body) = text.split_once("\r\n\r\n").ok_or_else(lost)?;
    let code = head.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or_else(lost)?;
    Ok((code, body.to_string()))
}
