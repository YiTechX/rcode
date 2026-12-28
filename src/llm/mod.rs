//! Model providers. Three wire formats, one per file, all end up as one [`Turn`].
//!
//! Plain HTTP is used instead of vendor SDKs because the address is up to the user.
mod chat;
mod messages;
mod models;
mod pace;
mod refusal;
mod responses;

pub use models::models;
pub use refusal::forget;

use crate::config::{Kind, Provider};
use crate::lang::pick;
use crate::msg;
use crate::session::{Call, Msg, UserMsg};
use anyhow::{anyhow, bail, Result};
use futures_util::StreamExt;
use refusal::{Complaint, Lesson};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// One complete answer of the model.
#[derive(Default, Debug)]
pub struct Turn {
    pub text: String,
    pub think: String,
    pub calls: Vec<Call>,
    /// See [`AssistantMsg::raw`](crate::session::AssistantMsg::raw).
    pub raw: Option<Value>,
    pub input: u64,
    pub output: u64,
    /// Part of `input` that came from the provider's prompt cache.
    pub cached: u64,
    pub stop: String,
    /// The provider would not take its earlier thoughts back, because what came before them has changed.
    pub forget: bool,
}

/// Pieces reported while the answer streams in.
pub enum Delta<'a> {
    Text(&'a str),
    Think(&'a str),
    /// Name of a tool that is being called.
    Tool(&'a str),
    /// Part of its arguments. For a new file these take most of the time.
    Args(&'a str),
    /// The answer so far is void. The service is asked again in this many seconds; with 0, right now.
    /// `full` means that a limit of requests was reached.
    Wait {
        seconds: u64,
        full: bool,
        /// What went wrong.
        why: &'a str,
    },
}
pub type OnDelta<'a> = &'a mut (dyn FnMut(Delta) + Send);

pub struct Request<'a> {
    pub provider: &'a Provider,
    pub model: &'a str,
    pub effort: &'a str,
    pub max_tokens: u64,
    pub system: &'a str,
    pub messages: &'a [Msg],
    pub tools: &'a [Value],
    /// How many seconds a busy service may keep us waiting. With 0 it is asked only once.
    pub patience: u64,
}

impl<'a> Request<'a> {
    /// How hard the model should think; empty leaves it to the service. Some of OpenAI's models do not
    /// think at all unless told to, and then stop halfway or report work they have not done.
    fn effort(&self) -> &'a str {
        let silent = ["gpt-5.1", "gpt-5.2", "gpt-5.4"].iter().any(|m| self.model.contains(m));
        if self.effort.is_empty() && silent && !self.tools.is_empty() {
            return "medium";
        }
        self.effort
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("rcode/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        // Some providers stay silent until a long file is completely written.
        .read_timeout(Duration::from_secs(900))
        .tcp_keepalive(Duration::from_secs(30))
        .build()
        .expect("http client")
}

fn auth(p: &Provider, mut r: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    if p.kind == Kind::Anthropic {
        r = r.header("anthropic-version", "2023-06-01");
    }
    let key = p.api_key.trim();
    match (p.kind, key.is_empty()) {
        (_, true) => r,
        (Kind::Openai, _) => r.bearer_auth(key),
        (Kind::Anthropic, _) => r.header("x-api-key", key),
    }
}

fn network(e: reqwest::Error) -> anyhow::Error {
    if e.is_timeout() {
        return anyhow!(msg!("Hizmet zamanında yanıt vermedi", "The service did not answer in time"));
    }
    if e.is_connect() {
        return anyhow!(msg!(
            "Hizmete bağlanılamadı. Adresi ve internet bağlantını kontrol et.",
            "Could not connect to the service. Check the address and your internet connection."
        ));
    }
    anyhow!("{}: {}", pick("Ağ hatası", "Network error"), e.without_url())
}

// ---------- wire formats ----------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Wire {
    /// OpenAI's Chat Completions, which nearly everyone else speaks too.
    Chat,
    /// OpenAI's Responses. Its newer models take tools only here.
    Responses,
    /// Anthropic's Messages.
    Messages,
}

impl Wire {
    fn of(p: &Provider, model: &str) -> Wire {
        match p.kind {
            Kind::Anthropic => Wire::Messages,
            Kind::Openai if p.host() == "api.openai.com" => Wire::Responses,
            Kind::Openai if refusal::knows(p, model, Lesson::Responses) => Wire::Responses,
            Kind::Openai => Wire::Chat,
        }
    }

    fn path(self) -> &'static str {
        match self {
            Wire::Chat => "chat/completions",
            Wire::Responses => "responses",
            Wire::Messages => "messages",
        }
    }

    fn body(self, rq: &Request) -> Value {
        match self {
            Wire::Chat => chat::body(rq),
            Wire::Responses => responses::body(rq),
            Wire::Messages => messages::body(rq),
        }
    }

    /// Takes in one event. Returns true when it was the last one.
    fn event(self, t: &mut Turn, parts: &mut Vec<Value>, v: &Value, on: OnDelta<'_>) -> Result<bool> {
        match self {
            Wire::Chat => chat::event(t, v, on).map(|()| false),
            Wire::Responses => responses::event(t, parts, v, on),
            Wire::Messages => messages::event(t, parts, v, on),
        }
    }
}

// ---------- streaming ----------

/// Sends the request and collects the streamed answer. Asks again, in another way if the service does
/// not take the first one, unless there are words on screen by then: those are worth more than a try.
pub async fn stream(
    http: &reqwest::Client,
    rq: &Request<'_>,
    cancel: &CancellationToken,
    on: OnDelta<'_>,
) -> Result<Turn> {
    let queue = pace::queue(rq);
    let (mut wire, mut body) = begin(rq);
    let (mut tries, mut forget, mut back) = (0, false, false);
    loop {
        pace::turn(&queue, rq.patience, cancel, on).await?;
        let (mut words, mut call) = (false, false);
        let mut hear = |d: Delta| {
            words |= matches!(d, Delta::Text(t) if !t.trim().is_empty());
            call |= matches!(d, Delta::Tool(_));
            on(d);
        };
        let err = match ask(http, rq, wire, &body, cancel, &mut hear).await {
            Ok(t) if t.stop == "refusal" => {
                bail!(msg!(
                    "Model bu isteği yanıtlamayı reddetti",
                    "The model declined to answer this request"
                ))
            }
            Ok(t) => return Ok(Turn { forget, ..t }),
            Err(e) => e,
        };
        // Half a call is of no use to anyone.
        if cancel.is_cancelled() || (words && !call) {
            return Err(err);
        }
        // Without a complaint it was the connection.
        let said = err.downcast_ref::<Complaint>();
        let missing = wire == Wire::Responses && said.is_some_and(|c| matches!(c.status, 404 | 405));
        if missing && !back && refusal::take_back(rq.provider, rq.model) {
            back = true;
            (wire, body) = begin(rq);
            continue;
        }
        match said.and_then(|c| refusal::learn(rq.provider, rq.model, c, &mut body)) {
            Some(Lesson::Responses) => {
                (wire, body) = begin(rq);
                continue;
            }
            Some(l) => {
                forget |= l == Lesson::Forget;
                continue;
            }
            None => {}
        }
        tries += 1;
        let asked = said.and_then(|c| c.asked);
        let wait = asked.unwrap_or(1 << tries).max(1);
        let passes = said.is_none_or(Complaint::passes);
        let again = passes && wait <= rq.patience && tries <= if asked.is_some() { 6 } else { 3 };
        // What the service asks for holds for everyone, also if we give up here.
        if again || (passes && asked.is_some()) {
            pace::hold(&queue, wait, said.is_some_and(|c| c.status == 429), err.to_string());
        }
        if !again {
            return Err(err);
        }
    }
}

/// The request as this service and model take it, as far as we know.
fn begin(rq: &Request) -> (Wire, Value) {
    let wire = Wire::of(rq.provider, rq.model);
    let mut body = wire.body(rq);
    refusal::prepare(rq.provider, rq.model, &mut body);
    (wire, body)
}

/// Sends the request once.
async fn ask(
    http: &reqwest::Client,
    rq: &Request<'_>,
    wire: Wire,
    body: &Value,
    cancel: &CancellationToken,
    on: OnDelta<'_>,
) -> Result<Turn> {
    let sent = auth(rq.provider, http.post(rq.provider.url(wire.path()))).json(body).send();
    let r = tokio::select! { r = sent => r.map_err(network)?, _ = cancel.cancelled() => bail!("stopped") };
    let status = r.status();
    if status.is_success() {
        return read(wire, r, cancel, on).await;
    }
    let asked = r.headers().get("retry-after").and_then(|h| h.to_str().ok()?.parse().ok());
    Err(Complaint::new(status.as_u16(), r.text().await.unwrap_or_default(), asked).into())
}

async fn read(
    wire: Wire,
    resp: reqwest::Response,
    cancel: &CancellationToken,
    on: OnDelta<'_>,
) -> Result<Turn> {
    let mut t = Turn::default();
    // What the answer is made of, for the formats that want it back in one piece.
    let mut parts: Vec<Value> = vec![];
    // Some compatible servers ignore `stream` and answer with plain JSON.
    let kind = resp.headers().get("content-type").and_then(|h| h.to_str().ok()).unwrap_or("");
    if kind.contains("application/json") && wire != Wire::Messages {
        let v: Value = resp.json().await.map_err(network)?;
        for e in if wire == Wire::Chat { chat::whole(v) } else { responses::whole(v) } {
            wire.event(&mut t, &mut parts, &e, on)?;
        }
        return finish(wire, t, parts);
    }
    let mut buf: Vec<u8> = vec![];
    let mut bytes = resp.bytes_stream();
    let mut done = false;
    'read: while !done {
        let chunk = tokio::select! { c = bytes.next() => c, _ = cancel.cancelled() => bail!("stopped") };
        let Some(chunk) = chunk else { break };
        buf.extend_from_slice(&chunk.map_err(network)?);
        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else { continue };
            if data == "[DONE]" {
                break 'read;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            done |= wire.event(&mut t, &mut parts, &v, on)?;
        }
    }
    if !done && wire != Wire::Chat {
        bail!(msg!("Yanıt yarıda kesildi", "The answer was cut off"));
    }
    finish(wire, t, parts)
}

/// Sends a short request with one tool, and returns as soon as the model starts to answer.
pub async fn knock(http: &reqwest::Client, provider: &Provider, model: &str) -> Result<()> {
    let text = "Reply with the word OK.".to_string();
    let messages = [Msg::User(UserMsg { text, ..Default::default() })];
    let tool = json!({"name": "noop", "description": "Does nothing. Do not call it.",
        "parameters": {"type": "object", "properties": {}}});
    let rq = Request {
        provider,
        model,
        effort: "",
        max_tokens: 1_000,
        system: "You are a test. Answer with one word.",
        messages: &messages,
        tools: &[tool],
        patience: 0,
    };
    let enough = CancellationToken::new();
    let mut on = |d: Delta| match d {
        Delta::Wait { .. } => {}
        _ => enough.cancel(),
    };
    match stream(http, &rq, &enough, &mut on).await {
        Err(_) if enough.is_cancelled() => Ok(()),
        r => r.map(|_| ()),
    }
}

fn finish(wire: Wire, mut t: Turn, parts: Vec<Value>) -> Result<Turn> {
    match wire {
        Wire::Chat => {}
        Wire::Responses => t.raw = Some(json!({ "items": parts })),
        Wire::Messages => t.raw = Some(messages::finish(&mut t, parts)),
    }
    t.calls.retain(|c| !c.name.is_empty());
    for c in &mut t.calls {
        if c.id.is_empty() {
            c.id = format!("call_{}", uuid::Uuid::new_v4().simple());
        }
        if c.args.trim().is_empty() {
            c.args = "{}".into();
        }
    }
    if t.text.is_empty() && t.calls.is_empty() && t.stop != "refusal" {
        bail!(msg!(
            "Model boş yanıt döndürdü. Tekrar dene veya başka bir model seç.",
            "The model returned an empty answer. Try again or choose another model."
        ));
    }
    Ok(t)
}

/// Tool arguments as an object, whatever the model wrote.
fn object(s: &str) -> Value {
    serde_json::from_str(s).ok().filter(Value::is_object).unwrap_or(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModelInfo;
    use crate::session::{AssistantMsg, ToolMsg};

    #[test]
    fn images_follow_only_vision_models() {
        let image = || "data:image/png;base64,QQ==".to_string();
        let messages = [
            Msg::User(UserMsg { text: "a".into(), images: vec![image()], ..Default::default() }),
            Msg::Assistant(AssistantMsg {
                calls: vec![Call { id: "1".into(), name: "x".into(), args: "{broken".into() }],
                ..Default::default()
            }),
            Msg::Tool(ToolMsg { call: "1".into(), image: Some(image()), ..Default::default() }),
        ];
        let mut p = Provider { vision: true, ..Default::default() };
        let body = |p: &Provider, w: Wire| {
            w.body(&Request {
                provider: p,
                model: "m",
                effort: "",
                max_tokens: 1,
                system: "s",
                messages: &messages,
                tools: &[],
                patience: 0,
            })
        };
        let v = body(&p, Wire::Chat);
        assert_eq!(v["messages"].as_array().unwrap().len(), 5);
        assert_eq!(v["messages"][2]["tool_calls"][0]["function"]["arguments"], "{}");
        let v = body(&p, Wire::Messages);
        assert_eq!(v["messages"][0]["content"][0]["source"]["data"], "QQ==");
        let v = body(&p, Wire::Responses);
        assert_eq!(v["input"][0]["content"][1]["image_url"], image());
        assert_eq!(v["input"][1]["arguments"], "{}");
        assert_eq!(v["input"][2]["output"][1]["image_url"], image());
        p.info.insert("m".into(), ModelInfo { vision: Some(false), ..Default::default() });
        for w in [Wire::Chat, Wire::Messages, Wire::Responses] {
            assert!(!body(&p, w).to_string().contains("QQ=="), "{w:?}");
        }
    }

    #[test]
    fn openai_itself_gets_the_newer_format() {
        let at = |url: &str, kind| {
            Wire::of(&Provider { base_url: url.into(), kind, ..Default::default() }, "m").path()
        };
        assert_eq!(at("https://api.openai.com/v1", Kind::Openai), "responses");
        assert_eq!(at("https://api.openai.com.example.com/v1", Kind::Openai), "chat/completions");
        assert_eq!(at("https://api.anthropic.com/v1", Kind::Anthropic), "messages");
    }
}
