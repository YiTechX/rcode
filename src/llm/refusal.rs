//! What a server refuses, and what follows from it: another try without the part it does not know,
//! or a message that says in plain words what is wrong.
use crate::config::Provider;
use crate::lang::pick;
use serde_json::{json, Value};
use std::sync::Mutex;

/// Parts of a request that not every server or model knows: the word its complaint contains, and the
/// field. They make streaming nicer, or return what the server itself sent.
const EXTRAS: &[(&str, &str)] = &[
    ("stream_options", "stream_options"),
    ("tool_stream", "tool_stream"),
    ("eager_input_streaming", "eager_input_streaming"),
    ("reasoning_details", "reasoning_details"),
    ("reasoning_content", "reasoning_content"),
    ("extra_content", "extra_content"),
    ("reasoning_effort", "reasoning_effort"),
    // OpenAI shows summaries only to organisations it has verified.
    ("reasoning summar", "reasoning.summary"),
    ("reasoning.summary", "reasoning.summary"),
    ("reasoning", "reasoning"),
    ("thinking", "thinking"),
    ("effort", "output_config"),
];

/// Words for pictures in complaints.
const PICTURES: &[&str] = &["image", "attachment", "vision", "multimodal", "multi-modal"];

/// What the service said instead of an answer. Some refuse the request, others begin an answer and
/// complain in there.
#[derive(Debug)]
pub struct Complaint {
    pub status: u16,
    pub text: String,
    /// How many seconds it wants to be left alone.
    pub asked: Option<u64>,
}

impl Complaint {
    pub fn new(status: u16, text: String, asked: Option<u64>) -> Complaint {
        let asked = asked.or_else(|| wait(&text));
        Complaint { status, text, asked }
    }

    /// Whether the trouble may pass by itself.
    pub fn passes(&self) -> bool {
        let low = self.text.to_lowercase();
        // Relays use 424 when the service behind them is down.
        matches!(self.status, 408 | 424 | 425 | 429 | 500..)
            && !not_free(&low)
            && !NO_CREDIT.iter().any(|w| low.contains(w))
    }
}

impl std::fmt::Display for Complaint {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&explain(self.status, &self.text))
    }
}
impl std::error::Error for Complaint {}

/// A complaint from inside an answer.
pub fn provider_error(e: &Value) -> anyhow::Error {
    let kind = e["type"].as_str().or(e["code"].as_str()).unwrap_or("");
    let status = match e["code"].as_u64() {
        Some(n @ 400..=599) => n as u16,
        _ if kind.contains("rate_limit") => 429,
        _ if kind.contains("invalid") => 400,
        _ => 500,
    };
    Complaint::new(status, json!({ "error": e }).to_string(), None).into()
}

/// How hard a model can think, from not at all to most, and where the wire formats say so.
const EFFORTS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const EFFORT_AT: &[&str] = &["/reasoning_effort", "/reasoning/effort", "/output_config/effort"];

/// What a refused request has taught us about a model on a server.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lesson {
    /// It does not know this field.
    Without(&'static str),
    /// It does not think this hard. The second level is the nearest it offers.
    Effort(&'static str, &'static str),
    /// It wants to see the thoughts of every answer, also of those another model wrote.
    Thoughts,
    /// It takes tools only through OpenAI's Responses.
    Responses,
    /// It will not take its own thoughts back, because the conversation before them has changed.
    /// This holds for one conversation only and is not kept.
    Forget,
    /// It does not take the pictures. Not kept either, because it may be about their size, or about
    /// how much text comes with them.
    Blind,
}

/// Address, model and lesson, so that every mistake is made only once.
static LEARNED: Mutex<Vec<(String, String, Lesson)>> = Mutex::new(vec![]);

pub fn knows(p: &Provider, model: &str, lesson: Lesson) -> bool {
    LEARNED.lock().unwrap().iter().any(|(u, m, l)| *u == p.base_url && m == model && *l == lesson)
}

/// Applies what is known already.
pub fn prepare(p: &Provider, model: &str, body: &mut Value) {
    for (_, _, l) in LEARNED.lock().unwrap().iter().filter(|(u, m, _)| *u == p.base_url && m == model) {
        apply(body, *l);
    }
}

/// Finds out what the complaint is about and changes the request. None if that does not help.
pub fn learn(p: &Provider, model: &str, c: &Complaint, body: &mut Value) -> Option<Lesson> {
    let l = lessons(c.status, &c.text, body).into_iter().find(|l| !knows(p, model, *l) && apply(body, *l))?;
    if !matches!(l, Lesson::Forget | Lesson::Blind) {
        LEARNED.lock().unwrap().push((p.base_url.clone(), model.into(), l));
    }
    Some(l)
}

/// The service passed on OpenAI's advice to use Responses, but does not offer it. The other way takes
/// tools too, as long as no level of thinking is asked for. False if the advice was not the reason.
pub fn take_back(p: &Provider, model: &str) -> bool {
    let mut learned = LEARNED.lock().unwrap();
    let advice = |l: &(String, String, Lesson)| l.0 == p.base_url && l.1 == model && l.2 == Lesson::Responses;
    let Some(i) = learned.iter().position(advice) else { return false };
    learned[i].2 = Lesson::Without("reasoning_effort");
    true
}

/// Everything the complaint may mean, the most likely first.
fn lessons(status: u16, text: &str, body: &Value) -> Vec<Lesson> {
    if !matches!(status, 400 | 404 | 413 | 415 | 422) {
        return vec![];
    }
    let text = text.to_lowercase();
    if text.contains("/responses") {
        return vec![Lesson::Responses];
    }
    if text.contains("bound to a different conversation") {
        return vec![Lesson::Forget];
    }
    let mut out = vec![];
    // A request that is too large gets much smaller without them.
    if status == 413 || PICTURES.iter().any(|w| text.contains(w)) {
        out.push(Lesson::Blind);
    }
    if text.contains("reasoning_content") && (text.contains("must") || text.contains("missing")) {
        out.push(Lesson::Thoughts);
    }
    out.extend(effort(&text, body));
    out.extend(EXTRAS.iter().filter(|(word, _)| text.contains(word)).map(|(_, f)| Lesson::Without(f)));
    out
}

/// The nearest level that the complaint names, weaker ones first.
fn effort(text: &str, body: &Value) -> Option<Lesson> {
    let now = EFFORT_AT.iter().find_map(|p| body.pointer(p)?.as_str()).filter(|_| text.contains("effort"))?;
    let i = EFFORTS.iter().position(|e| *e == now)?;
    let named: Vec<&str> = text.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let near = EFFORTS[..i].iter().rev().chain(&EFFORTS[i + 1..]).find(|e| named.contains(e))?;
    Some(Lesson::Effort(EFFORTS[i], near))
}

/// Changes the request accordingly. Returns whether there was anything to change.
fn apply(body: &mut Value, lesson: Lesson) -> bool {
    match lesson {
        Lesson::Without(name) => without(body, name),
        Lesson::Effort(refused, near) => {
            let mut found = false;
            for at in EFFORT_AT {
                if let Some(v) = body.pointer_mut(at).filter(|v| **v == refused) {
                    *v = near.into();
                    found = true;
                }
            }
            found
        }
        Lesson::Thoughts => {
            let mut found = false;
            for m in items(body, "messages").filter(|m| m["role"] == "assistant") {
                if m["reasoning_content"].as_str().is_none_or(str::is_empty) {
                    m["reasoning_content"] = " ".into();
                    found = true;
                }
            }
            found
        }
        // The caller writes the request again.
        Lesson::Responses => body["messages"].is_array(),
        Lesson::Forget => {
            let mut found = false;
            for m in items(body, "messages") {
                found |= forget(&mut m["content"]);
            }
            found
        }
        Lesson::Blind => {
            let mut found = false;
            for list in ["messages", "input"] {
                found |= body.get_mut(list).is_some_and(blind);
            }
            found
        }
    }
}

fn without(body: &mut Value, name: &str) -> bool {
    fn take(v: &mut Value, name: &str) -> bool {
        v.as_object_mut().is_some_and(|o| o.remove(name).is_some())
    }
    if let Some((outer, inner)) = name.split_once('.') {
        return body.get_mut(outer).is_some_and(|v| take(v, inner));
    }
    let mut found = take(body, name);
    for t in items(body, "tools") {
        found |= take(t, name);
    }
    for m in items(body, "messages") {
        found |= take(m, name);
        for c in items(m, "tool_calls") {
            found |= take(c, name);
        }
    }
    found
}

fn items<'a>(v: &'a mut Value, list: &str) -> impl Iterator<Item = &'a mut Value> {
    v.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten()
}

/// Takes Anthropic's signed thoughts out of the content of an answer.
pub fn forget(content: &mut Value) -> bool {
    let Some(blocks) = content.as_array_mut() else { return false };
    let before = blocks.len();
    blocks.retain(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking");
    blocks.len() < before
}

/// Puts words in the place of every picture, so that the model does not talk about what it never saw.
fn blind(parts: &mut Value) -> bool {
    let mut found = false;
    for p in parts.as_array_mut().into_iter().flatten() {
        let kind = match p["type"].as_str() {
            Some("image_url" | "image") => "text",
            Some("input_image") => "input_text",
            _ => {
                for inner in ["content", "output"] {
                    found |= p.get_mut(inner).is_some_and(blind);
                }
                continue;
            }
        };
        let text = "(The service refused this image. Go on without it, and say that you have not seen it.)";
        *p = json!({"type": kind, "text": text});
        found = true;
    }
    found
}

// ---------- in plain words ----------

const NO_CREDIT: &[&str] =
    &["insufficient_quota", "credit balance", "insufficient balance", "insufficient credit"];

/// Google counts down from zero for models that are not part of the free tier.
fn not_free(low: &str) -> bool {
    low.contains("free_tier") && low.contains("limit: 0")
}

/// How many seconds the service wants to be left alone, if it says so in words: "Try again in 1m5s",
/// `"retryDelay": "34s"`.
fn wait(body: &str) -> Option<u64> {
    let low = body.to_lowercase().replace('"', "");
    let (_, mut rest) =
        ["again in ", "retry in ", "retry after ", "retrydelay:"].iter().find_map(|w| low.split_once(w))?;
    let mut total = 0.0;
    loop {
        rest = rest.trim_start();
        let n = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let Ok(x) = rest[..n].parse::<f64>() else { break };
        rest = rest[n..].trim_start();
        let n = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        total += x * match &rest[..n] {
            "ms" | "milliseconds" => 0.001,
            "" | "s" | "sec" | "second" | "seconds" => 1.0,
            "m" | "min" | "minute" | "minutes" => 60.0,
            "h" | "hour" | "hours" => 3600.0,
            _ => break,
        };
        rest = &rest[n..];
    }
    (total > 0.0).then(|| total.ceil() as u64)
}

pub fn explain(status: u16, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    // Google wraps its error in a list.
    let v = v.get(0).cloned().unwrap_or(v);
    let detail = v["error"]["message"]
        .as_str()
        .or(v["error"].as_str())
        .or(v["message"].as_str())
        .unwrap_or(if body.trim_start().starts_with('<') { "" } else { body.trim() });
    let low = body.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let head = match status {
        429 if not_free(&low) => pick(
            "Bu model ücretsiz katmanda yok. Başka bir model seç veya Google hesabına ödeme yöntemi ekle.",
            "This model is not part of the free tier. Choose another one, or add a payment method to your Google account.",
        ),
        402 => no_credit(),
        _ if has(NO_CREDIT) => no_credit(),
        401 => bad_key(),
        400 | 403 if has(&["api key", "api_key", "apikey"]) => bad_key(),
        403 => pick("Bu anahtarın buna izni yok.", "This key is not allowed to do that."),
        404 => pick("Model veya adres bulunamadı.", "Model or address not found."),
        429 => pick("İstek sınırı doldu, biraz bekleyip yeniden dene.", "Rate limit reached. Wait a little and try again."),
        500.. => pick("Hizmette geçici bir sorun var.", "The service has a problem right now."),
        _ => pick("İstek reddedildi.", "The request was rejected."),
    };
    format!("{head} {} ({status})", crate::tools::clip(detail, 400)).replace("  ", " ")
}

fn no_credit() -> &'static str {
    pick(
        "Hesabında bakiye yok. Hizmetin sayfasından bakiye yükle.",
        "There is no credit on your account. Add some on the page of the service.",
    )
}

fn bad_key() -> &'static str {
    pick("Bu anahtar kabul edilmedi.", "This key was not accepted.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hear(p: &Provider, model: &str, status: u16, text: &str, body: &mut Value) -> Option<Lesson> {
        learn(p, model, &Complaint::new(status, text.into(), None), body)
    }

    #[test]
    fn thinks_as_hard_as_the_model_can() {
        let p = Provider { base_url: "http://effort".into(), ..Default::default() };
        let text = r#"reasoning_effort "medium" is not available for this model. Use one of: none, low."#;
        let mut b = json!({"reasoning_effort": "medium"});
        assert_eq!(hear(&p, "a", 400, text, &mut b), Some(Lesson::Effort("medium", "low")));
        assert_eq!(b["reasoning_effort"], "low");
        // Known from now on, but what the user chooses otherwise stays.
        for (level, sent) in [("medium", "low"), ("high", "high")] {
            let mut b = json!({"reasoning_effort": level});
            prepare(&p, "a", &mut b);
            assert_eq!(b["reasoning_effort"], sent);
        }
        let text = r#"{"error": {"message": "Unsupported value: 'xhigh' is not supported with the 'b' model. Supported values are: 'low', 'medium', and 'high'.", "param": "reasoning.effort"}}"#;
        let mut b = json!({"reasoning": {"effort": "xhigh"}});
        hear(&p, "b", 400, text, &mut b);
        assert_eq!(b["reasoning"]["effort"], "high");
        // A server that contradicts itself gets no level in the end.
        let mut b = json!({"reasoning_effort": "low"});
        for (level, left) in [("high", json!("high")), ("low", json!("low")), ("high", json!(null))] {
            hear(&p, "c", 400, &format!("reasoning_effort must be {level}"), &mut b);
            assert_eq!(b["reasoning_effort"], left);
        }
    }

    #[test]
    fn waits_as_long_as_the_service_asks() {
        for (text, seconds) in [
            ("Too many requests for this account (3/s). Try again in 300s.", Some(300)),
            ("Please try again in 1.242s. Visit https://x.y", Some(2)),
            ("Please try again in 7m12s.", Some(432)),
            ("try again in 20ms", Some(1)),
            ("Rate limited, retry after 5 minutes", Some(300)),
            (r#"{"@type": "RetryInfo", "retryDelay": "34s"}"#, Some(34)),
            ("Please try again in a few minutes", None),
            ("slow down", None),
        ] {
            assert_eq!(wait(text), seconds, "{text}");
        }
        let passes = |status, text: &str| Complaint::new(status, text.into(), None).passes();
        assert!(passes(429, "slow down") && passes(503, "") && passes(424, "") && !passes(400, ""));
        assert!(!passes(429, r#"{"code": "insufficient_quota"}"#));
        // The same from inside an answer.
        let e = provider_error(&json!({"code": 429, "message": "Try again in 8s"}));
        let c = e.downcast_ref::<Complaint>().unwrap();
        assert_eq!((c.status, c.asked), (429, Some(8)));
    }

    #[test]
    fn learns_from_refusals() {
        let mut b = json!({"stream_options": {}, "messages": [
            {"role": "user", "content": "a"},
            {"role": "assistant", "reasoning_content": "b", "tool_calls": [{"extra_content": {}}]},
            {"role": "assistant"}]});
        let p = Provider { base_url: "http://learn".into(), ..Default::default() };
        let mut hear = |status, text: &str| hear(&p, "m", status, text, &mut b);
        let text = "The `reasoning_content` in the thinking mode must be passed back";
        assert_eq!(hear(400, text), Some(Lesson::Thoughts));
        for name in ["stream_options", "reasoning_content", "extra_content"] {
            assert_eq!(hear(422, &format!("Unknown field: {name}")), Some(Lesson::Without(name)));
        }
        assert_eq!(hear(400, "Unknown field: stream_options"), None);
        assert_eq!(hear(500, "stream_options"), None);
        // The next request starts with what was learned; another model does not.
        let mut b = json!({"stream_options": {}, "messages": [{"role": "assistant"}]});
        prepare(&p, "other", &mut b);
        assert!(b["stream_options"].is_object());
        prepare(&p, "m", &mut b);
        assert!(b["stream_options"].is_null());
    }

    #[test]
    fn finds_nested_fields_and_signed_thoughts() {
        let p = Provider { base_url: "http://nested".into(), ..Default::default() };
        let mut b = json!({"reasoning": {"summary": "auto", "effort": "high"}});
        let text = "Your organization must be verified to generate reasoning summaries.";
        assert_eq!(hear(&p, "m", 400, text, &mut b), Some(Lesson::Without("reasoning.summary")));
        assert_eq!(b, json!({"reasoning": {"effort": "high"}}));
        let text = "Unsupported parameter: 'reasoning.effort' is not supported with this model.";
        assert_eq!(hear(&p, "m", 400, text, &mut b), Some(Lesson::Without("reasoning")));
        let mut b =
            json!({"messages": [{"role": "assistant", "content": [{"type": "thinking"}, {"type": "text"}]}]});
        let text = "Invalid `signature` in `thinking` block. The block is bound to a different conversation.";
        assert_eq!(hear(&p, "m", 400, text, &mut b), Some(Lesson::Forget));
        assert_eq!(b["messages"][0]["content"], json!([{"type": "text"}]));
        assert!(!knows(&p, "m", Lesson::Forget));
    }

    #[test]
    fn goes_on_without_pictures() {
        let p = Provider { base_url: "http://blind".into(), ..Default::default() };
        let text = "A message with attachments is limited to 4500 characters; this one is 6537.";
        let picture = json!({"type": "image", "source": {}});
        for mut b in [
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "a"}, {"type": "image_url", "image_url": {}}]}]}),
            json!({"messages": [{"role": "user", "content": [picture, {"type": "tool_result", "content": [picture]}]}]}),
            json!({"input": [{"role": "user", "content": [{"type": "input_image", "image_url": ""}]},
                {"type": "function_call_output", "output": [{"type": "input_image", "image_url": ""}]}]}),
        ] {
            assert_eq!(hear(&p, "m", 400, text, &mut b), Some(Lesson::Blind));
            let sent = b.to_string();
            assert!(!sent.contains("\"image") && !sent.contains("input_image"), "{sent}");
            assert!(sent.contains("have not seen it"));
            assert_eq!(hear(&p, "m", 400, text, &mut b), None, "there is nothing left to leave out");
        }
        let mut b = json!({"messages": [{"role": "user", "content": "draw an image"}]});
        assert_eq!(hear(&p, "m", 413, "too large", &mut b), None);
        assert!(!knows(&p, "m", Lesson::Blind), "the next picture may be fine");
    }

    #[test]
    fn says_what_is_wrong() {
        let google = r#"[{"error":{"code":429,"message":"You exceeded your current quota. * Quota exceeded for metric: generate_content_free_tier_requests, limit: 0, model: x"}}]"#;
        for (status, body, word) in [
            (401, r#"{"error":{"message":"Incorrect API key provided"}}"#, "not accepted"),
            (
                400,
                r#"[{"error":{"message":"API key not valid. Please pass a valid API key."}}]"#,
                "not accepted",
            ),
            (
                429,
                r#"{"error":{"message":"You exceeded your current quota","code":"insufficient_quota"}}"#,
                "no credit",
            ),
            (400, r#"{"error":{"message":"Your credit balance is too low"}}"#, "no credit"),
            (429, google, "free tier"),
            (429, "slow down", "Rate limit"),
            (404, "<!DOCTYPE html><title>x</title>", "not found. (404)"),
        ] {
            assert!(explain(status, body).contains(word), "{}", explain(status, body));
        }
    }
}
