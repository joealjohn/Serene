//! Gemini, with a key from Google AI Studio, and Ollama, which runs models on this PC.
//! Both talk in almost the same way, so they share everything but the details.
use crate::hands;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use serene_core::{Control, Crew, Halt, Pilot, Seen};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta/openai";
const GEMINI_MODEL: &str = "gemini-3.8-flash";
const OLLAMA: &str = "http://127.0.0.1:11434";
/// Past this, a new conversation is faster and costs less.
const LONG: i64 = 150_000;
/// How much an Ollama model keeps in mind. Its own 4096 wouldn't even hold the rules.
const MIND: i64 = 16_384;
/// A small model can go round in circles.
const ROUNDS: usize = 40;

/// The Ollama model that's chosen in the settings.
pub static MODEL: Mutex<String> = Mutex::new(String::new());

pub fn ollama_model() -> String {
    MODEL.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Gemini,
    Ollama,
}

pub struct Online {
    kind: Kind,
    base: String,
    key: String,
    model: String,
    talk: Vec<Value>,
    used: i64,
    size: (f32, f32),
    /// Whether it can look at pictures. Not known until Ollama is asked.
    sees: Option<bool>,
    thinks: bool,
    /// Kept, because the open connection lives in it. A new one for every step would cost
    /// a good part of a second with Gemini.
    net: ureq::Agent,
}

/// One answer, the same for both.
struct Reply {
    /// As it came. Gemini puts a signature in it that has to go back unchanged.
    whole: Value,
    said: String,
    calls: Vec<Call>,
    cut: bool,
    used: i64,
}

struct Call {
    id: String,
    input: Result<Value, String>,
}

fn failed(s: impl Into<String>) -> Halt {
    Halt::Failed(s.into())
}

fn agent(wait: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent("Serene")
        .timeout_connect(Some(Duration::from_secs(10)))
        .max_idle_age(Duration::from_secs(100))
        .timeout_recv_response(Some(Duration::from_secs(wait)))
        .timeout_recv_body(Some(Duration::from_secs(wait)))
        .build()
        .into()
}

/// Google's service refuses some words of a full JSON schema.
fn plainer(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.remove("additionalProperties");
            m.values_mut().for_each(plainer);
        }
        Value::Array(a) => a.iter_mut().for_each(plainer),
        _ => {}
    }
}

/// Small models sometimes write the call down instead of making it.
fn written(said: &str) -> Option<Value> {
    let from = said.find('{')?;
    let v: Value = serde_json::from_str(said.get(from..=said.rfind('}')?)?).ok()?;
    let inner = v.get("arguments").or_else(|| v.get("parameters")).cloned().unwrap_or(v);
    inner.get("steps").is_some_and(Value::is_array).then_some(inner)
}

impl Online {
    pub fn gemini(key: Option<String>) -> Result<Self, Halt> {
        let key = key.ok_or_else(|| failed("Gemini needs your Google API key. Add it in the settings."))?;
        Ok(Self::at(Kind::Gemini, GEMINI.into(), key, GEMINI_MODEL.into()))
    }

    pub fn ollama(model: String) -> Result<Self, Halt> {
        if model.is_empty() {
            return Err(failed("Choose an Ollama model in the settings first."));
        }
        Ok(Self::at(Kind::Ollama, OLLAMA.into(), String::new(), model))
    }

    fn at(kind: Kind, base: String, key: String, model: String) -> Self {
        let sees = (kind == Kind::Gemini).then_some(true);
        let mut new = Online { kind, base, key, model, talk: vec![], used: 0, size: (1.0, 1.0), sees, thinks: false, net: agent(if kind == Kind::Gemini { 90 } else { 300 }) };
        new.forget();
        new
    }

    fn forget(&mut self) {
        (self.talk, self.used) = (vec![json!({ "role": "system", "content": hands::RULES })], 0);
    }

    fn body(&self) -> Value {
        let mut schema = hands::schema();
        if self.kind == Kind::Gemini {
            plainer(&mut schema);
        }
        let tools = json!([{ "type": "function", "function": { "name": hands::TOOL, "description": hands::describe(), "parameters": schema } }]);
        match self.kind {
            Kind::Gemini => json!({ "model": self.model, "messages": self.talk, "tools": tools, "tool_choice": "auto", "reasoning_effort": "low" }),
            // Thinking first makes a small model get about twice as much right.
            Kind::Ollama => json!({ "model": self.model, "messages": self.talk, "tools": tools, "stream": true, "think": self.thinks, "keep_alive": "15m", "options": { "num_ctx": MIND, "temperature": 0.2, "num_predict": 3000 } }),
        }
    }

    /// Asks, and gives up at once when somebody presses Stop.
    fn ask(&self, ctl: &Control) -> Result<Reply, Halt> {
        let (tx, rx) = channel();
        let gone = Arc::new(AtomicBool::new(false));
        let (kind, key, body, left, net) = (self.kind, self.key.clone(), self.body().to_string(), gone.clone(), self.net.clone());
        let url = format!("{}{}", self.base, if kind == Kind::Gemini { "/chat/completions" } else { "/api/chat" });
        std::thread::spawn(move || {
            let _ = tx.send(send(&net, kind, &url, &key, &body, &left));
        });
        let got = loop {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(got) => break got,
                Err(RecvTimeoutError::Timeout) => {
                    if let Err(why) = ctl.wait(Duration::ZERO) {
                        // Ollama stops working on it when nobody listens any more.
                        gone.store(true, SeqCst);
                        return Err(why);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break Err((0, String::new())),
            }
        };
        got.map_err(|(status, text)| self.explain(status, &text)).map(|v| self.read(v))
    }

    fn explain(&self, status: u16, text: &str) -> Halt {
        let low = text.to_lowercase();
        failed(match (self.kind, status) {
            (Kind::Ollama, 0) => "I can’t reach Ollama. Start the Ollama app, then ask again.".into(),
            (Kind::Ollama, 404) => format!("Ollama doesn’t have “{}” any more. Choose another model in the settings.", self.model),
            (Kind::Ollama, 400) if low.contains("does not support tools") => format!("“{}” can’t use tools, so it can’t work your PC. Choose another model in the settings.", self.model),
            (Kind::Ollama, _) if low.contains("memory") => format!("“{}” needs more memory than this PC has free. Choose a smaller model in the settings.", self.model),
            (Kind::Ollama, _) => "Ollama had a problem. Try again in a moment.".into(),
            (_, 0) => "I can’t reach Gemini. Check your internet.".into(),
            (_, 401 | 403) => "Google didn’t accept the API key. Add it again in the settings.".into(),
            (_, 400) if low.contains("api key") || low.contains("api_key") => "Google didn’t accept the API key. Add it again in the settings.".into(),
            (_, 429) => "You’ve reached a limit of your Gemini key. Wait a minute, or try again tomorrow if it goes on.".into(),
            (_, 404) => "Google doesn’t offer this Gemini model to your key.".into(),
            (_, 500..) => "Gemini is busy right now. Try again in a moment.".into(),
            _ => "Gemini had a problem. Try again in a moment.".into(),
        })
    }

    fn read(&self, v: Value) -> Reply {
        let gemini = self.kind == Kind::Gemini;
        let (mut whole, end) = if gemini { (v["choices"][0]["message"].clone(), &v["choices"][0]["finish_reason"]) } else { (v["message"].clone(), &v["done_reason"]) };
        if !whole.is_object() {
            whole = json!({ "role": "assistant", "content": "" });
        }
        whole["role"] = "assistant".into();
        let mut said = whole["content"].as_str().unwrap_or_default().to_string();
        let mut calls: Vec<Call> = whole["tool_calls"].as_array().into_iter().flatten().map(|c| {
            let a = &c["function"]["arguments"];
            // Gemini sends text with JSON in it, and Ollama the JSON itself.
            let input = a.as_str().map_or(Ok(a.clone()), |t| serde_json::from_str(t).map_err(|_| "That wasn’t valid.".to_string()));
            Call { id: c["id"].as_str().unwrap_or_default().into(), input }
        }).collect();
        if calls.is_empty() && !gemini {
            if let Some(input) = written(&said) {
                whole = json!({ "role": "assistant", "content": "", "tool_calls": [{ "function": { "name": hands::TOOL, "arguments": input } }] });
                calls.push(Call { id: String::new(), input: Ok(input) });
                said.clear();
            }
        }
        let used = if gemini { v["usage"]["prompt_tokens"].as_i64() } else { v["prompt_eval_count"].as_i64() };
        Reply { whole, said, calls, cut: end == "length", used: used.unwrap_or(0) }
    }

    fn answer(&self, call: &Call, text: &str) -> Value {
        match self.kind {
            Kind::Gemini => json!({ "role": "tool", "tool_call_id": call.id, "content": text }),
            Kind::Ollama => json!({ "role": "tool", "tool_name": hands::TOOL, "content": text }),
        }
    }

    fn person(&self, text: &str, png: Option<Vec<u8>>) -> Value {
        let Some(png) = png else { return json!({ "role": "user", "content": text }) };
        let picture = STANDARD.encode(&png);
        match self.kind {
            Kind::Gemini => json!({ "role": "user", "content": [{ "type": "image_url", "image_url": { "url": format!("data:{};base64,{picture}", hands::mime(&png)) } }, { "type": "text", "text": text }] }),
            Kind::Ollama => json!({ "role": "user", "content": text, "images": [picture] }),
        }
    }

    fn work(&mut self, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        let (mut acted, mut told, mut wrong) = (false, false, 0);
        let mut worked: Option<Value> = None;
        for _ in 0..ROUNDS {
            let reply = self.ask(ctl)?;
            self.used = reply.used;
            self.talk.push(reply.whole.clone());
            let said = hands::tidy(&reply.said);
            // Small models like to say that it's done before they did anything. An answer
            // to a question has words in it, and nothing is left of a mere “OK”.
            if self.kind == Kind::Ollama && reply.calls.is_empty() && said.is_empty() && !reply.cut && !acted && !told {
                told = true;
                self.talk.push(self.person("(This comes from Serene. Nothing has been done yet: you didn’t use the tool. Do what the person asked now, by calling desktop with the steps.)", None));
                continue;
            }
            acted |= !reply.calls.is_empty();
            if reply.calls.is_empty() {
                return if reply.cut { Err(failed("The answer was cut off. Try asking for less at once.")) } else { Ok(said) };
            }
            if !said.is_empty() {
                crew.say(&said);
            }
            // The same steps again, right after they worked: a small model that doesn't see
            // that it's done. Pressing pause twice would start the music again.
            let input = reply.calls[0].input.clone().ok().map(|v| v["steps"].clone());
            if self.kind == Kind::Ollama && input.is_some() && input == worked {
                for call in &reply.calls {
                    self.talk.push(self.answer(call, "That was done already. The request is finished."));
                }
                return Ok(String::new());
            }
            worked = None;
            let (mut picture, mut stopped, mut early) = (None, None, None);
            for (i, call) in reply.calls.iter().enumerate() {
                // Every call needs an answer, even after a stop.
                if i > 0 {
                    self.talk.push(self.answer(call, "Not done. Send one call at a time."));
                    continue;
                }
                let read = call.input.clone().and_then(|v| hands::read(&v, self.size).map(|s| (hands::answer(&v, &s), s)));
                let text = match read {
                    Err(why) => {
                        wrong += 1;
                        if wrong == 3 && self.kind == Kind::Ollama {
                            return Err(failed("The model didn’t get that right. Say it in other words, or choose another AI in the settings."));
                        }
                        let example = if self.kind == Kind::Ollama { r#" Each step has its own fields, like these: {"steps":[{"action":"open","text":"Notepad","effect":"none"},{"action":"show_tab","tabs":[2],"effect":"none"}]}"# } else { "" };
                        format!("Nothing was done. {why}{example}")
                    }
                    Ok((answer, steps)) => match crew.act(&steps, answer.is_some()) {
                        Ok(seen) if seen.ok && answer.is_some() => {
                            early = answer;
                            "Done. The request is finished.".into()
                        }
                        Ok(mut seen) => {
                            worked = input.clone().filter(|_| seen.ok);
                            let blind = self.sees == Some(false) && seen.picture.is_some();
                            if blind {
                                seen.picture = None;
                            }
                            self.size = hands::span(&seen, self.size);
                            let words = hands::words(&seen, self.size);
                            picture = seen.picture.map(|p| p.png);
                            if blind { format!("{words} You can’t see pictures, so never use look. Work from the lists.") } else { words }
                        }
                        Err(why) => {
                            stopped = Some(why);
                            "The person stopped this. It was not done.".into()
                        }
                    },
                };
                self.talk.push(self.answer(call, &text));
            }
            if let Some(why) = stopped {
                return Err(why);
            }
            if let Some(a) = early {
                return Ok(a);
            }
            if let Some(png) = picture {
                self.talk.push(self.person("(This is the picture you asked for. It comes from Serene, not from the person.)", Some(png)));
            }
        }
        Err(failed("That took too many steps, so I stopped. Try asking for one thing at a time."))
    }

    /// What this Ollama model can do. An older Ollama doesn't say, and then it just tries.
    fn learn(&mut self) -> Result<(), Halt> {
        if self.sees.is_some() {
            return Ok(());
        }
        let can = abilities(&self.base, &self.model);
        let has = |what: &str| can.as_ref().is_none_or(|c| c.iter().any(|a| a == what));
        if !has("tools") {
            return Err(self.explain(400, "does not support tools"));
        }
        self.sees = can.is_some().then(|| has("vision"));
        self.thinks = can.is_some() && has("thinking");
        Ok(())
    }
}

fn send(net: &ureq::Agent, kind: Kind, url: &str, key: &str, body: &str, gone: &AtomicBool) -> Result<Value, (u16, String)> {
    let lost = |_| (0, String::new());
    let mut ask = net.post(url).header("content-type", "application/json");
    if !key.is_empty() {
        ask = ask.header("authorization", &format!("Bearer {key}"));
    }
    let mut got = ask.send(body).map_err(lost)?;
    let status = got.status().as_u16();
    if status != 200 {
        return Err((status, got.body_mut().read_to_string().unwrap_or_default()));
    }
    if kind == Kind::Gemini {
        return got.body_mut().read_to_string().ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or((0, String::new()));
    }
    // Ollama sends it bit by bit. Hanging up in between stops it.
    let (mut said, mut calls, mut last) = (String::new(), vec![], json!({}));
    for line in BufReader::new(got.body_mut().as_reader()).lines() {
        let line = line.map_err(|_| (0, String::new()))?;
        if gone.load(SeqCst) {
            return Err((0, String::new()));
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(why) = v["error"].as_str() {
            return Err((500, why.into()));
        }
        said += v["message"]["content"].as_str().unwrap_or_default();
        calls.extend(v["message"]["tool_calls"].as_array().cloned().unwrap_or_default());
        if v["done"] == true {
            last = v;
        }
    }
    if last["done"] != true {
        return Err((500, "It ended too early.".into()));
    }
    last["message"] = json!({ "role": "assistant", "content": said });
    if !calls.is_empty() {
        last["message"]["tool_calls"] = calls.into();
    }
    Ok(last)
}

fn abilities(base: &str, model: &str) -> Option<Vec<String>> {
    let mut got = agent(10).post(format!("{base}/api/show")).header("content-type", "application/json").send(json!({ "model": model }).to_string()).ok()?;
    let v: Value = serde_json::from_str(&got.body_mut().read_to_string().ok()?).ok()?;
    Some(v["capabilities"].as_array()?.iter().filter_map(|c| c.as_str().map(String::from)).collect())
}

/// The models Ollama has on this PC that can work it, the ones that can see first.
/// Ollama also lists models that really run on its own servers. Those are left out:
/// choosing Ollama means that nothing leaves this PC.
pub fn models() -> Result<Vec<String>, String> {
    models_at(OLLAMA)
}

fn models_at(base: &str) -> Result<Vec<String>, String> {
    let away = || "I can’t reach Ollama. Install it from ollama.com, or start the Ollama app.".to_string();
    let mut got = agent(10).get(format!("{base}/api/tags")).call().map_err(|_| away())?;
    let v: Value = got.body_mut().read_to_string().ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or_else(away)?;
    let mut all: Vec<(bool, String)> = vec![];
    for m in v["models"].as_array().into_iter().flatten() {
        let Some(name) = m["name"].as_str() else { continue };
        if m["remote_host"].as_str().is_some_and(|h| !h.is_empty()) || name.ends_with("cloud") {
            continue;
        }
        let can = abilities(base, name);
        if can.as_ref().is_none_or(|c| c.iter().any(|a| a == "tools")) {
            all.push((!can.is_some_and(|c| c.iter().any(|a| a == "vision")), name.into()));
        }
    }
    all.sort();
    Ok(all.into_iter().map(|m| m.1).collect())
}

impl Pilot for Online {
    /// While somebody is still talking. Gemini gets its connection: that only asks about the
    /// model, so it costs nothing. Ollama loads the model and reads the rules, which it
    /// then remembers. Nothing of theirs is sent.
    fn warm_up(&mut self, _: &Control) {
        let net = self.net.clone();
        if self.kind == Kind::Gemini {
            let (url, key) = (format!("{}/models/{}", self.base, self.model), format!("Bearer {}", self.key));
            std::thread::spawn(move || {
                if let Ok(mut got) = net.get(url).header("authorization", &key).call() {
                    // Read to the end, or the connection can't be used again.
                    let _ = got.body_mut().read_to_string();
                }
            });
        } else if self.talk.len() == 1 && self.learn().is_ok() {
            // Later on it remembers the conversation itself, and this would push that out.
            let (url, mut body) = (format!("{}/api/chat", self.base), self.body());
            body["messages"].as_array_mut().unwrap().push(json!({ "role": "user", "content": "Hi" }));
            (body["stream"], body["options"]["num_predict"]) = (false.into(), 1.into());
            std::thread::spawn(move || {
                if let Ok(mut got) = net.post(url).header("content-type", "application/json").send(body.to_string()) {
                    let _ = got.body_mut().read_to_string();
                }
            });
        }
    }

    fn fly(&mut self, request: &str, mut seen: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        if self.kind == Kind::Ollama {
            self.learn()?;
        }
        // Ollama silently forgets the beginning when it gets too long, and that's the rules.
        if self.used > if self.kind == Kind::Gemini { LONG } else { MIND * 6 / 10 } {
            self.forget();
        }
        // It got them at the start of this conversation.
        if self.talk.len() > 1 {
            seen.apps.clear();
        }
        let before = self.talk.clone();
        self.size = hands::span(&seen, self.size);
        let words = hands::words(&seen, self.size);
        let picture = seen.picture.filter(|_| self.sees != Some(false)).map(|p| p.png);
        self.talk.push(self.person(&format!("{words}\n\n{request}"), picture));
        let result = self.work(crew, ctl);
        // After a stop, it should know what it had done. After a failure, an
        // unanswered request would only confuse the next one.
        if matches!(result, Err(Halt::Failed(_))) {
            self.talk = before;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serene_core::{Act, Picture, Step};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::Receiver;

    /// A pretend service on this PC. It gives these answers and passes on what it got.
    fn pretend(answers: Vec<(u16, String)>) -> (String, Receiver<(String, Value)>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut s, _) = server.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut head, mut long) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap() <= 2 {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        long = n.trim().parse().unwrap();
                    }
                    head += &line;
                }
                let mut got = vec![0; long];
                r.read_exact(&mut got).unwrap();
                let _ = tx.send((head, serde_json::from_slice(&got).unwrap_or_default()));
                let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
        (address, rx)
    }

    fn click() -> Value {
        json!({ "steps": [{ "action": "click", "x": 20, "y": 15, "effect": "none" }] })
    }

    #[derive(Default)]
    struct Hands(Vec<Step>);

    impl Crew for Hands {
        fn act(&mut self, steps: &[Step], _: bool) -> Result<Seen, Halt> {
            self.0.extend_from_slice(steps);
            Ok(Seen { text: "Done.".into(), ok: true, ..seen() })
        }
        fn say(&mut self, _: &str) {}
    }

    fn seen() -> Seen {
        let png = tiny_skia::Pixmap::new(40, 30).unwrap().encode_png().unwrap();
        Seen { picture: Some(Picture { png, area: Default::default() }), ..Default::default() }
    }

    fn ready() -> Control {
        let ctl = Control::default();
        assert!(ctl.begin());
        ctl
    }

    fn google(message: Value) -> (u16, String) {
        (200, json!({ "choices": [{ "message": message, "finish_reason": "stop" }], "usage": { "prompt_tokens": 9 } }).to_string())
    }

    /// In pieces, the way Ollama sends it.
    fn local(message: Value) -> (u16, String) {
        (200, format!("{}\n{}\n", json!({ "message": message, "done": false }), json!({ "message": { "role": "assistant", "content": "" }, "done": true, "done_reason": "stop", "prompt_eval_count": 9 })))
    }

    #[test]
    fn gemini_works_step_by_step_and_gets_its_signature_back() {
        let signed = json!({ "role": "assistant", "tool_calls": [{ "id": "c1", "type": "function", "extra_content": { "google": { "thought_signature": "abc" } }, "function": { "name": "desktop", "arguments": click().to_string() } }] });
        let (at, got) = pretend(vec![google(signed.clone()), google(json!({ "role": "assistant", "content": "**Found** it." })), google(json!({ "content": "Added." }))]);
        let (mut ai, mut hands, ctl) = (Online::at(Kind::Gemini, at, "not-a-real-key".into(), GEMINI_MODEL.into()), Hands::default(), ready());
        assert_eq!(ai.fly("find it", seen(), &mut hands, &ctl).unwrap(), "Found it.");
        assert!(matches!(hands.0[..], [Step { act: Act::Click(_), at: Some((0.5, 0.5)), .. }]));
        assert_eq!(ai.fly("add it", seen(), &mut hands, &ctl).unwrap(), "Added.");
        let all: Vec<(String, Value)> = got.try_iter().collect();
        assert!(all[0].0.starts_with("POST /chat/completions") && all[0].0.contains("Bearer not-a-real-key"));
        assert!(!all[0].1["tools"].to_string().contains("additionalProperties"));
        let second = all[1].1["messages"].as_array().unwrap();
        assert_eq!(second[2], signed, "unchanged, with its signature");
        assert_eq!((second[3]["role"].as_str(), second[3]["tool_call_id"].as_str()), (Some("tool"), Some("c1")));
        assert_eq!(second[4]["content"][0]["type"], "image_url");
        // The second request comes after everything from the first.
        assert_eq!(all[2].1["messages"].as_array().unwrap()[..5], second[..5]);
    }

    #[test]
    fn ollama_works_on_this_pc() {
        let call = json!({ "role": "assistant", "content": "", "tool_calls": [{ "function": { "name": "desktop", "arguments": click() } }] });
        // The second time it writes the call down instead of making it.
        let text = json!({ "role": "assistant", "content": format!("```json\n{}\n```", json!({ "name": "desktop", "arguments": { "steps": [{ "action": "click", "x": 30, "y": 15, "effect": "none" }] } })) });
        let can = (200, json!({ "capabilities": ["completion", "tools", "thinking"] }).to_string());
        let (at, got) = pretend(vec![can, local(call), local(text), local(json!({ "content": "It is open." }))]);
        // Not the same place, or it would count as the same step.
        let (mut ai, mut hands) = (Online::at(Kind::Ollama, at, String::new(), "small".into()), Hands::default());
        assert_eq!(ai.fly("find it", seen(), &mut hands, &ready()).unwrap(), "It is open.");
        assert_eq!(hands.0.len(), 2);
        let all: Vec<(String, Value)> = got.try_iter().collect();
        assert_eq!((all[1].1["options"]["num_ctx"].as_i64(), all[1].1["think"].as_bool()), (Some(MIND), Some(true)));
        let last = all[3].1["messages"].as_array().unwrap();
        assert_eq!((last.len(), last[3]["tool_name"].as_str()), (6, Some("desktop")));
        // This one can't see, so it never gets a picture.
        assert!(!all[3].1.to_string().contains("\"images\"") && last[3]["content"].as_str().unwrap().contains("never use look"));
    }

    #[test]
    fn says_what_is_wrong_and_recovers() {
        let error = |t: &str| json!({ "error": { "message": t } }).to_string();
        let (at, got) = pretend(vec![(400, error("API key not valid")), (429, error("quota")), google(json!({ "content": "Hi." }))]);
        let (mut ai, ctl) = (Online::at(Kind::Gemini, at, "x".into(), GEMINI_MODEL.into()), ready());
        for want in ["API key", "limit"] {
            let Err(Halt::Failed(why)) = ai.fly("find it", seen(), &mut Hands::default(), &ctl) else { panic!() };
            assert!(why.contains(want), "{why}");
        }
        ai.fly("hello", seen(), &mut Hands::default(), &ctl).unwrap();
        assert_eq!(got.try_iter().last().unwrap().1["messages"].as_array().unwrap().len(), 2);
        // Without tools, a model can't do anything here.
        let (at, _got) = pretend(vec![(200, json!({ "capabilities": ["completion"] }).to_string())]);
        let Err(Halt::Failed(why)) = Online::at(Kind::Ollama, at, String::new(), "tiny".into()).fly("hi", seen(), &mut Hands::default(), &ctl) else { panic!() };
        assert!(why.contains("can’t use tools"), "{why}");
    }

    #[test]
    fn a_small_model_is_told_once_and_doesnt_go_round_in_circles() {
        let can = || (200, json!({ "capabilities": ["tools"] }).to_string());
        let call = |input: Value| local(json!({ "content": "", "tool_calls": [{ "function": { "name": "desktop", "arguments": input } }] }));
        // It says OK without doing anything, and then does it.
        let (at, _got) = pretend(vec![can(), local(json!({ "content": "OK" })), call(click()), call(click())]);
        let mut hands = Hands::default();
        assert_eq!(Online::at(Kind::Ollama, at, String::new(), "s".into()).fly("click it", seen(), &mut hands, &ready()).unwrap(), "");
        assert_eq!(hands.0.len(), 1, "and not a second time");
        // The same mistake three times is enough.
        let bad = json!({ "steps": [{ "action": "open", "effect": "none" }] });
        let (at, got) = pretend(vec![can(), call(bad.clone()), call(bad.clone()), call(bad)]);
        assert!(matches!(Online::at(Kind::Ollama, at, String::new(), "s".into()).fly("open it", seen(), &mut Hands::default(), &ready()), Err(Halt::Failed(_))));
        assert!(got.try_iter().last().unwrap().1.to_string().contains("Notepad"), "with an example");
    }

    #[test]
    fn lists_only_models_that_run_here_and_can_work_the_pc() {
        let tags = json!({ "models": [{ "name": "words:4b" }, { "name": "big:cloud", "remote_host": "https://ollama.com" }, { "name": "plain:1b" }, { "name": "eyes:4b" }] }).to_string();
        let can = |c: &[&str]| (200, json!({ "capabilities": c }).to_string());
        let (at, _got) = pretend(vec![(200, tags), can(&["tools"]), can(&["completion"]), can(&["tools", "vision"])]);
        assert_eq!(models_at(&at).unwrap(), ["eyes:4b", "words:4b"]);
    }

    #[test]
    fn gemini_keeps_one_connection() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", server.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // Only one caller is ever let in, so a second connection would hang.
            let (mut s, _) = server.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            for _ in 0..3 {
                let (mut first, mut long) = (String::new(), 0);
                r.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap() <= 2 {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        long = n.trim().parse().unwrap();
                    }
                }
                r.read_exact(&mut vec![0; long]).unwrap();
                let body = google(json!({ "content": "Hi." })).1;
                write!(s, "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}", body.len()).unwrap();
                tx.send(first).unwrap();
            }
        });
        let (mut ai, ctl) = (Online::at(Kind::Gemini, at, "x".into(), GEMINI_MODEL.into()), ready());
        ai.warm_up(&ctl);
        let first = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        for _ in 0..2 {
            assert_eq!(ai.fly("hello", seen(), &mut Hands::default(), &ctl).unwrap(), "Hi.");
        }
        assert!(first.starts_with("GET /models/") && rx.try_iter().all(|l| l.starts_with("POST")));
    }

    #[test]
    fn stop_works_while_it_thinks() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", server.local_addr().unwrap());
        let (mut ai, ctl) = (Online::at(Kind::Gemini, at, "x".into(), GEMINI_MODEL.into()), Arc::new(ready()));
        let c = ctl.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            c.stop();
        });
        let began = std::time::Instant::now();
        assert_eq!(ai.fly("find it", seen(), &mut Hands::default(), &ctl), Err(Halt::Stopped));
        assert!(began.elapsed() < Duration::from_secs(2));
    }
}
