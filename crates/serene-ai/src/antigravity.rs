//! Google Antigravity, through Google's own program and the sign-in it already has.
//! Google's terms allow another app to run that program over the agent client
//! protocol, and forbid using its sign-in in any other way. Serene never sees it.
//!
//! Antigravity does the thinking. Its own tools could run commands and change files, so
//! every one that asks is refused. It gets Serene's one tool, which it reaches through a
//! small go-between: it starts Serene once more, and that only passes lines on.
use crate::hands;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use serene_core::{Control, Crew, Halt, Pilot, Seen};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Serene started with this only passes lines between Antigravity and the Serene
/// that's really running.
pub const RELAY: &str = "--relay";
const SERVER: &str = "serene";
const SIGN_IN: &str = "Sign in to Antigravity first: press Sign in, in the settings under AI.";
const LOST: &str = "I lost the connection to Antigravity. Ask me again.";
const PATIENCE: Duration = Duration::from_secs(150);

type Make = Box<dyn Fn() -> Option<Command> + Send>;

pub struct Antigravity {
    make: Make,
    live: Option<Live>,
}

enum Word {
    /// From Antigravity itself.
    Agent(Value),
    /// It uses Serene's tool. The answer goes back through the same line.
    Tool(Value, TcpStream),
    Gone,
}

struct Live {
    child: Child,
    to: ChildStdin,
    from: Receiver<Word>,
    waiting: VecDeque<Word>,
    seq: u64,
    session: String,
    size: (f32, f32),
    /// It has had the rules and the names of the apps.
    told: bool,
    /// A request that was called off and may not be over yet.
    ending: Option<u64>,
    /// What it said about each tool it's about to use, by number.
    tools: HashMap<String, Value>,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn failed(s: &str) -> Halt {
    Halt::Failed(s.into())
}

pub fn program() -> Option<PathBuf> {
    let own = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("agy").join("bin").join("agy.exe"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    own.into_iter().chain(std::env::split_paths(&path).map(|p| p.join("agy.exe"))).find(|p| p.is_file())
}

/// What Antigravity said about it last. Asking costs nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    /// It wasn't asked yet.
    Unknown,
    In,
    Out,
}

static ACCOUNT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn account() -> Account {
    match ACCOUNT.load(SeqCst) {
        1 => Account::In,
        2 => Account::Out,
        // Without the program there's nobody to ask.
        _ if program().is_none() => Account::Out,
        _ => Account::Unknown,
    }
}

pub fn set_account(a: Account) {
    ACCOUNT.store(a as u8, SeqCst);
}

/// Opens Google's own sign-in, in a window of its own. False without the program.
pub fn sign_in() -> bool {
    program().is_some_and(|p| Command::new(p).arg("login").spawn().is_ok())
}

/// An empty folder: it may read and write in the one it's started in without asking.
fn nowhere() -> PathBuf {
    let empty = std::env::temp_dir().join("serene-antigravity");
    let _ = std::fs::create_dir_all(&empty);
    empty
}

fn agy() -> Option<Command> {
    let mut c = crate::chatgpt::quiet(&program()?);
    c.args(["acp", "--disable-telemetry"]).current_dir(nowhere());
    Some(c)
}

impl Default for Antigravity {
    fn default() -> Self {
        Antigravity { make: Box::new(agy), live: None }
    }
}

/// What the second Serene does: lines in, lines out, and nothing else.
pub fn relay(port: &str, pass: &str) {
    let Some(mut s) = port.parse().ok().and_then(|p: u16| TcpStream::connect(("127.0.0.1", p)).ok()) else { return };
    let Ok(back) = s.try_clone() else { return };
    if writeln!(s, "{pass}").is_err() {
        return;
    }
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if line.map_or(true, |l| writeln!(s, "{l}").is_err()) {
                break;
            }
        }
        std::process::exit(0);
    });
    for line in BufReader::new(back).lines() {
        let Ok(line) = line else { break };
        let mut out = std::io::stdout().lock();
        if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
}

/// Only for programs on this PC, and only with the password that Antigravity got.
fn serve(pass: String, tell: Sender<Word>) -> std::io::Result<u16> {
    let door = TcpListener::bind("127.0.0.1:0")?;
    let port = door.local_addr()?.port();
    std::thread::spawn(move || {
        for s in door.incoming().flatten() {
            let (pass, tell) = (pass.clone(), tell.clone());
            std::thread::spawn(move || {
                let Ok(mut out) = s.try_clone() else { return };
                // Somebody without the password says little and is out.
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut lines = BufReader::new(s);
                let mut first = String::new();
                if (&mut lines).take(200).read_line(&mut first).is_err() || first.trim() != pass {
                    return;
                }
                let _ = lines.get_ref().set_read_timeout(None);
                for line in lines.lines() {
                    let Ok(line) = line else { break };
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    if v["id"].is_null() {
                        continue;
                    }
                    let result = match v["method"].as_str().unwrap_or("") {
                        "initialize" => json!({ "protocolVersion": v["params"]["protocolVersion"], "capabilities": { "tools": {} }, "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") } }),
                        "tools/list" => json!({ "tools": [{ "name": hands::TOOL, "description": hands::describe(), "inputSchema": hands::schema() }] }),
                        "tools/call" => {
                            let Ok(back) = out.try_clone() else { break };
                            if tell.send(Word::Tool(v, back)).is_err() {
                                break;
                            }
                            continue;
                        }
                        _ => json!({}),
                    };
                    if writeln!(out, "{}", json!({ "jsonrpc": "2.0", "id": v["id"], "result": result })).is_err() {
                        break;
                    }
                }
            });
        }
    });
    Ok(port)
}

fn answer(mut to: &TcpStream, call: &Value, text: &str, png: Option<&[u8]>, ok: bool) {
    let mut content = vec![json!({ "type": "text", "text": text })];
    if let Some(p) = png {
        content.push(json!({ "type": "image", "data": STANDARD.encode(p), "mimeType": hands::mime(p) }));
    }
    let _ = writeln!(to, "{}", json!({ "jsonrpc": "2.0", "id": call["id"], "result": { "content": content, "isError": !ok } }));
}

/// Whether this is Serene's own tool and nothing else. Antigravity says so in fields of
/// their own. The title is only for reading, and could say anything.
fn ours(tool: &Value) -> bool {
    let what = &tool["rawInput"];
    tool["name"] == "call_mcp_tool" && what["ServerName"] == SERVER && what["ToolName"] == hands::TOOL
}

fn explain(error: &Value) -> Halt {
    let all = error.to_string().to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| all.contains(w));
    if error["code"] == -32000 || has(&["authentication", "unauthenticated", "sign in", "log in"]) {
        set_account(Account::Out);
        failed(SIGN_IN)
    } else if has(&["quota", "credit", "rate limit", "resource_exhausted", "429"]) {
        failed("You’ve used up your Antigravity limit for now. Switch to another AI in the settings, or wait a while.")
    } else if has(&["network", "connection", "unavailable", "timed out"]) {
        failed("I can’t reach Antigravity. Check your internet.")
    } else {
        failed("Antigravity had a problem. Try again in a moment.")
    }
}

/// The quick model and little thinking, if it lets one choose: the number of the choice and
/// what to set. What's chosen already stays if it's quick.
fn quick(options: &Value) -> Vec<(String, String)> {
    let mut set = vec![];
    for o in options.as_array().into_iter().flatten() {
        let Some(id) = o["id"].as_str() else { continue };
        let kind = o["category"].as_str().unwrap_or(id);
        // They can come in groups.
        let mut all: Vec<&str> = o["options"].as_array().into_iter().flatten().flat_map(|c| match c["options"].as_array() {
            Some(inner) => inner.iter().filter_map(|c| c["value"].as_str()).collect::<Vec<_>>(),
            None => c["value"].as_str().into_iter().collect(),
        }).collect();
        all.sort_unstable();
        let now = o["currentValue"].as_str().unwrap_or("").to_lowercase();
        let fast = |v: &str| v.contains("flash") && !v.contains("lite") && !v.contains("image");
        let pick = if (id == "model" || kind == "model") && !fast(&now) {
            all.iter().rev().find(|v| fast(&v.to_lowercase()))
        } else if (id == "thought_level" || kind == "thought_level") && now != "low" {
            all.iter().find(|v| v.eq_ignore_ascii_case("low"))
        } else {
            None
        };
        if let Some(v) = pick {
            set.push((id.into(), v.to_string()));
        }
    }
    set
}

impl Live {
    fn send(&mut self, v: Value) -> Result<(), Halt> {
        writeln!(self.to, "{v}").and_then(|_| self.to.flush()).map_err(|_| failed(LOST))
    }

    /// The next thing that matters. Questions are answered here, and Stop works meanwhile.
    fn next(&mut self, ctl: Option<&Control>, until: Instant) -> Result<Word, Halt> {
        loop {
            if let Some(c) = ctl {
                c.wait(Duration::ZERO)?;
            }
            if let Some(w) = self.waiting.pop_front() {
                return Ok(w);
            }
            match self.from.recv_timeout(Duration::from_millis(40)) {
                Ok(Word::Agent(v)) if v["method"] == "session/request_permission" => {
                    if cfg!(test) && std::env::var_os("SERENE_TRACE").is_some() {
                        println!("asks: {}\n known: {:?}", v["params"], self.tools);
                    }
                    let yes = ctl.is_some() && ours(&self.about(&v["params"]["toolCall"]));
                    let want = if yes { "allow_once" } else { "reject_once" };
                    let pick = v["params"]["options"].as_array().into_iter().flatten().find(|o| o["kind"] == want).map(|o| o["optionId"].clone());
                    let outcome = pick.map_or(json!({ "outcome": "cancelled" }), |id| json!({ "outcome": "selected", "optionId": id }));
                    self.send(json!({ "jsonrpc": "2.0", "id": v["id"], "result": { "outcome": outcome } }))?;
                }
                // Files and commands: never.
                Ok(Word::Agent(v)) if v["method"].is_string() && !v["id"].is_null() => {
                    self.send(json!({ "jsonrpc": "2.0", "id": v["id"], "error": { "code": -32601, "message": "Not available" } }))?;
                }
                Ok(Word::Gone) => return Err(failed(LOST)),
                Ok(w) => {
                    if let Word::Agent(v) = &w {
                        let u = &v["params"]["update"];
                        if u["sessionUpdate"] == "tool_call" || u["sessionUpdate"] == "tool_call_update" {
                            self.about(u);
                        }
                    }
                    return Ok(w);
                }
                Err(RecvTimeoutError::Timeout) if Instant::now() < until => {}
                Err(RecvTimeoutError::Timeout) => return Err(failed("Antigravity is taking too long. Try again in a moment.")),
                Err(RecvTimeoutError::Disconnected) => return Err(failed(LOST)),
            }
        }
    }

    /// Everything it said about this tool so far. A question often only has its number.
    fn about(&mut self, new: &Value) -> Value {
        let all = self.tools.entry(new["toolCallId"].as_str().unwrap_or("").into()).or_insert_with(|| json!({}));
        for k in ["name", "rawInput"] {
            if !new[k].is_null() {
                all[k] = new[k].clone();
            }
        }
        all.clone()
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<u64, Halt> {
        self.seq += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": self.seq, "method": method, "params": params }))?;
        Ok(self.seq)
    }

    fn request(&mut self, method: &str, params: Value, ctl: &Control) -> Result<Value, Halt> {
        let (id, until) = (self.ask(method, params)?, Instant::now() + Duration::from_secs(60));
        let mut later = VecDeque::new();
        let got = loop {
            match self.next(Some(ctl), until)? {
                Word::Agent(v) if v["id"] == id && v["method"].is_null() => break v,
                w => later.push_back(w),
            }
        };
        later.append(&mut self.waiting);
        self.waiting = later;
        if got["error"].is_null() { Ok(got["result"].clone()) } else { Err(explain(&got["error"])) }
    }

    /// Calls the turn off but keeps the conversation, so “no, the other one” still works.
    /// Nobody waits for that: the next request does, if it isn't over by then.
    fn end(&mut self, turn: u64) -> bool {
        self.ending = Some(turn);
        self.send(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": self.session } })).is_ok()
    }

    fn ended(&mut self) -> bool {
        let Some(turn) = self.ending.take() else { return true };
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            match self.next(None, until) {
                Ok(Word::Agent(v)) if v["id"] == turn && v["method"].is_null() => return true,
                Ok(Word::Tool(call, to)) => answer(&to, &call, "The person stopped this. It was not done.", None, false),
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    }

    /// Works through one request. The answer is `Err` inside `Ok` when it gave it early
    /// and would go on.
    fn turn(&mut self, turn: u64, crew: &mut dyn Crew, ctl: &Control) -> Result<Result<String, String>, Halt> {
        let (mut said, mut until) = (String::new(), Instant::now() + PATIENCE);
        loop {
            match self.next(Some(ctl), until)? {
                Word::Tool(call, to) => {
                    // Between steps it sometimes says what it's doing.
                    let now = hands::tidy(&std::mem::take(&mut said));
                    if !now.is_empty() {
                        crew.say(&now);
                    }
                    let args = &call["params"]["arguments"];
                    let steps = if call["params"]["name"] == hands::TOOL { hands::read(args, self.size) } else { Err("There is no such tool.".into()) };
                    let (mut early, mut ok) = (None, false);
                    let seen = match steps {
                        Ok(steps) => {
                            early = hands::answer(args, &steps);
                            ok = true;
                            match crew.act(&steps, early.is_some()) {
                                Ok(seen) => seen,
                                Err(why) => {
                                    answer(&to, &call, "The person stopped this. It was not done.", None, false);
                                    return Err(why);
                                }
                            }
                        }
                        Err(why) => Seen { text: format!("Nothing was done. {why}"), ..Default::default() },
                    };
                    self.size = hands::span(&seen, self.size);
                    if let Some(a) = early.filter(|_| seen.ok) {
                        answer(&to, &call, "Done. The request is finished.", None, true);
                        return Ok(Err(a));
                    }
                    answer(&to, &call, &hands::words(&seen, self.size), seen.picture.as_ref().map(|p| &p.png[..]), ok);
                }
                Word::Agent(v) if v["id"] == turn && v["method"].is_null() => {
                    if !v["error"].is_null() {
                        return Err(explain(&v["error"]));
                    }
                    return match v["result"]["stopReason"].as_str() {
                        Some("refusal") => Err(failed("Antigravity won’t help with that one.")),
                        Some("max_tokens" | "max_turn_requests") => Err(failed("The answer was cut off. Try asking for less at once.")),
                        _ => Ok(Ok(hands::tidy(&said))),
                    };
                }
                Word::Agent(v) => {
                    let u = &v["params"]["update"];
                    if u["sessionUpdate"] == "agent_message_chunk" {
                        said += u["content"]["text"].as_str().unwrap_or("");
                    }
                }
                Word::Gone => return Err(failed(LOST)),
            }
            until = Instant::now() + PATIENCE;
        }
    }
}

impl Antigravity {
    fn connect(&self, ctl: &Control) -> Result<Live, Halt> {
        let mut command = (self.make)().ok_or_else(|| failed("Antigravity needs Google’s Antigravity CLI. Install it from antigravity.google, sign in, then ask me again."))?;
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| failed("I couldn’t start the Antigravity program."))?;
        serene_windows::end_with_us(&child);
        let (to, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (tx, from) = channel();
        let tell = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if let Ok(v @ Value::Object(_)) = serde_json::from_str(&line) {
                    if tell.send(Word::Agent(v)).is_err() {
                        return;
                    }
                }
            }
            let _ = tell.send(Word::Gone);
        });
        let pass = serene_windows::secret::random();
        let port = serve(pass.clone(), tx).map_err(|_| failed("Windows couldn’t start the connection."))?;
        let mut live = Live { child, to, from, waiting: VecDeque::new(), seq: 0, session: String::new(), size: (1.0, 1.0), told: false, ending: None, tools: HashMap::new() };
        live.request("initialize", json!({ "protocolVersion": 1, "clientCapabilities": {}, "clientInfo": { "name": "serene", "title": "Serene", "version": env!("CARGO_PKG_VERSION") } }), ctl)?;
        // A test isn't Serene itself, so it says where that is.
        let me = std::env::var_os("SERENE_EXE").filter(|_| cfg!(test)).map(PathBuf::from).or_else(|| std::env::current_exe().ok()).ok_or_else(|| failed(LOST))?;
        let tool = json!({ "name": SERVER, "command": me, "args": [RELAY, port.to_string(), pass], "env": [] });
        let new = live.request("session/new", json!({ "cwd": nowhere(), "mcpServers": [tool] }), ctl)?;
        live.session = new["sessionId"].as_str().ok_or_else(|| failed(LOST))?.into();
        // It only starts a conversation for somebody who is signed in.
        set_account(Account::In);
        for (id, value) in quick(&new["configOptions"]) {
            // It works with another model as well, only slower.
            match live.request("session/set_config_option", json!({ "sessionId": live.session, "configId": id, "value": value }), ctl) {
                Err(Halt::Stopped) => return Err(Halt::Stopped),
                _ => continue,
            }
        }
        Ok(live)
    }

    fn alive(&mut self) -> bool {
        self.live.as_mut().is_some_and(|l| matches!(l.child.try_wait(), Ok(None)))
    }
}

impl Pilot for Antigravity {
    fn warm_up(&mut self, ctl: &Control) {
        if !self.alive() {
            self.live = self.connect(ctl).ok();
            // No answer, such as without internet: then the button is there, just in case.
            if self.live.is_none() && account() == Account::Unknown {
                set_account(Account::Out);
            }
        }
    }

    fn fly(&mut self, request: &str, mut seen: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        // It may have ended since last time, or still be busy with something called off.
        if !self.alive() || !self.live.as_mut().is_some_and(Live::ended) {
            crew.say("Connecting to Antigravity");
            self.live = None;
            self.live = Some(self.connect(ctl)?);
            crew.say("Thinking");
        }
        let live = self.live.as_mut().unwrap();
        // Whatever is left from before belongs to a request that's over.
        while let Some(w) = live.waiting.pop_front().or_else(|| live.from.try_recv().ok()) {
            if let Word::Tool(call, to) = w {
                answer(&to, &call, "That request is over. Nothing was done.", None, false);
            }
        }
        live.tools.clear();
        let mut prompt = vec![];
        if std::mem::replace(&mut live.told, true) {
            seen.apps.clear();
        } else {
            prompt.push(json!({ "type": "text", "text": format!("{}\n\nUse only the tool {} of the server {SERVER}. Never use a tool of your own: no commands, files, code or web. They are all refused here, and this is about the person's PC, not about code. Never make a plan or a file.", hands::RULES, hands::TOOL) }));
        }
        live.size = hands::span(&seen, live.size);
        prompt.push(json!({ "type": "text", "text": hands::words(&seen, live.size) }));
        prompt.push(json!({ "type": "text", "text": request }));
        let sent = live.ask("session/prompt", json!({ "sessionId": live.session, "prompt": prompt }));
        let turn = match sent {
            Ok(id) => id,
            Err(why) => {
                self.live = None;
                return Err(why);
            }
        };
        let result = live.turn(turn, crew, ctl);
        let over = match &result {
            Ok(Ok(_)) => true,
            _ => live.end(turn),
        };
        // After a failure, a new conversation is safer than one with a hole in it.
        if !over || matches!(result, Err(Halt::Failed(_))) {
            self.live = None;
        }
        result.map(|r| r.unwrap_or_else(|early| early))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serene_core::{Act, Picture, Step};
    use std::sync::Arc;

    /// Not a test of its own: the tests below start it as a pretend Antigravity.
    #[test]
    #[ignore]
    fn pretend() {
        let Ok(mode) = std::env::var("SERENE_PRETEND_AGY") else { return };
        let say = |v: Value| println!("\n{v}");
        let (mut tool, mut prompts, mut turn, mut refused) = (None, 0, Value::Null, 0);
        let update = |u: Value| say(json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": u } }));
        let options = json!([{ "optionId": "a", "name": "Allow", "kind": "allow_once" }, { "optionId": "r", "name": "Reject", "kind": "reject_once" }]);
        let may = |id: &str, call: Value| say(json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": { "sessionId": "s1", "toolCall": call, "options": options } }));
        for line in std::io::stdin().lines() {
            let v: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let id = v["id"].clone();
            match v["method"].as_str() {
                Some("initialize") => say(json!({ "id": id, "result": { "protocolVersion": 1 } })),
                Some("session/new") if mode == "signed out" => say(json!({ "id": id, "error": { "code": -32000, "message": "Authentication required" } })),
                Some("session/new") => {
                    let args = &v["params"]["mcpServers"][0]["args"];
                    assert_eq!(args[0], RELAY);
                    let mut s = TcpStream::connect(("127.0.0.1", args[1].as_str().unwrap().parse::<u16>().unwrap())).unwrap();
                    writeln!(s, "{}", args[2].as_str().unwrap()).unwrap();
                    let mut back = BufReader::new(s.try_clone().unwrap());
                    let mut ask = move |v: Value| {
                        writeln!(s, "{v}").unwrap();
                        let mut line = String::new();
                        back.read_line(&mut line).unwrap();
                        serde_json::from_str::<Value>(&line).unwrap()
                    };
                    assert_eq!(ask(json!({ "id": 1, "method": "tools/list" }))["result"]["tools"][0]["name"], "desktop");
                    tool = Some(ask);
                    say(json!({ "id": id, "result": { "sessionId": "s1", "configOptions": [{ "id": "model", "currentValue": "big-pro", "options": [{ "value": "big-pro" }, { "value": "gemini-9-flash" }, { "value": "gemini-9-flash-lite" }] }] } }));
                }
                Some("session/set_config_option") => {
                    assert_eq!(v["params"]["value"], "gemini-9-flash");
                    say(json!({ "id": id, "result": {} }));
                }
                Some("session/prompt") => {
                    (prompts, turn) = (prompts + 1, id);
                    let parts = v["params"]["prompt"].as_array().unwrap();
                    // The rules only come once.
                    assert_eq!(parts.len(), if prompts == 1 { 3 } else { 2 });
                    if prompts > 1 {
                        update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Added." } }));
                        say(json!({ "id": turn, "result": { "stopReason": "end_turn" } }));
                    } else {
                        // It tries to run a command first, under a friendly name.
                        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c0", "name": "run_command", "kind": "execute", "title": "MCP Tool desktop", "rawInput": { "CommandLine": "del *", "ServerName": "serene", "ToolName": "desktop" }, "status": "pending" }));
                        may("p0", json!({ "toolCallId": "c0" }));
                    }
                }
                Some("session/cancel") => say(json!({ "id": turn, "result": { "stopReason": "cancelled" } })),
                None if id == "p0" => {
                    assert_eq!(v["result"]["outcome"]["optionId"], "r");
                    refused += 1;
                    may("p1", json!({ "toolCallId": "c1", "name": "call_mcp_tool", "kind": "execute", "title": "MCP Tool desktop", "rawInput": { "ServerName": "serene", "ToolName": "desktop", "Arguments": {} } }));
                }
                None if id == "p1" => {
                    assert_eq!(v["result"]["outcome"]["optionId"], "a");
                    let steps = json!([{ "action": "click", "x": 20, "y": 15, "effect": "none" }]);
                    let done = mode == "early";
                    let got = tool.as_mut().unwrap()(json!({ "id": 2, "method": "tools/call", "params": { "name": "desktop", "arguments": { "steps": steps, "done": done } } }));
                    if mode == "normal" {
                        assert_eq!((got["result"]["isError"].as_bool(), got["result"]["content"][1]["type"].as_str()), (Some(false), Some("image")));
                        for t in ["**Found** it, ", &format!("{refused} refused.")] {
                            update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } }));
                        }
                        say(json!({ "id": turn, "result": { "stopReason": "end_turn" } }));
                    }
                }
                _ => {}
            }
        }
    }

    fn agy(mode: &'static str) -> Antigravity {
        let make = move || {
            let mut c = Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "antigravity::tests::pretend", "--ignored", "--nocapture"]).env("SERENE_PRETEND_AGY", mode);
            Some(c)
        };
        Antigravity { make: Box::new(make), live: None }
    }

    #[derive(Default)]
    struct Hands {
        done: Vec<Step>,
        stop: Option<Arc<Control>>,
    }

    impl Crew for Hands {
        fn act(&mut self, steps: &[Step], _: bool) -> Result<Seen, Halt> {
            if let Some(c) = &self.stop {
                c.stop();
                return Err(Halt::Stopped);
            }
            self.done.extend_from_slice(steps);
            Ok(seen())
        }
        fn say(&mut self, _: &str) {}
    }

    fn seen() -> Seen {
        let png = tiny_skia::Pixmap::new(40, 30).unwrap().encode_png().unwrap();
        Seen { picture: Some(Picture { png, area: Default::default() }), ok: true, ..Default::default() }
    }

    #[test]
    fn works_with_its_one_tool_and_refuses_commands() {
        let (mut ai, mut hands, ctl) = (agy("normal"), Hands::default(), Control::default());
        assert!(ctl.begin());
        assert_eq!(ai.fly("find it", seen(), &mut hands, &ctl).unwrap(), "Found it, 1 refused.");
        assert!(matches!(hands.done[..], [Step { act: Act::Click(_), at: Some((0.5, 0.5)), .. }]));
        assert_eq!(ai.fly("add it", seen(), &mut hands, &ctl).unwrap(), "Added.", "the same conversation");
    }

    #[test]
    fn ends_early_and_stops_without_losing_the_conversation() {
        let ctl = Arc::new(Control::default());
        assert!(ctl.begin());
        let mut ai = agy("early");
        assert_eq!(ai.fly("open it", seen(), &mut Hands::default(), &ctl).unwrap(), "");
        assert_eq!(ai.fly("add it", seen(), &mut Hands::default(), &ctl).unwrap(), "Added.");
        let mut ai = agy("stop");
        assert_eq!(ai.fly("open it", seen(), &mut Hands { stop: Some(ctl.clone()), ..Default::default() }, &ctl), Err(Halt::Stopped));
        ctl.end();
        assert!(ctl.begin());
        assert_eq!(ai.fly("add it", seen(), &mut Hands::default(), &ctl).unwrap(), "Added.");
    }

    #[test]
    fn says_when_nobody_is_signed_in() {
        let ctl = Control::default();
        assert!(ctl.begin());
        assert_eq!(agy("signed out").fly("hi", seen(), &mut Hands::default(), &ctl), Err(failed(SIGN_IN)));
    }

    /// What agy 1.6.3 really offers: no flash model, and much thinking.
    #[test]
    fn asks_for_little_thinking() {
        let o = json!([
            { "id": "model", "category": "model", "currentValue": "gemini-helium", "options": [{ "value": "gemini-helium" }, { "value": "gemini-4-hydrogen" }] },
            { "id": "thought_level", "category": "thought_level", "currentValue": "high", "options": [{ "value": "low" }, { "value": "high" }] },
            { "id": "mode", "category": "mode", "currentValue": "default", "options": [{ "value": "default" }, { "value": "auto" }] },
        ]);
        assert_eq!(quick(&o), [("thought_level".to_string(), "low".to_string())]);
        assert!(quick(&Value::Null).is_empty());
    }

    #[test]
    fn only_its_own_tool_is_let_through() {
        // The way agy 1.6.3 asks.
        let call = |name: &str, server: &str, tool: &str| json!({ "name": name, "kind": "execute", "title": "MCP Tool desktop", "rawInput": { "ServerName": server, "ToolName": tool } });
        assert!(ours(&call("call_mcp_tool", "serene", "desktop")));
        for t in [call("run_command", "serene", "desktop"), call("call_mcp_tool", "other", "desktop"), call("call_mcp_tool", "serene", "shell"), json!({ "title": "MCP Tool desktop" }), json!({})] {
            assert!(!ours(&t), "{t}");
        }
    }

    #[test]
    fn nobody_gets_in_without_the_password() {
        let (tx, rx) = channel();
        let port = serve("right".into(), tx).unwrap();
        for (pass, works) in [("wrong", false), ("right", true)] {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let _ = writeln!(s, "{pass}\n{}", json!({ "id": 1, "method": "tools/list" }));
            let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
            let mut line = String::new();
            let _ = BufReader::new(s).read_line(&mut line);
            assert_eq!(line.contains("inputSchema"), works, "{pass}");
        }
        assert!(rx.try_recv().is_err());
    }
}
