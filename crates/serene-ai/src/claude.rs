//! Claude, through Anthropic's own library. It needs an API key, because
//! Anthropic doesn't let other apps use a claude.ai login.
use crate::hands;
use anthropic::types::beta::messages::*;
use anthropic::{ApiErrorKind, CallError, Client, ClientBuilder};
use serene_core::{Control, Crew, Halt, Pilot, Seen};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

const MODEL: &str = "claude-opus-5-5";
/// Past this, a new conversation is faster and costs less.
const LONG: i64 = 150_000;

pub struct Claude {
    client: Client,
    /// Everything so far. It only ever grows, so most of it is read from cache.
    talk: MessageCreateParams,
    used: i64,
    size: (f32, f32),
    /// Kept, because the open connection to Anthropic lives in it. A new one for
    /// every step would cost a fifth of a second each time.
    run: Runtime,
    /// When that connection was last used.
    open: Option<Instant>,
}

fn failed(s: &str) -> Halt {
    Halt::Failed(s.into())
}

fn fresh() -> MessageCreateParams {
    let schema = BetaToolInputSchema::try_from(hands::schema()).expect("the tool is a fixed, valid object");
    let tool = BetaTool::new(hands::TOOL, schema).description(hands::describe());
    MessageCreateParams::new(MODEL, Vec::<BetaMessageParam>::new(), 16000)
        .system(hands::RULES)
        .add_tool(tool)
        .tool_choice(BetaToolChoiceAuto::new().disable_parallel_tool_use(true))
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
        .cache_control(BetaCacheControl::ephemeral())
        // If a safety check declines something harmless, another model answers.
        .add_beta("server-side-fallback-2026-07-01")
        .fallbacks(BetaFallbacksParam::Default)
}

fn image(png: Vec<u8>) -> BetaImageBlockParam {
    let kind = if hands::mime(&png) == "image/jpeg" { BetaBase64ImageSourceMediaType::Jpeg } else { BetaBase64ImageSourceMediaType::Png };
    BetaImageBlockParam::from_bytes(png, kind)
}

fn explain(e: &CallError) -> Halt {
    match e {
        CallError::Api(e) => match e.kind() {
            ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => failed("Anthropic didn’t accept the API key. Add it again in the settings."),
            ApiErrorKind::PaymentRequired => failed("Your Anthropic account has no credit left."),
            ApiErrorKind::BadRequest if e.to_string().contains("credit balance") => failed("Your Anthropic account has no credit left."),
            ApiErrorKind::RateLimit => failed("Claude is getting too many requests. Wait a minute and try again."),
            ApiErrorKind::Overloaded | ApiErrorKind::ServiceUnavailable => failed("Claude is busy right now. Try again in a moment."),
            _ => failed("Claude had a problem. Try again in a moment."),
        },
        CallError::Request(_) => failed("Claude needs your Anthropic API key. Add it in the settings."),
        CallError::Timeout(_) => failed("Claude is taking too long. Try again in a moment."),
        CallError::Connection(_) => failed("I can’t reach Claude. Check your internet."),
        _ => failed("Claude had a problem. Try again in a moment."),
    }
}

impl Claude {
    /// With no key of its own, it uses a sign-in to the Claude Console that's on this PC.
    pub fn new(key: Option<String>) -> Result<Self, Halt> {
        let client = match key {
            Some(k) => Client::builder().api_key(k),
            None => ClientBuilder::from_env(),
        };
        Self::with(client)
    }

    fn with(client: ClientBuilder) -> Result<Self, Halt> {
        let client = client.timeout(Duration::from_secs(90)).build().map_err(|_| failed("That API key doesn’t look right. Add it again in the settings."))?;
        let run = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| failed("Windows couldn’t start the connection."))?;
        Ok(Claude { client, talk: fresh(), used: 0, size: (1.0, 1.0), run, open: None })
    }

    /// Asks, and gives up at once when somebody presses Stop.
    fn ask(&self, ctl: &Control) -> Result<BetaMessage, Halt> {
        self.run.block_on(async {
            let messages = self.client.beta().messages();
            let mut call = std::pin::pin!(async { messages.create(&self.talk).await });
            loop {
                tokio::select! {
                    got = &mut call => return got.map_err(|e| explain(&e)),
                    _ = tokio::time::sleep(Duration::from_millis(40)) => ctl.wait(Duration::ZERO)?,
                }
            }
        })
    }

    fn add(&mut self, m: impl Into<BetaMessageParam>) {
        let talk = std::mem::replace(&mut self.talk, MessageCreateParams::new(MODEL, Vec::<BetaMessageParam>::new(), 1));
        self.talk = talk.add_message(m);
    }

    fn work(&mut self, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        loop {
            let mut reply = self.ask(ctl)?;
            self.open = Some(Instant::now());
            self.used = reply.usage.input_tokens + reply.usage.cache_read_input_tokens.unwrap_or(0) + reply.usage.cache_creation_input_tokens.unwrap_or(0);
            // What came before a switch of model belongs to the one that declined.
            if let Some(i) = reply.content.iter().rposition(|b| b.kind() == "fallback") {
                reply.content.drain(..i);
            }
            reply.content.retain(|b| !matches!(b, BetaContentBlock::Text(t) if t.text.is_empty()));
            let said = reply.text();
            match &reply.stop_reason {
                Some(BetaStopReason::ToolUse) => {}
                Some(BetaStopReason::EndTurn) => {
                    self.add(reply);
                    return Ok(hands::tidy(&said));
                }
                Some(BetaStopReason::Refusal) => return Err(failed("Claude won’t help with that one.")),
                _ => return Err(failed("Claude’s answer was cut off. Try asking for less at once.")),
            }
            let now = hands::tidy(&said);
            if !now.is_empty() {
                crew.say(&now);
            }
            let calls: Vec<BetaToolUseBlock> = reply.tool_uses().cloned().collect();
            self.add(reply);
            let (mut results, mut stopped, mut early) = (vec![], None, None);
            for call in &calls {
                // Every call needs an answer, even after a stop.
                if stopped.is_some() || !results.is_empty() {
                    results.push(call.error_result("Not done. Send one call at a time.").into());
                    continue;
                }
                let input = call.parse_input::<serde_json::Value>().map_err(|_| "That wasn’t valid.".to_string());
                let read = input.and_then(|v| hands::read(&v, self.size).map(|s| (hands::answer(&v, &s), s)));
                results.push(match read {
                    Err(why) => call.error_result(format!("Nothing was done. {why}")).into(),
                    Ok((answer, steps)) => match crew.act(&steps, answer.is_some()) {
                        Ok(seen) if seen.ok && answer.is_some() => {
                            early = answer;
                            call.result("Done. The request is finished.").into()
                        }
                        Ok(seen) => call.result(self.shown(seen)).into(),
                        Err(why) => {
                            stopped = Some(why);
                            call.error_result("The person stopped this. It was not done.").into()
                        }
                    },
                });
            }
            self.add(BetaMessageParam::user(results as Vec<BetaContentBlockParam>));
            if let Some(why) = stopped {
                return Err(why);
            }
            if let Some(a) = early {
                return Ok(a);
            }
        }
    }

    fn shown(&mut self, seen: Seen) -> BetaToolResultBlockParamContent {
        self.size = hands::span(&seen, self.size);
        let mut items = vec![BetaToolResultBlockParamContentItem::Text(BetaTextBlockParam::new(hands::words(&seen, self.size)))];
        if let Some(p) = seen.picture {
            items.push(BetaToolResultBlockParamContentItem::Image(image(p.png)));
        }
        BetaToolResultBlockParamContent::Blocks(items)
    }
}

impl Pilot for Claude {
    /// Opens the connection while somebody is still talking. This only asks
    /// about the model, so it costs nothing and sends nothing of theirs.
    fn warm_up(&mut self, _: &Control) {
        if self.open.is_some_and(|t| t.elapsed() < Duration::from_secs(50)) {
            return;
        }
        let models = self.client.models();
        let asked = self.run.block_on(async { tokio::time::timeout(Duration::from_secs(4), async { models.retrieve(MODEL).await }).await });
        self.open = matches!(asked, Ok(Ok(_))).then(Instant::now);
    }

    fn fly(&mut self, request: &str, mut seen: Seen, crew: &mut dyn Crew, ctl: &Control) -> Result<String, Halt> {
        if self.used > LONG {
            (self.talk, self.used) = (fresh(), 0);
        }
        // It got them at the start of this conversation.
        if self.used > 0 {
            seen.apps.clear();
        }
        let before = self.talk.clone();
        let mut parts: Vec<BetaContentBlockParam> = vec![];
        self.size = hands::span(&seen, self.size);
        let words = hands::words(&seen, self.size);
        if let Some(p) = seen.picture {
            parts.push(image(p.png).into());
        }
        parts.push(BetaContentBlockParam::text(words));
        parts.push(BetaContentBlockParam::text(request));
        self.add(BetaMessageParam::user(parts));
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
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::Arc;

    /// A pretend Claude on this PC. It gives these answers and passes on what it got.
    fn pretend(answers: Vec<(u16, Value)>) -> (Claude, Receiver<Value>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut s, _) = server.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut line, mut long) = (String::new(), 0);
                while r.read_line(&mut line).unwrap() > 2 {
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        long = n.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let mut got = vec![0; long];
                r.read_exact(&mut got).unwrap();
                let _ = tx.send(serde_json::from_slice(&got).unwrap());
                let body = body.to_string();
                let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
        let client = Client::builder().api_key("not-a-real-key").base_url(address).max_retries(0).no_proxy();
        (Claude::with(client).unwrap(), rx)
    }

    fn reply(stop: &str, content: Value) -> (u16, Value) {
        (200, json!({ "id": "m", "type": "message", "role": "assistant", "model": MODEL, "content": content, "stop_reason": stop, "stop_sequence": null, "usage": { "input_tokens": 9, "output_tokens": 9 } }))
    }

    fn click() -> (u16, Value) {
        reply("tool_use", json!([{ "type": "tool_use", "id": "c1", "name": "desktop", "input": { "steps": [{ "action": "click", "x": 20, "y": 15, "effect": "none" }] } }]))
    }

    fn says(t: &str) -> (u16, Value) {
        reply("end_turn", json!([{ "type": "text", "text": t }]))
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
            Ok(Seen { text: "Done.".into(), ok: true, ..seen() })
        }
        fn say(&mut self, _: &str) {}
    }

    fn seen() -> Seen {
        let png = tiny_skia::Pixmap::new(40, 30).unwrap().encode_png().unwrap();
        Seen { picture: Some(Picture { png, area: Default::default() }), ..Default::default() }
    }

    #[test]
    fn works_step_by_step_and_remembers() {
        let (mut ai, got) = pretend(vec![click(), says("**Found** it."), says("Added.")]);
        let (mut hands, ctl) = (Hands::default(), Control::default());
        assert!(ctl.begin());
        assert_eq!(ai.fly("find it", seen(), &mut hands, &ctl).unwrap(), "Found it.");
        assert!(matches!(hands.done[..], [Step { act: Act::Click(_), at: Some((0.5, 0.5)), .. }]));
        assert_eq!(ai.fly("add it", seen(), &mut hands, &ctl).unwrap(), "Added.");
        let all: Vec<Value> = got.try_iter().collect();
        assert_eq!((all[0]["model"].as_str(), all[0]["output_config"]["effort"].as_str()), (Some(MODEL), Some("low")));
        assert_eq!(all[0]["messages"][0]["content"][0]["type"], "image");
        assert_eq!(all[1]["messages"][2]["content"][0]["content"][1]["type"], "image");
        // The second request comes after everything from the first.
        let last = all[2]["messages"].as_array().unwrap();
        assert_eq!((last.len(), last[4]["content"][2]["text"].as_str()), (5, Some("add it")));
        assert_eq!(last[..3], all[1]["messages"].as_array().unwrap()[..]);
    }

    #[test]
    fn keeps_one_connection() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // Only one caller is ever let in, so a second connection would hang.
            let (mut s, _) = server.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            for n in 0..3 {
                let (mut first, mut line, mut long) = (String::new(), String::new(), 0);
                r.read_line(&mut first).unwrap();
                while r.read_line(&mut line).unwrap() > 2 {
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        long = n.trim().parse().unwrap();
                    }
                    line.clear();
                }
                r.read_exact(&mut vec![0; long]).unwrap();
                tx.send(first).unwrap();
                let body = if n == 0 { json!({ "id": MODEL, "type": "model", "display_name": "Claude", "created_at": "2026-01-01T00:00:00Z" }) } else { says("Hi.").1 }.to_string();
                write!(s, "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let client = Client::builder().api_key("not-a-real-key").base_url(address).max_retries(0).no_proxy();
        let (mut ai, ctl) = (Claude::with(client).unwrap(), Control::default());
        assert!(ctl.begin());
        ai.warm_up(&ctl);
        for _ in 0..2 {
            assert_eq!(ai.fly("hello", seen(), &mut Hands::default(), &ctl).unwrap(), "Hi.");
        }
        let all: Vec<String> = rx.try_iter().collect();
        assert!(all[0].starts_with("GET /v1/models/") && all[1..].iter().all(|l| l.starts_with("POST /v1/messages")), "{all:?}");
    }

    #[test]
    fn stopping_leaves_no_open_call() {
        let (mut ai, got) = pretend(vec![click(), says("Okay.")]);
        let ctl = Arc::new(Control::default());
        assert!(ctl.begin());
        assert_eq!(ai.fly("find it", seen(), &mut Hands { stop: Some(ctl.clone()), ..Default::default() }, &ctl), Err(Halt::Stopped));
        ctl.end();
        assert!(ctl.begin());
        ai.fly("the other", seen(), &mut Hands::default(), &ctl).unwrap();
        let last = got.try_iter().last().unwrap();
        assert_eq!(last["messages"][2]["content"][0]["is_error"], true);
    }

    #[test]
    fn stop_works_while_it_thinks() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::builder().api_key("x").base_url(format!("http://{}", server.local_addr().unwrap())).no_proxy();
        let (mut ai, ctl) = (Claude::with(client).unwrap(), Arc::new(Control::default()));
        assert!(ctl.begin());
        let c = ctl.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            c.stop();
        });
        let began = std::time::Instant::now();
        assert_eq!(ai.fly("find it", seen(), &mut Hands::default(), &ctl), Err(Halt::Stopped));
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn says_what_is_wrong_and_recovers() {
        let error = |kind: &str| json!({ "type": "error", "error": { "type": kind, "message": "no" } });
        let (mut ai, got) = pretend(vec![(401, error("authentication_error")), (429, error("rate_limit_error")), says("Hi.")]);
        let ctl = Control::default();
        assert!(ctl.begin());
        for want in ["API key", "Wait a minute"] {
            let Err(Halt::Failed(why)) = ai.fly("find it", seen(), &mut Hands::default(), &ctl) else { panic!() };
            assert!(why.contains(want), "{why}");
        }
        ai.fly("hello", seen(), &mut Hands::default(), &ctl).unwrap();
        assert_eq!(got.try_iter().last().unwrap()["messages"].as_array().unwrap().len(), 1);
    }
}
