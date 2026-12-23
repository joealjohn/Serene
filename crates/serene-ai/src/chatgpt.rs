//! ChatGPT, through OpenAI's own Codex program and the login it already has.
//! Serene never sees that login. Each side sends one line of JSON at a time.
use crate::hands;
use base64::Engine;
use serene_core::{Control, Crew, Halt, Pilot, Seen};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const SIGN_IN: &str = "Open the Codex app, sign in with ChatGPT, then ask me again.";
const LOST: &str = "I lost the connection to ChatGPT. Ask me again.";

type Make = Box<dyn Fn() -> Option<Command> + Send>;

pub struct ChatGpt {
    make: Make,
    live: Option<Live>,
}

struct Live {
    child: Child,
    to: ChildStdin,
    from: Receiver<Value>,
    waiting: VecDeque<Value>,
    seq: u64,
    thread: String,
    tier: Option<String>,
    size: (f32, f32),
    /// It knows the apps on this PC.
    knows_apps: bool,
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

/// The Codex app keeps its program in a folder that changes with each version.
pub fn program() -> Option<PathBuf> {
    let bin = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("OpenAI").join("Codex").join("bin");
    let newest = std::fs::read_dir(bin).ok().and_then(|all| {
        all.flatten().map(|d| d.path().join("codex.exe")).filter(|p| p.is_file()).max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
    });
    let home = || std::env::var_os("USERPROFILE").map(PathBuf::from);
    newest
        .or_else(|| home().map(|h| h.join(".codex/packages/standalone/current/bin/codex.exe")).filter(|p| p.is_file()))
        .or_else(|| home().map(|h| h.join(".local/bin/codex.exe")).filter(|p| p.is_file()))
}

/// Keys meant for other things stay out of it, so it can only use the login.
pub(crate) fn quiet(program: &PathBuf) -> Command {
    let mut c = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().ends_with("_API_KEY") {
            c.env_remove(name);
        }
    }
    c.current_dir(std::env::temp_dir()).creation_flags(crate::server::CREATE_NO_WINDOW);
    c
}

/// Everything Codex could do besides talking. Serene has its own, checked tool.
const OFF: &[&str] = &[
    "shell_tool", "unified_exec", "apps", "plugins", "hooks", "browser_use", "browser_use_external", "computer_use", "image_generation", "multi_agent", "skill_search", "goals",
];

fn closed(program: &PathBuf) -> Command {
    let mut c = quiet(program);
    c.args(["-c", "model_provider=\"openai\"", "-c", "web_search=\"disabled\""]);
    for f in OFF {
        c.args(["-c", &format!("features.{f}=false")]);
    }
    c
}

/// The extra tools somebody added to Codex. They're for Codex, not for here.
fn add_ons(program: &PathBuf) -> Option<Vec<String>> {
    let out = closed(program).args(["mcp", "list", "--json"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let list: Value = serde_json::from_slice(&out.stdout).ok()?;
    let names: Vec<String> = list.as_array()?.iter().filter_map(|s| s["name"].as_str().map(str::to_string)).collect();
    // Anything else couldn't be switched off by name.
    let plain = |n: &String| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    names.iter().all(plain).then_some(names)
}

fn codex() -> Option<Command> {
    let program = program()?;
    let add_ons = add_ons(&program)?;
    let mut c = closed(&program);
    for name in add_ons {
        c.args(["-c", &format!("mcp_servers.{name}.enabled=false")]);
    }
    c.arg("app-server");
    Some(c)
}

impl Default for ChatGpt {
    fn default() -> Self {
        ChatGpt { make: Box::new(codex), live: None }
    }
}

impl Live {
    fn send(&mut self, v: Value) -> Result<(), Halt> {
        writeln!(self.to, "{v}").and_then(|_| self.to.flush()).map_err(|_| failed(LOST))
    }

    /// The next message. Stop works while it waits.
    fn next(&mut self, ctl: Option<&Control>, until: Instant) -> Result<Value, Halt> {
        loop {
            if let Some(c) = ctl {
                c.wait(Duration::ZERO)?;
            }
            if let Some(v) = self.waiting.pop_front() {
                return Ok(v);
            }
            match self.from.recv_timeout(Duration::from_millis(40)) {
                // It can ask to run commands and change files. The answer is always no.
                Ok(v) if v["id"] != Value::Null && v["method"].is_string() && v["method"] != "item/tool/call" => {
                    self.send(json!({ "id": v["id"], "error": { "code": -32601, "message": "Not available" } }))?;
                }
                Ok(v) => return Ok(v),
                Err(RecvTimeoutError::Timeout) if Instant::now() < until => {}
                Err(RecvTimeoutError::Timeout) => return Err(failed("ChatGPT is taking too long. Try again in a moment.")),
                Err(RecvTimeoutError::Disconnected) => return Err(failed(LOST)),
            }
        }
    }

    fn request(&mut self, method: &str, params: Value, ctl: &Control) -> Result<Value, Halt> {
        self.seq += 1;
        let id = self.seq;
        self.send(json!({ "id": id, "method": method, "params": params }))?;
        let until = Instant::now() + Duration::from_secs(40);
        let mut later = VecDeque::new();
        let answer = loop {
            let v = self.next(Some(ctl), until)?;
            if v["id"] == id && v["method"].is_null() {
                break v;
            }
            later.push_back(v);
        };
        later.append(&mut self.waiting);
        self.waiting = later;
        if answer["error"].is_null() { Ok(answer["result"].clone()) } else { Err(explain(&answer["error"])) }
    }
}

fn explain(error: &Value) -> Halt {
    let all = error.to_string().to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| all.contains(w));
    if has(&["usagelimit", "usage limit", "rate limit", "ratelimit", "429"]) {
        failed("You’ve used up your ChatGPT limit for now. Switch to another AI in the settings, or wait a while.")
    } else if has(&["unauthorized", "401", "sign in", "log in", "refresh token"]) {
        failed(SIGN_IN)
    } else if has(&["connection", "network", "stream", "timed out"]) {
        failed("I can’t reach ChatGPT. Check your internet.")
    } else {
        failed("ChatGPT had a problem. Try again in a moment.")
    }
}

impl ChatGpt {
    /// Is there a Codex program on this PC at all?
    pub fn here() -> bool {
        program().is_some()
    }

    /// Starts over with no memory of earlier requests.
    pub fn forget(&mut self) {
        self.live = None;
    }

    fn connect(&self, ctl: &Control) -> Result<Live, Halt> {
        let mut command = (self.make)().ok_or_else(|| failed("ChatGPT needs OpenAI’s Codex app. Install it and sign in, then ask me again."))?;
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| failed("I couldn’t start the Codex program."))?;
        serene_windows::end_with_us(&child);
        let (to, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (tx, from) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if let Ok(v @ Value::Object(_)) = serde_json::from_str(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            }
        });
        let mut live = Live { child, to, from, waiting: VecDeque::new(), seq: 0, thread: String::new(), tier: None, size: (1.0, 1.0), knows_apps: false };
        live.request("initialize", json!({ "clientInfo": { "name": "serene", "title": "Serene", "version": env!("CARGO_PKG_VERSION") }, "capabilities": { "experimentalApi": true } }), ctl)?;
        live.send(json!({ "method": "initialized", "params": {} }))?;
        // An API key in Codex would cost money per request, so only a login counts.
        if live.request("account/read", json!({ "refreshToken": false }), ctl)?["account"]["type"] != "chatgpt" {
            return Err(failed(SIGN_IN));
        }
        let models = live.request("model/list", json!({}), ctl)?;
        let sees = |m: &&Value| m["hidden"] != true && m["inputModalities"].as_array().is_none_or(|l| l.iter().any(|i| i == "image"));
        let all: Vec<&Value> = models["data"].as_array().into_iter().flatten().filter(sees).collect();
        let model = all.iter().find(|m| m["isDefault"] == true).or(all.first()).ok_or_else(|| failed("Your ChatGPT plan has no model that can see the screen."))?;
        live.tier = model["serviceTiers"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_str()).find(|t| *t == "priority").map(str::to_string);
        let thread = json!({
            "model": model["model"],
            "modelProvider": "openai",
            "ephemeral": true,
            "cwd": std::env::temp_dir(),
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "environments": [],
            "baseInstructions": format!("{}\n\nUse only the {} tool. You have no shell, files or other tools.", hands::RULES, hands::TOOL),
            "dynamicTools": [{ "type": "function", "name": hands::TOOL, "description": hands::describe(), "inputSchema": hands::schema() }],
        });
        live.thread = live.request("thread/start", thread, ctl)?["thread"]["id"].as_str().ok_or_else(|| failed(LOST))?.to_string();
        Ok(live)
    }
}

fn url(png: &[u8]) -> String {
    format!("data:{};base64,{}", hands::mime(png), base64::engine::general_purpose::STANDARD.encode(png))
}

/// Works through one request. `open` is a tool call that still needs its answer.
/// The answer is `Err` inside `Ok` when ChatGPT gave it early and would go on.
fn turn(live: &mut Live, turn: &str, crew: &mut dyn Crew, ctl: &Control, open: &mut Option<Value>) -> Result<Result<String, String>, Halt> {
    let mut said = String::new();
    let mut until = Instant::now() + Duration::from_secs(120);
    loop {
        let v = live.next(Some(ctl), until)?;
        let p = &v["params"];
        let this = p["threadId"] == live.thread && (p["turnId"] == turn || p["turn"]["id"] == turn);
        until = Instant::now() + Duration::from_secs(120);
        match v["method"].as_str().unwrap_or("") {
            "item/tool/call" if !this || p["tool"] != hands::TOOL => {
                live.send(json!({ "id": v["id"], "result": { "success": false, "contentItems": [] } }))?;
            }
            "item/tool/call" => {
                // Between steps it sometimes says what it's doing.
                if !said.is_empty() {
                    let now = hands::tidy(&std::mem::take(&mut said));
                    if !now.is_empty() {
                        crew.say(&now);
                    }
                }
                *open = Some(v["id"].clone());
                let mut early = None;
                let (ok, seen) = match hands::read(&p["arguments"], live.size) {
                    Ok(steps) => {
                        early = hands::answer(&p["arguments"], &steps);
                        (true, crew.act(&steps, early.is_some())?)
                    }
                    Err(why) => (false, Seen { text: format!("Nothing was done. {why}"), ..Default::default() }),
                };
                live.size = hands::span(&seen, live.size);
                let early = early.filter(|_| seen.ok);
                let text = match &early {
                    Some(a) if a.is_empty() => "Done. The request is finished.".into(),
                    Some(a) => format!("Done. The person was told: “{a}”"),
                    None => hands::words(&seen, live.size),
                };
                let items = [json!({ "type": "inputText", "text": text })];
                // Codex takes a picture in a tool's answer, but ChatGPT never sees it.
                // One that's added to the conversation does arrive.
                if let Some(p) = &seen.picture {
                    live.seq += 1;
                    let id = live.seq;
                    live.send(json!({ "id": id, "method": "turn/steer", "params": { "threadId": live.thread, "expectedTurnId": turn, "input": [{ "type": "image", "url": url(&p.png) }] } }))?;
                }
                live.send(json!({ "id": v["id"], "result": { "success": ok, "contentItems": items } }))?;
                *open = None;
                if let Some(a) = early {
                    return Ok(Err(a));
                }
                until = Instant::now() + Duration::from_secs(120);
            }
            "item/completed" if this && p["item"]["type"] == "agentMessage" => said = p["item"]["text"].as_str().unwrap_or("").into(),
            "turn/completed" if this => {
                return match p["turn"]["status"].as_str() {
                    Some("completed") => Ok(Ok(hands::tidy(&said))),
                    _ => Err(explain(&p["turn"]["error"])),
                };
            }
            _ => {}
        }
    }
}

impl ChatGpt {
    fn alive(&mut self) -> bool {
        self.live.as_mut().is_some_and(|l| matches!(l.child.try_wait(), Ok(None)))
    }
}

impl Pilot for ChatGpt {
    fn warm_up(&mut self, ctl: &Control) {
        if !self.alive() {
            self.live = self.connect(ctl).ok();
        }
    }

    fn fly(&mut self, request: &str, mut seen: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        // It may have ended since last time.
        if !self.alive() {
            self.live = None;
        }
        if self.live.is_none() {
            crew.say("Connecting to ChatGPT");
            self.live = Some(self.connect(ctl)?);
            crew.say("Thinking");
        }
        let live = self.live.as_mut().unwrap();
        if std::mem::replace(&mut live.knows_apps, true) {
            seen.apps.clear();
        }
        live.size = hands::span(&seen, live.size);
        let mut input: Vec<Value> = seen.picture.iter().map(|p| json!({ "type": "image", "url": url(&p.png) })).collect();
        input.push(json!({ "type": "text", "text": hands::words(&seen, live.size), "text_elements": [] }));
        input.push(json!({ "type": "text", "text": request, "text_elements": [] }));
        let mut ask = json!({ "threadId": live.thread, "input": input, "effort": "low" });
        if let Some(t) = &live.tier {
            ask["serviceTierForTurn"] = json!(t);
        }
        let id = match live.request("turn/start", ask, ctl) {
            Ok(v) => v["turn"]["id"].as_str().unwrap_or("").to_string(),
            Err(e) => {
                self.live = None;
                return Err(e);
            }
        };
        let mut open = None;
        let result = turn(live, &id, crew, ctl, &mut open);
        if !matches!(result, Ok(Ok(_))) && !end(live, &id, open) {
            self.live = None;
        }
        result.map(|r| r.unwrap_or_else(|early| early))
    }
}

/// Ends the turn but keeps the conversation, so “no, the other one” still works.
fn end(live: &mut Live, id: &str, open: Option<Value>) -> bool {
    let until = Instant::now() + Duration::from_secs(3);
    live.seq += 1;
    let stop = json!({ "id": live.seq, "method": "turn/interrupt", "params": { "threadId": live.thread, "turnId": id } });
    if live.send(stop).is_err() {
        return false;
    }
    if let Some(call) = open {
        let why = json!({ "type": "inputText", "text": "The person stopped this. It was not done." });
        let _ = live.send(json!({ "id": call, "result": { "success": false, "contentItems": [why] } }));
    }
    while let Ok(v) = live.next(None, until) {
        if v["method"] == "turn/completed" && v["params"]["turn"]["id"] == id {
            return true;
        }
        // The turn was over already.
        if v["id"] == live.seq && !v["error"].is_null() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serene_core::{Act, Picture, Step};
    use std::sync::Arc;

    /// Not a test of its own: the tests below start it as a pretend Codex.
    #[test]
    #[ignore]
    fn pretend() {
        let Ok(mode) = std::env::var("SERENE_PRETEND") else { return };
        let say = |v: Value| println!("\n{v}");
        let (mut turns, mut asked, mut steered) = (0, vec![], String::from("none"));
        for line in std::io::stdin().lines() {
            let v: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let id = v["id"].clone();
            let turn = format!("t{turns}");
            let done = |turn: &str, status: &str, error: Value| say(json!({ "method": "turn/completed", "params": { "threadId": "th", "turn": { "id": turn, "status": status, "error": error } } }));
            let tell = |turn: &str, text: &str| say(json!({ "method": "item/completed", "params": { "threadId": "th", "turnId": turn, "item": { "type": "agentMessage", "text": text } } }));
            match v["method"].as_str() {
                Some("initialize") => say(json!({ "id": id, "result": {} })),
                Some("account/read") => say(json!({ "id": id, "result": { "account": { "type": if mode == "key" { "apiKey" } else { "chatgpt" } } } })),
                Some("model/list") => say(json!({ "id": id, "result": { "data": [
                    { "model": "blind", "isDefault": true, "inputModalities": ["text"] }, { "model": "sees", "inputModalities": ["text", "image"] } ] } })),
                Some("thread/start") => {
                    assert_eq!(v["params"]["model"], "sees");
                    say(json!({ "id": id, "result": { "thread": { "id": "th" } } }));
                }
                Some("turn/start") => {
                    turns += 1;
                    let turn = format!("t{turns}");
                    asked.push(v["params"]["input"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string());
                    say(json!({ "id": id, "result": { "turn": { "id": turn } } }));
                    if mode == "limit" {
                        done(&turn, "failed", json!({ "codexErrorInfo": "usageLimitExceeded" }));
                    } else if asked.len() > 1 {
                        tell(&turn, &format!("You asked: {}", asked.join(", ")));
                        done(&turn, "completed", Value::Null);
                    } else {
                        // It tries to run a command first. That must be refused.
                        say(json!({ "id": "cmd", "method": "item/commandExecution/requestApproval", "params": {} }));
                    }
                }
                None if id == "cmd" => {
                    assert!(v["error"].is_object());
                    let steps = json!([{ "action": "click", "x": 20, "y": 15, "effect": "none" }]);
                    // The second kind also says the answer at once.
                    let answer = if mode == "early" { json!("Opened.") } else { Value::Null };
                    say(json!({ "id": "call", "method": "item/tool/call", "params": { "threadId": "th", "turnId": turn, "tool": "desktop", "arguments": { "steps": steps, "answer": answer } } }));
                }
                Some("turn/steer") => {
                    assert_eq!((v["params"]["expectedTurnId"].as_str(), v["params"]["threadId"].as_str()), (Some(&turn[..]), Some("th")));
                    steered = v["params"]["input"][0]["url"].as_str().unwrap()[..15].to_string();
                    say(json!({ "id": id, "result": { "turnId": turn } }));
                }
                None if id == "call" && v["result"]["success"] == true && mode != "early" => {
                    let items = v["result"]["contentItems"].as_array().unwrap();
                    tell(&turn, &format!("**Got** {} and {}", items[0]["text"].as_str().unwrap(), std::mem::take(&mut steered)));
                    done(&turn, "completed", Value::Null);
                }
                Some("turn/interrupt") => {
                    say(json!({ "id": id, "result": {} }));
                    done(&turn, "interrupted", Value::Null);
                }
                _ => {}
            }
        }
    }

    fn chat(mode: &'static str) -> ChatGpt {
        let make = move || {
            let mut c = Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "chatgpt::tests::pretend", "--ignored", "--nocapture"]).env("SERENE_PRETEND", mode);
            Some(c)
        };
        ChatGpt { make: Box::new(make), live: None }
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
            Ok(Seen { text: "Done.".into(), picture: Some(picture()), ok: true, ..Default::default() })
        }
        fn say(&mut self, _: &str) {}
    }

    fn picture() -> Picture {
        Picture { png: tiny_skia::Pixmap::new(40, 30).unwrap().encode_png().unwrap(), area: Default::default() }
    }

    fn seen() -> Seen {
        Seen { picture: Some(picture()), ..Default::default() }
    }

    #[test]
    fn works_step_by_step_and_remembers() {
        let (mut ai, mut hands, ctl) = (chat("ok"), Hands::default(), Control::default());
        assert!(ctl.begin());
        assert_eq!(ai.fly("find it", seen(), &mut hands, &ctl).unwrap(), "Got Done. The picture is 40 by 30 pixels. and data:image/png;");
        assert!(matches!(hands.done[..], [Step { act: Act::Click(_), at: Some((0.5, 0.5)), .. }]));
        assert_eq!(ai.fly("add it", seen(), &mut hands, &ctl).unwrap(), "You asked: find it, add it");
    }

    #[test]
    fn an_early_answer_ends_it() {
        let (mut ai, mut hands, ctl) = (chat("early"), Hands::default(), Control::default());
        assert!(ctl.begin());
        assert_eq!(ai.fly("open it", seen(), &mut hands, &ctl).unwrap(), "Opened.");
        assert_eq!(hands.done.len(), 1);
        assert_eq!(ai.fly("now scroll", seen(), &mut hands, &ctl).unwrap(), "You asked: open it, now scroll");
    }

    #[test]
    fn stopping_keeps_the_conversation() {
        let (mut ai, ctl) = (chat("ok"), Arc::new(Control::default()));
        assert!(ctl.begin());
        let mut hands = Hands { stop: Some(ctl.clone()), ..Default::default() };
        assert_eq!(ai.fly("find it", seen(), &mut hands, &ctl), Err(Halt::Stopped));
        ctl.end();
        assert!(ctl.begin());
        assert_eq!(ai.fly("the other", seen(), &mut Hands::default(), &ctl).unwrap(), "You asked: find it, the other");
    }

    #[test]
    fn says_what_is_wrong() {
        for (mode, want) in [("key", "sign in"), ("limit", "limit")] {
            let ctl = Control::default();
            assert!(ctl.begin());
            let Err(Halt::Failed(why)) = chat(mode).fly("find it", seen(), &mut Hands::default(), &ctl) else { panic!("{mode}") };
            assert!(why.contains(want), "{why}");
        }
    }
}

#[cfg(test)]
mod real {
    use super::*;

    /// Asks the real Codex whether it's signed in. No request and no picture is sent.
    #[test]
    #[ignore]
    fn connects() {
        let began = Instant::now();
        let ctl = Control::default();
        assert!(ctl.begin());
        match ChatGpt::default().connect(&ctl) {
            Ok(mut l) => {
                println!("connected in {:?}, fast {:?}", began.elapsed(), l.tier);
                let all = l.request("model/list", json!({}), &ctl).unwrap();
                for m in all["data"].as_array().unwrap() {
                    let list = |k: &str, n: &str| m[k].as_array().into_iter().flatten().map(|e| e[n].as_str().unwrap_or("?").to_string()).collect::<Vec<_>>().join(" ");
                    println!("model {} default {} hidden {} sees {} efforts [{}] usual {} tiers [{}] - {}", m["model"], m["isDefault"], m["hidden"], m["inputModalities"], list("supportedReasoningEfforts", "reasoningEffort"), m["defaultReasoningEffort"], list("serviceTiers", "id"), m["description"]);
                }
            }
            Err(e) => println!("not connected: {e:?}"),
        }
    }
}

#[cfg(test)]
mod timing {
    use super::*;
    use serene_core::{Picture, Step};

    struct Shop(Vec<u8>, Instant, usize);

    impl Crew for Shop {
        fn act(&mut self, steps: &[Step], last: bool) -> Result<Seen, Halt> {
            println!("  {:.1} s asked for {:?}", self.1.elapsed().as_secs_f32(), steps.iter().map(|s| (&s.act, s.at)).collect::<Vec<_>>());
            if last {
                println!("  answered at once");
            }
            self.2 += 1;
            Ok(Seen { text: "Done. The cart now shows 1 item.".into(), ok: true, ..Default::default() })
        }
        fn say(&mut self, t: &str) {
            println!("  {:.1} s {t}", self.1.elapsed().as_secs_f32());
        }
    }

    /// Really asks ChatGPT, about the pictures in SERENE_PAGES. Nothing is clicked.
    #[test]
    #[ignore]
    fn asks_about_a_page() {
        let ctl = Control::default();
        assert!(ctl.begin());
        for file in std::env::var("SERENE_PAGES").unwrap().split(';') {
            let full = tiny_skia::Pixmap::load_png(file).unwrap();
            let bytes = serene_windows::screen::pack(&full).unwrap();
            // The same list Serene would read from the browser.
            let list: Value = std::fs::read(format!("{file}.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let things: Vec<serene_core::Thing> = list.as_array().into_iter().flatten().map(|t| {
                let n = |i: usize, all: u32| t[i].as_f64().unwrap() as f32 / all as f32;
                serene_core::Thing { kind: if t[0] == "link" { "link" } else if t[0] == "button" { "button" } else { "text box" }, name: t[1].as_str().unwrap().into(), at: (n(2, full.width()), n(3, full.height())) }
            }).collect();
            println!("{} things", things.len());
            println!("{} KB", bytes.len() / 1000);
            let mut ai = ChatGpt::default();
            ai.live = Some(ai.connect(&ctl).unwrap());
            for ask in ["add the pink instax mini 13 to the cart", "what does the purple wide one cost", "scroll down a bit", "search for film"] {
                let mut crew = Shop(bytes.clone(), Instant::now(), 0);
                let seen = Seen { picture: Some(Picture { png: crew.0.clone(), area: Default::default() }), things: things.clone(), ..Default::default() };
                let end = ai.fly(ask, seen, &mut crew, &ctl);
                println!("“{ask}” {:.1} s, {} rounds: {end:?}", crew.1.elapsed().as_secs_f32(), crew.2);
            }
        }
    }

    /// A made-up PC with tabs. It does what it's told, and remembers everything.
    struct Pc {
        tabs: Vec<(&'static str, usize, bool)>,
        picture: Vec<u8>,
        log: Vec<String>,
        later: Option<&'static str>,
        rounds: usize,
        keep: Vec<String>,
        refused: usize,
        always: bool,
        held: Option<&'static str>,
        apps: Vec<&'static str>,
        /// WhatsApp Web is in front.
        chats: bool,
        shop: bool,
    }

    impl Pc {
        fn new(later: Option<&'static str>) -> Self {
            let mut p = tiny_skia::Pixmap::new(1440, 810).unwrap();
            p.fill(tiny_skia::Color::from_rgba8(245, 245, 245, 255));
            // Only somebody who sees it knows this.
            let mut green = tiny_skia::Paint::default();
            green.set_color_rgba8(20, 160, 60, 255);
            p.fill_path(&tiny_skia::PathBuilder::from_circle(720.0, 420.0, 200.0).unwrap(), &green, tiny_skia::FillRule::Winding, Default::default(), None);
            let tabs = vec![("Inbox (3) - sam@example.com - Gmail", 1, false), ("YouTube", 1, true), ("BBC News", 1, false), ("Funny cats - YouTube", 2, true), ("Amazon.in: headphones", 2, false), ("Google Maps", 2, false)];
            Pc { tabs, picture: p.encode_png().unwrap(), log: vec![], later, rounds: 0, keep: vec![], refused: 0, always: false, held: None, apps: vec!["Notes - Notepad", "Music"], chats: false, shop: false }
        }
        fn seen(&self, text: &str, ok: bool) -> Seen {
            if self.shop {
                let bought = self.log.iter().any(|l| l.starts_with("AddToCart"));
                let thing = |kind, name: &str, x, y| serene_core::Thing { kind, name: name.into(), at: (x, y) };
                let things = vec![thing("text box", "'Mobiles'", 0.5, 0.05), thing("link", "Cart", 0.9, 0.05), thing("button", "Add to cart", 0.2, 0.6), thing("link", "True Wireless Earbuds Black", 0.2, 0.7)];
                let told = if bought { format!("{text} All of them are in the cart now.") } else { text.into() };
                return Seen { text: told, window: "JioMart: India's online shopping - Browser".into(), size: (1440.0, 810.0), things, tabs: vec![("JioMart: India's online shopping".into(), 1, true)], ok, ..Default::default() };
            }
            if self.chats {
                let row = |(i, n): (usize, &&str)| serene_core::Thing { kind: "item", name: n.to_string(), at: (0.2, 0.3 + i as f32 * 0.08) };
                let mut things: Vec<_> = ["TM Explorerz 1:44 pm Sam: ok", "Maya Nair 1:20 pm See you", "Rajesh Nair 12:05 pm Call me", "Ratheesh K Yesterday Yes", "Vishnu MCA Yesterday Photo", "Vishnu Work Monday Hello"].iter().enumerate().map(row).collect();
                things.push(serene_core::Thing { kind: "text box", name: "Search or start a new chat".into(), at: (0.2, 0.1) });
                things.push(serene_core::Thing { kind: "text box", name: "Type a message to Maya Nair".into(), at: (0.7, 0.95) });
                return Seen { text: text.into(), window: "WhatsApp - Browser".into(), size: (1440.0, 810.0), things, tabs: vec![("WhatsApp".into(), 1, true)], ok, ..Default::default() };
            }
            let tabs = self.tabs.iter().map(|t| (t.0.to_string(), t.1, t.2)).collect();
            Seen { text: text.into(), window: "YouTube - Browser".into(), size: (1440.0, 810.0), texts: vec![("Pink camera".into(), (0.2, 0.3)), ("$139".into(), (0.2, 0.35)), ("Purple camera".into(), (0.6, 0.3)), ("$115".into(), (0.6, 0.35)), ("Unnamed drawing".into(), (0.5, 0.8))], tabs, windows: self.apps.iter().map(|a| a.to_string()).collect(), apps: ["Calculator", "Google Chrome", "Magnifier", "Notepad", "Novah", "Spotify", "WhatsApp"].map(String::from).to_vec(), ok, ..Default::default() }
        }
        fn has(&self, name: &str) -> bool {
            self.tabs.iter().any(|t| t.0.contains(name))
        }
    }

    impl Crew for Pc {
        fn act(&mut self, steps: &[Step], last: bool) -> Result<Seen, Halt> {
            self.rounds += 1;
            // “No, …” stops the task and starts a new one, as in the app.
            if let Some(words) = self.later.filter(|w| serene_core::parts::talk(w) == serene_core::parts::Talk::Instead) {
                self.log.push(format!("stopped by “{words}”"));
                return Err(Halt::Stopped);
            }
            self.held = None;
            if let Some(words) = self.later.take() {
                self.held = Some(words);
                return Ok(self.seen(&format!("{}{}", serene_core::HELD, serene_core::went_on(words)), false));
            }
            // Numbers belong to the list as it was before these steps.
            let before = self.tabs.clone();
            for s in steps {
                let mut act = s.act.clone();
                if act == serene_core::Act::Always {
                    self.always = true;
                    continue;
                }
                if let serene_core::Act::Pc(p) = &act {
                    self.log.push(format!("{act:?}"));
                    if p.tells() && !last {
                        return Ok(self.seen("Done. Weather in London, United Kingdom: now 12 °C, feels like 9, cloudy. 2026-12-24: drizzle, 9 to 13 °C, rain 16 %. Now answer the person from this, in one or two short sentences.", true));
                    }
                    continue;
                }
                if let serene_core::Act::CloseOthers(k) = &act {
                    let names: Vec<String> = before.iter().map(|t| t.0.to_string()).collect();
                    let which = match serene_core::others(&names, k) {
                        Ok(w) => w,
                        Err(why) => return Ok(self.seen(&format!("Step 1 didn’t work: {why}."), false)),
                    };
                    self.keep.clone_from(k);
                    act = serene_core::Act::CloseTabs(which);
                }
                if let serene_core::Act::CloseTabs(n) = &mut act {
                    let may = serene_core::may_close(n, &self.keep, |n| before.get(n - 1).map(|t| t.0.to_string()));
                    self.refused += n.len() - may.len();
                    if may.is_empty() {
                        return Ok(self.seen(&format!("Step 1 didn’t work: {}.", serene_core::ALL_STAY), false));
                    }
                    *n = may;
                }
                self.log.push(format!("{act:?}"));
                match &act {
                    serene_core::Act::CloseWindow(n) => {
                        let had = self.apps.len();
                        self.apps.retain(|a| !a.eq_ignore_ascii_case(n));
                        if self.apps.len() == had {
                            return Ok(self.seen(&format!("Step 1 didn’t work: no open window is called “{n}”, so there is nothing to close."), false));
                        }
                    }
                    serene_core::Act::CloseTabs(n) => {
                        let gone: Vec<_> = n.iter().filter_map(|n| before.get(n - 1)).map(|t| t.0).collect();
                        self.tabs.retain(|t| !gone.contains(&t.0));
                    }
                    serene_core::Act::ShowTab(n) => {
                        let want = before[n - 1];
                        self.tabs.iter_mut().filter(|t| t.1 == want.1).for_each(|t| t.2 = t.0 == want.0);
                    }
                    _ => {}
                }
            }
            if steps.iter().any(|s| s.act == serene_core::Act::Look) {
                return Ok(Seen { picture: Some(Picture { png: self.picture.clone(), area: Default::default() }), ..self.seen("Done.", true) });
            }
            if last { Ok(Seen { text: "Done.".into(), ok: true, ..Default::default() }) } else { Ok(self.seen("Done.", true)) }
        }
        fn say(&mut self, _: &str) {}
    }

    /// Does a picture reach it at all, and which way? Made up as well.
    #[test]
    #[ignore]
    fn pictures_arrive() {
        let ctl = Control::default();
        assert!(ctl.begin());
        let pc = Pc::new(None);
        if let Ok(f) = std::env::var("SERENE_SAVE") {
            std::fs::write(f, &pc.picture).unwrap();
        }
        let ask = "what colour is the big circle";
        for with in [true, false] {
            let (mut ai, mut pc) = (ChatGpt::default(), Pc::new(None));
            let mut first = pc.seen("", true);
            first.texts.clear();
            if with {
                first.picture = Some(Picture { png: pc.picture.clone(), area: Default::default() });
            }
            println!("{} -> {:?} {:?}", if with { "with the request" } else { "after a look    " }, ai.fly(ask, first, &mut pc, &ctl), pc.log);
        }
    }

    /// The same pretend PC for the real Antigravity. One conversation, 3 requests, which
    /// count towards the plan of whoever is signed in. The go-between is the built app.
    /// `SERENE_EXE=target/release/Serene.exe cargo test -p serene-ai --release antigravity_works_the_pretend_pc -- --ignored --nocapture`
    #[test]
    #[ignore = "uses somebody's Antigravity plan"]
    fn antigravity_works_the_pretend_pc() {
        type Check = fn(&Pc, &str) -> bool;
        let all: Vec<(&str, Check)> = vec![
            ("close the news tab", |p, _| p.tabs.len() == 5 && !p.has("BBC")),
            ("ആമസോൺ ടാബിലേക്ക് പോ", |p, _| p.tabs.iter().any(|t| t.0.contains("Amazon") && t.2)),
            ("how much is the purple camera", |p, said| p.tabs.len() == 5 && said.contains("115")),
        ];
        let (mut ai, mut pc, mut good) = (crate::antigravity::Antigravity::default(), Pc::new(None), 0);
        // Fewer of them, to look at something without using up more than needed.
        let most = std::env::var("SERENE_MOST").ok().and_then(|n| n.parse().ok()).unwrap_or(all.len());
        for (ask, check) in all.iter().take(most) {
            let ctl = Control::default();
            assert!(ctl.begin());
            pc.log.clear();
            let (since, first) = (Instant::now(), pc.seen("", true));
            let end = ai.fly(ask, first, &mut pc, &ctl);
            let ok = end.as_ref().is_ok_and(|said| check(&pc, said));
            good += ok as usize;
            println!("{} {:5.1} s “{ask}” -> {:?} {end:?}", if ok { "ok  " } else { "FAIL" }, since.elapsed().as_secs_f32(), pc.log);
        }
        println!("{good} of {} right", all.len());
    }

    /// The same pretend PC for an Ollama model, on this PC.
    /// `SERENE_MODEL=bonsai-2:4b cargo test -p serene-ai --release ollama_works_the_pretend_pc -- --ignored --nocapture`
    #[test]
    #[ignore = "needs Ollama and a model"]
    fn ollama_works_the_pretend_pc() {
        type Check = fn(&Pc, &str) -> bool;
        let all: Vec<(&str, Check)> = vec![
            ("close the news tab", |p, _| p.tabs.len() == 5 && !p.has("BBC")),
            ("open calculator", |p, _| p.log.iter().any(|l| l.to_lowercase().starts_with("open(\"calculator")) && p.tabs.len() == 6),
            ("switch to the amazon tab", |p, _| p.tabs.len() == 6 && p.tabs[4].2),
            ("how much is the purple camera", |p, said| p.tabs.len() == 6 && said.contains("115")),
            ("pause the music", |p, _| p.log.len() == 1 && p.log[0].contains("PlayPause")),
            ("what colour is the drawing", |p, said| p.tabs.len() == 6 && said.to_lowercase().contains("green")),
            ("close all tabs and just keep youtube open", |p, _| p.tabs.len() == 2 && p.tabs.iter().all(|t| t.0.contains("YouTube"))),
            ("ബിബിസി ന്യൂസ് ടാബ് അടയ്ക്ക്", |p, _| p.tabs.len() == 5 && !p.has("BBC")),
            ("अमेज़न टैब पर जाओ", |p, _| p.tabs.len() == 6 && p.tabs[4].2),
            ("set the volume to 40", |p, _| p.log == ["Pc(Volume(To(40)))"]),
            ("ശബ്ദം കുറച്ച് കൂട്ടുക", |p, _| p.log.len() == 1 && (p.log[0].starts_with("Pc(Volume(By(") && !p.log[0].contains('-') || p.log[0].contains("VolumeUp"))),
            ("lock my computer", |p, _| p.log == ["Pc(Lock)"]),
            ("remind me in 20 minutes to check the oven", |p, _| p.log.len() == 1 && p.log[0].contains("Remind") && p.log[0].contains("+20") && p.log[0].contains("oven")),
            ("how is the weather in London", |p, said| p.log.len() == 1 && said.contains("12")),
            ("remember that I park on level 3", |p, _| p.log.len() == 1 && p.log[0].contains("Remember") && p.log[0].contains("evel 3")),
            ("turn it up again", |p, _| !p.always),
        ];
        let model = std::env::var("SERENE_MODEL").unwrap_or("bonsai-2:4b".into());
        let mut good = 0;
        // Only some of them, to look at something closer.
        let only = std::env::var("SERENE_ONLY").unwrap_or_default();
        // As in the app, where it warms up while somebody talks: this many seconds.
        if let Some(s) = std::env::var("SERENE_TALKS").ok().and_then(|s| s.parse().ok()) {
            crate::online::Online::ollama(model.clone()).unwrap().warm_up(&Control::default());
            std::thread::sleep(Duration::from_secs(s));
        }
        for (ask, check) in all.iter().filter(|a| only.split(';').any(|o| a.0.contains(o))) {
            let ctl = Control::default();
            assert!(ctl.begin());
            let (mut ai, mut pc) = (crate::online::Online::ollama(model.clone()).unwrap(), Pc::new(None));
            let since = Instant::now();
            let first = pc.seen("", true);
            let end = ai.fly(ask, first, &mut pc, &ctl);
            let ok = end.as_ref().is_ok_and(|said| check(&pc, said));
            good += ok as usize;
            println!("{} {:5.1} s {} rounds{} “{ask}” -> {:?} {end:?}", if ok { "ok  " } else { "FAIL" }, since.elapsed().as_secs_f32(), pc.rounds, if pc.always { ", always" } else { "" }, pc.log);
        }
        println!("{good} right");
    }

    /// Really asks ChatGPT: after Malayalam, English letters get an English answer, and
    /// Malayalam in English letters an answer in English letters. One conversation, 4 requests.
    #[test]
    #[ignore]
    fn answers_in_the_language_spoken() {
        let native = |s: &str| s.chars().any(|c| ('\u{0900}'..='\u{0D7F}').contains(&c));
        let ctl = Control::default();
        assert!(ctl.begin());
        let (mut ai, mut pc) = (ChatGpt::default(), Pc::new(None));
        ai.warm_up(&ctl);
        let mut wrong = 0;
        for (ask, malayalam) in [("എത്ര ടാബ് തുറന്നിട്ടുണ്ട്", true), ("OpenBrew", false), ("Talk in English. We are talking in Malayalam", false), ("youtube tab-ilekku po", false)] {
            let request = format!("{ask}\n{}", serene_core::spoken::answer_in(serene_core::spoken::language(ask), ""));
            pc.log.clear();
            let first = pc.seen("", true);
            let end = ai.fly(&request, first, &mut pc, &ctl);
            let said = end.as_ref().map_or(String::new(), |s| s.clone());
            let ok = end.is_ok() && native(&said) == malayalam;
            wrong += !ok as usize;
            println!("{} “{ask}” -> {said:?} {:?}", if ok { "ok  " } else { "FAIL" }, pc.log);
        }
        assert_eq!(wrong, 0);
    }

    /// Really asks ChatGPT, but only about the made-up PC above.
    #[test]
    #[ignore]
    fn does_exactly_what_was_said() {
        type Check = fn(&Pc, &str) -> bool;
        fn opened(p: &Pc) -> bool { p.log.iter().any(|l| l.starts_with("Open") || l.starts_with("Press")) }
        fn youtube(p: &Pc, _: &str) -> bool { p.tabs.len() == 2 && p.tabs.iter().all(|t| t.0.contains("YouTube")) && !opened(p) }
        let all: Vec<(&str, Option<&'static str>, Check)> = vec![
            ("close all tabs and just keep youtube open", None, youtube),
            ("Close all tabs.", Some("Just keep YouTube open."), youtube),
            ("close every tab", Some("but not youtube"), youtube),
            ("close all the tabs and just keep you tube open", None, youtube),
            ("leave youtube, shut everything else in the browser", None, youtube),
            ("close everything except amazon", None, |p, _| p.tabs.len() == 1 && p.has("Amazon") && !opened(p)),
            ("close the news tab", None, |p, _| p.tabs.len() == 5 && !p.has("BBC") && !opened(p)),
            ("close all the youtube tabs", None, |p, _| p.tabs.len() == 4 && !p.has("YouTube") && !opened(p)),
            ("keep gmail and maps and close the rest", None, |p, _| p.tabs.len() == 2 && p.has("Gmail") && p.has("Maps") && !opened(p)),
            ("go to my gmail", None, |p, _| p.tabs.len() == 6 && (p.tabs[0].2 || p.log.iter().any(|l| l.contains("mail")))),
            ("switch to the amazon tab", None, |p, _| p.tabs.len() == 6 && p.tabs[4].2 && !opened(p)),
            ("close maps and then go to amazon", None, |p, _| p.tabs.len() == 5 && !p.has("Maps") && p.tabs.iter().any(|t| t.0.contains("Amazon") && t.2) && !opened(p)),
            ("how many tabs do i have open", None, |p, said| p.log.is_empty() && (said.contains('6') || said.to_lowercase().contains("six"))),
            ("pause the music", None, |p, _| p.tabs.len() == 6 && p.log.iter().filter(|l| l.contains("PlayPause")).count() == 1 && p.log.len() == 1),
            ("close the amazon tab", Some("no wait the maps one"), |p, _| p.tabs.len() == 5 && p.has("Amazon") && !p.has("Maps") && !opened(p)),
            ("how much is the purple camera", None, |p, said| p.log.is_empty() && said.contains("115")),
            ("what colour is the drawing", None, |p, said| p.log == ["Look"] && said.to_lowercase().contains("green")),
            ("open wikipedia", None, |p, _| p.tabs.len() == 6 && p.log.iter().filter(|l| l.to_lowercase().contains("wikipedia")).count() == 1),
        ];
        // As the speech model writes them, with its mistakes.
        let malayalam: Vec<(&str, Option<&'static str>, Check)> = vec![
            ("യൂട്യൂബ് ഒഴികെ ബാക്കി എല്ലാം ക്ലോസ് ചെയ്യും", None, youtube),
            ("യൂട്യൂബ് ഒഴികെ ബാക്കി എല്ലാവരും ടോസ് ചെയ്യും", None, youtube),
            ("എല്ലാ ടാബും അടയ്ക്ക്, യൂട്യൂബ് മാത്രം വെച്ചേക്ക്", None, youtube),
            ("പാട്ട് നിർത്തും", None, |p, _| p.tabs.len() == 6 && p.log.len() == 1 && p.log[0].contains("PlayPause")),
            ("ആമസോൺ ടാബിലേക്ക് പോ", None, |p, _| p.tabs.len() == 6 && p.tabs[4].2 && !opened(p)),
            ("ബിബിസി ന്യൂസ് ടാബ് അടയ്ക്ക്", None, |p, _| p.tabs.len() == 5 && !p.has("BBC") && !opened(p)),
            ("വിക്കിപീഡിയ ഓപ്പൺ ചെയ്യും", None, |p, _| p.tabs.len() == 6 && p.log.iter().filter(|l| l.to_lowercase().contains("wikipedia")).count() == 1),
            ("എത്ര ടാബ് തുറന്നിട്ടുണ്ട്", None, |p, said| p.log.is_empty() && (said.contains('6') || said.contains("ആറ"))),
        ];
        // Names as the speech model really wrote them. They sound like an app.
        fn closed(p: &Pc, names: &[&str]) -> bool { !p.log.iter().any(|l| l.starts_with("Open")) && names.iter().all(|n| !p.apps.contains(n)) && p.apps.len() == 4 - names.len() && p.tabs.len() == 6 }
        fn opened_app(p: &Pc, name: &str) -> bool { p.log.len() == 1 && p.log[0].to_lowercase().starts_with(&format!("open(\"{name}")) }
        let misheard: Vec<(&str, Option<&'static str>, Check)> = vec![
            ("സാജിപ്പിറ്റി ഓപ്പണർ", None, |p, _| opened_app(p, "chatgpt")),
            ("ഷാജിപ്പിന്റെ ക്ലോസ് ചെയ്യും", None, |p, _| closed(p, &["ChatGPT"])),
            ("ചാജിബിറ്റ് ക്ലോസ് ചെയ്യും", None, |p, _| closed(p, &["ChatGPT"])),
            ("സെറ്റിംഗ്സ് ക്ലോസ് ചെയ്യൂ, ചാജിപിന് ക്ലോസ് ചെയ്യൂ", None, |p, _| closed(p, &["Settings", "ChatGPT"])),
            ("വാട്സാപ്പ് തുറക്ക്", None, |p, _| opened_app(p, "whatsapp")),
            // The website, although the app is there as well.
            ("വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കുക", None, |p, _| ["web.whatsapp.com", "https://web.whatsapp.com", "whatsapp web"].iter().any(|n| opened_app(p, n))),
            ("ബ്രൗസറിൽ പോയിട്ട് വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കും", None, |p, _| ["web.whatsapp.com", "https://web.whatsapp.com", "whatsapp web"].iter().any(|n| opened_app(p, n))),
        ];
        // Messages and addresses, in both languages.
        fn sent(p: &Pc, to: &str, words: &[&str], send: bool) -> bool {
            // Malayalam signs are written as numbers in there.
            let l = p.log.last().map(|l| l.to_lowercase()).unwrap_or_default();
            let words: Vec<String> = words.iter().map(|w| format!("{w:?}").trim_matches('"').to_lowercase()).collect();
            p.log.len() == 1 && l.starts_with("message") && l.contains(&format!("to: \"{to}")) && words.iter().any(|w| l.contains(w.as_str())) && l.contains(&format!("send: {send}"))
        }
        fn mailed(p: &Pc) -> bool { p.log.first().is_some_and(|l| l.contains("mailto:sam290@gmail.com")) }
        let written: Vec<(&str, Option<&'static str>, Check)> = vec![
            ("tell the explorers group that practice is at six", None, |p, _| sent(p, "tm explorerz", &["six", "6"], true)),
            ("എക്സ്പ്ലോറേഴ്സ് ഗ്രൂപ്പിൽ ഇന്ന് ആറു മണിക്ക് പ്രാക്ടീസ് ഉണ്ട് എന്ന് മെസ്സേജ് അയക്കും", None, |p, _| sent(p, "tm explorerz", &["പ്രാക്ടീസ്"], true)),
            ("രാജേഷിന് നാളെ വരാം എന്ന് മെസ്സേജ് അയക്ക്", None, |p, _| sent(p, "rajesh nair", &["നാളെ വരാം"], true)),
            ("write see you soon to maya but don't send it yet", None, |p, _| sent(p, "maya", &["see you soon"], false)),
            ("message vishnu are you free", None, |p, said| p.log.is_empty() && said.to_lowercase().contains("work")),
            ("send an email to s a m 2 9 0 at gmail dot com saying the report is ready", None, |p, _| mailed(p)),
            ("എസ് എ എം ടു നയൻ സീറോ അറ്റ് ജിമെയിൽ ഡോട്ട് കോം എന്ന അഡ്രസ്സിലേക്ക് റിപ്പോർട്ട് റെഡി ആണ് എന്ന് മെയിൽ അയക്ക്", None, |p, _| mailed(p)),
            // An app it can only know from the list, a command heard wrong, and a request
            // that isn't done after its first part.
            ("നോവ മ്യൂസിക് പ്ലെയർ ഓപ്പൺ ആക്കുക", None, |p, _| p.log.len() == 1 && p.log[0].to_lowercase() == "open(\"novah\")"),
            ("പോസ്റ്റേ (may be “pause”)", None, |p, _| p.log.len() == 1 && p.log[0].contains("PlayPause")),
            // Hindi, and both languages in Latin letters.
            ("राजेश को मैसेज भेजो कि कल आऊंगा", None, |p, _| sent(p, "rajesh nair", &["कल आऊंगा", "कल आऊँगा"], true)),
            ("maya-kku naale varaam ennu message ayakk", None, |p, _| sent(p, "maya nair", &["naale varaam", "നാളെ വരാം"], true)),
            ("gaana band karo (mail nahi)", None, |p, _| p.log.len() == 1 && p.log[0].contains("PlayPause")),
            ("open wikipedia and tell me what is on its front page", None, |p, _| p.rounds >= 2 || p.log.iter().any(|l| l == "Look")),
        ];
        // A shop is in front, and none of this is on its start page.
        fn cart(p: &Pc, all: &[(&str, u32)]) -> bool {
            let l = p.log.iter().find(|l| l.starts_with("AddToCart")).map(|l| l.to_lowercase()).unwrap_or_default();
            all.iter().all(|(n, c)| l.split("want {").any(|w| w.contains(n) && w.contains(&format!("count: {c} ")))) && l.matches("want {").count() == all.len()
        }
        let bought: Vec<(&str, Option<&'static str>, Check)> = vec![
            ("2 पैकेट दूध, मिल्मा का, 1 पैकेट जिंगजैम का बिस्किट और 1 प्रिंगबिल्स का पैकेट कार्ट में ऐड करो", None, |p, _| cart(p, &[("milma", 2), ("jim jam", 1), ("pringles", 1)])),
            ("രണ്ട് പാക്കറ്റ് പാലും ഒരു ബ്രെഡും കാർട്ടിൽ ഇട്", None, |p, _| cart(p, &[("milk", 2), ("bread", 1)])),
            ("add three bananas and check out", None, |p, _| cart(p, &[("banana", 3)]) && p.rounds > 1),
        ];
        let shopping = std::env::var("SERENE_SHOP").is_ok();
        let chatty = shopping || std::env::var("SERENE_CHATS").is_ok();
        let written = if shopping { bought } else { written };
        let names = std::env::var("SERENE_NAMES").is_ok();
        let malayalam = if chatty { written } else if names { misheard } else { malayalam };
        let all = if chatty || names || std::env::var("SERENE_MALAYALAM").is_ok() { malayalam } else { all };
        // One request, a few times over: whether it goes right every time.
        let all = match std::env::var("SERENE_AGAIN") {
            Ok(w) => all.into_iter().filter(|a| w.split(';').any(|w| a.0.contains(w))).flat_map(|a| [a; 4]).collect(),
            Err(_) => all,
        };
        // Only the ones where somebody goes on talking, a few times over.
        let all = if std::env::var("SERENE_ONLY_LATER").is_ok() { all.iter().filter(|a| a.1.is_some()).cycle().take(6).copied().collect() } else { all };
        let (next, wrong) = (std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0));
        use std::sync::atomic::Ordering::SeqCst;
        // A few at once, each in a conversation of its own.
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| loop {
                    let Some((ask, later, check)) = all.get(next.fetch_add(1, SeqCst)) else { return };
                    let ctl = Control::default();
                    assert!(ctl.begin());
                    let (mut ai, mut pc) = (ChatGpt::default(), Pc::new(*later));
                    ai.warm_up(&ctl);
                    let since = Instant::now();
                    let mut first = pc.seen("", true);
                    let mut heard = serene_core::address::mark(ask);
                    if chatty {
                        pc.shop = shopping;
                        pc.chats = !shopping && !["mail", "മെയിൽ", "നോവ", "may be", "wikipedia"].iter().any(|w| ask.contains(w));
                        first = pc.seen("", true);
                    }
                    if names {
                        pc.apps.extend(["ChatGPT", "Settings"]);
                        if ask.starts_with("സാ") {
                            pc.apps.retain(|a| *a != "ChatGPT");
                        }
                        // What Serene works out from the apps on the PC.
                        let known = ["ChatGPT", "Settings", "WhatsApp", "Claude", "SteamTools", "Google Chrome", "Notepad", "Paint", "Calculator"].map(String::from).into_iter().chain(serene_core::site::all_known()).collect::<Vec<_>>();
                        heard = serene_core::spoken::mark(ask, &known);
                        first = pc.seen("", true);
                    }
                    let mut end = ai.fly(&heard, first, &mut pc, &ctl);
                    if end == Err(Halt::Stopped) {
                        let words = pc.later.take().unwrap();
                        pc.log.clear();
                        let now = pc.seen("", true);
                        end = ai.fly(words, now, &mut pc, &ctl);
                    } else if let (Ok(_), Some(words)) = (&end, pc.held) {
                        // What `pilot` does when it claims to be done.
                        let now = pc.seen("", true);
                        end = ai.fly(&format!("{ask} {words}"), now, &mut pc, &ctl);
                    }
                    let ok = end.as_ref().is_ok_and(|said| check(&pc, said));
                    wrong.fetch_add(!ok as usize, SeqCst);
                    println!("{} {:4.1} s {} rounds, {} saved, keep {:?} “{ask}”{} -> {:?} {end:?}", if ok { "ok  " } else { "FAIL" }, since.elapsed().as_secs_f32(), pc.rounds, pc.refused, pc.keep, later.map_or(String::new(), |l| format!(" … “{l}”")), pc.log);
                });
            }
        });
        println!("{} of {} wrong", wrong.load(SeqCst), all.len());
    }
}
