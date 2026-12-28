//! OpenAI's Chat Completions, as spoken by most providers and local servers.
use super::{refusal::provider_error, Delta, OnDelta, Request, Turn};
use crate::config::Provider;
use crate::session::{AssistantMsg, Call, Msg};
use anyhow::{bail, Result};
use serde_json::{json, Value};

pub fn body(rq: &Request) -> Value {
    let vision = rq.provider.sees(rq.model);
    let mut out = vec![json!({"role": "system", "content": rq.system})];
    // Images are expensive: only the last two from tools are sent.
    let keep: Vec<usize> = (0..rq.messages.len())
        .rev()
        .filter(|i| matches!(&rq.messages[*i], Msg::Tool(t) if t.image.is_some()))
        .take(2)
        .collect();
    // Tool messages cannot hold images here, so they follow as a user message.
    let mut images: Vec<Value> = vec![];
    for (i, m) in rq.messages.iter().enumerate() {
        if !matches!(m, Msg::Tool(_)) && !images.is_empty() {
            out.push(json!({"role": "user", "content": std::mem::take(&mut images)}));
        }
        match m {
            Msg::User(u) => {
                let full = format!("{}{}", u.text, u.note);
                if u.images.is_empty() || !vision {
                    out.push(json!({"role": "user", "content": full}));
                } else {
                    let mut parts = vec![json!({"type": "text", "text": full})];
                    parts.extend(
                        u.images.iter().map(|x| json!({"type": "image_url", "image_url": {"url": x}})),
                    );
                    out.push(json!({"role": "user", "content": parts}));
                }
            }
            Msg::Summary { text, .. } => out.push(json!({"role": "user", "content": text})),
            Msg::Assistant(a) => out.push(assistant(a, rq.provider)),
            Msg::Tool(t) => {
                out.push(json!({"role": "tool", "tool_call_id": t.call, "content": t.content}));
                if let (Some(url), true, true) = (&t.image, vision, keep.contains(&i)) {
                    if images.is_empty() {
                        images.push(json!({"type": "text", "text": "Image from the tool:"}));
                    }
                    images.push(json!({"type": "image_url", "image_url": {"url": url}}));
                }
            }
            Msg::Error { .. } | Msg::Note { .. } => {}
        }
    }
    if !images.is_empty() {
        out.push(json!({"role": "user", "content": images}));
    }
    let mut b = json!({"model": rq.model, "messages": out, "stream": true, "stream_options": {"include_usage": true}});
    if !rq.tools.is_empty() {
        b["tools"] = rq.tools.iter().map(|t| json!({"type": "function", "function": t})).collect();
        // These models send a long file in one piece at the end unless they are told not to.
        if rq.model.to_lowercase().contains("glm") {
            b["tool_stream"] = true.into();
        }
    }
    if !rq.effort().is_empty() {
        b["reasoning_effort"] = rq.effort().into();
    }
    b
}

/// Several providers refuse the next request unless their own notes come back word for word: DeepSeek
/// and Kimi the thoughts, Google a signature on the tool call, OpenRouter a list of both.
fn assistant(a: &AssistantMsg, p: &Provider) -> Value {
    let notes = a.raw.as_ref().filter(|_| a.by == p.id).unwrap_or(&Value::Null);
    let mut v = json!({"role": "assistant", "content": a.text});
    if notes["reasoning_content"] == true {
        v["reasoning_content"] = a.think.as_str().into();
    }
    if notes["reasoning_details"].is_array() {
        v["reasoning_details"] = notes["reasoning_details"].clone();
    }
    if !a.calls.is_empty() {
        let one = |(i, c): (usize, &Call)| {
            // Sending broken JSON back would make every later request fail.
            let args = if serde_json::from_str::<Value>(&c.args).is_ok() { c.args.as_str() } else { "{}" };
            let mut v =
                json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": args}});
            let note = &notes["extra_content"][i.to_string()];
            if note.is_object() {
                v["extra_content"] = note.clone();
            } else if i == 0 && p.base_url.contains("generativelanguage.googleapis.com") {
                // The value Google has set aside for calls that another model made.
                v["extra_content"] =
                    json!({"google": {"thought_signature": "skip_thought_signature_validator"}});
            }
            v
        };
        v["tool_calls"] = a.calls.iter().enumerate().map(one).collect();
    }
    v
}

/// Something the provider wants back later, see [`assistant`].
fn note<'a>(t: &'a mut Turn, name: &str) -> &'a mut Value {
    &mut t.raw.get_or_insert_with(|| json!({}))[name]
}

/// Thoughts arrive in pieces that belong together by their index.
fn reasoning_piece(list: &mut Value, piece: &Value) {
    if !list.is_array() {
        *list = json!([]);
    }
    let Some(list) = list.as_array_mut() else { return };
    let same =
        |l: &&mut Value| l["index"] == piece["index"] && l["type"] == piece["type"] && l["data"].is_null();
    let Some(last) = list.last_mut().filter(same) else { return list.push(piece.clone()) };
    for (k, v) in piece.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        match (&mut last[k.as_str()], v) {
            (Value::String(old), Value::String(new)) if matches!(k.as_str(), "text" | "summary") => {
                *old += new
            }
            (old, new) => *old = new.clone(),
        }
    }
}

pub fn event(t: &mut Turn, v: &Value, on: OnDelta<'_>) -> Result<()> {
    if !v["error"].is_null() {
        return Err(provider_error(&v["error"]));
    }
    let u = &v["usage"];
    if let Some(n) = u["prompt_tokens"].as_u64() {
        t.input = n;
    }
    if let Some(n) = u["completion_tokens"].as_u64() {
        t.output = n;
    }
    if let Some(n) = u["prompt_tokens_details"]["cached_tokens"].as_u64() {
        t.cached = n;
    }
    let c = &v["choices"][0];
    if let Some(s) = c["finish_reason"].as_str() {
        t.stop = s.into();
    }
    let d = &c["delta"];
    for piece in d["reasoning_details"].as_array().into_iter().flatten() {
        reasoning_piece(note(t, "reasoning_details"), piece);
    }
    if let Some(s) = d["reasoning_content"].as_str().or(d["reasoning"].as_str()).filter(|s| !s.is_empty()) {
        if d["reasoning_content"].is_string() {
            *note(t, "reasoning_content") = true.into();
        }
        t.think += s;
        on(Delta::Think(s));
    }
    if let Some(s) = d["content"].as_str().filter(|s| !s.is_empty()) {
        t.text += s;
        on(Delta::Text(s));
    }
    for (n, tc) in d["tool_calls"].as_array().into_iter().flatten().enumerate() {
        let id = tc["id"].as_str().unwrap_or("");
        let i = match tc["index"].as_u64() {
            Some(i) => i as usize,
            // Servers that send no index: a new id means a new call.
            None if !id.is_empty() => t.calls.iter().position(|c| c.id == id).unwrap_or(t.calls.len()),
            None => t.calls.len().saturating_sub(1).max(n),
        };
        if i > 128 {
            bail!("invalid tool call index {i}");
        }
        while t.calls.len() <= i {
            t.calls.push(Call::default());
        }
        if tc["extra_content"].is_object() {
            note(t, "extra_content")[i.to_string()] = tc["extra_content"].clone();
        }
        let c = &mut t.calls[i];
        if c.id.is_empty() {
            c.id = id.into();
        }
        let f = &tc["function"];
        if let Some(s) = f["name"].as_str().filter(|_| c.name.is_empty()) {
            c.name = s.into();
            on(Delta::Tool(s));
        }
        match &f["arguments"] {
            Value::String(s) => {
                c.args += s;
                on(Delta::Args(s));
            }
            o @ Value::Object(_) => c.args = o.to_string(),
            _ => {}
        }
    }
    Ok(())
}

/// An answer that came in one piece, as an event.
pub fn whole(v: Value) -> Vec<Value> {
    let mut c = v["choices"][0].clone();
    c["delta"] = c["message"].take();
    vec![json!({"choices": [c], "usage": v["usage"], "error": v["error"]})]
}

#[cfg(test)]
mod tests {
    use super::super::{finish, Wire};
    use super::*;

    #[test]
    fn puts_tool_calls_together() {
        let mut t = Turn::default();
        for e in [
            json!({"choices":[{"delta":{"content":"Bak"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"x\"}"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"list_dir","arguments":""}}]},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":5}}}),
        ] {
            event(&mut t, &e, &mut |_| {}).unwrap();
        }
        let t = finish(Wire::Chat, t, vec![]).unwrap();
        assert_eq!((t.text.as_str(), t.input, t.cached, t.calls.len()), ("Bak", 7, 5, 2));
        assert_eq!(t.calls[0].args, r#"{"path":"x"}"#);
        assert_eq!(t.calls[1].args, "{}");
    }

    #[test]
    fn takes_calls_without_index() {
        let mut t = Turn::default();
        for (id, name) in [("a", "x"), ("b", "y")] {
            let e = json!({"choices":[{"delta":{"tool_calls":[{"id":id,"function":{"name":name,"arguments":"{}"}}]}}]});
            event(&mut t, &e, &mut |_| {}).unwrap();
        }
        assert_eq!(t.calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["x", "y"]);
    }

    #[test]
    fn notes_of_the_provider_go_back_to_it_alone() {
        let mut t = Turn::default();
        for e in [
            json!({"choices":[{"delta":{"reasoning_content":"Hm. "}}]}),
            json!({"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.text","index":0,"text":"Let me ","signature":null}]}}]}),
            json!({"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.text","index":0,"text":"see.","signature":"S1"}]}}]}),
            json!({"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.encrypted","index":1,"data":"X"}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[
                {"index":0,"id":"a","function":{"name":"x","arguments":"{}"},"extra_content":{"google":{"thought_signature":"S2"}}},
                {"index":1,"id":"b","function":{"name":"y","arguments":"{}"}}]}}]}),
        ] {
            event(&mut t, &e, &mut |_| {}).unwrap();
        }
        let a =
            AssistantMsg { think: t.think, calls: t.calls, raw: t.raw, by: "p".into(), ..Default::default() };
        let mut p = Provider { id: "p".into(), ..Default::default() };
        let v = assistant(&a, &p);
        assert_eq!(v["reasoning_content"], "Hm. ");
        assert_eq!(v["reasoning_details"][0]["text"], "Let me see.");
        assert_eq!(v["reasoning_details"][0]["signature"], "S1");
        assert_eq!(v["reasoning_details"][1]["data"], "X");
        assert_eq!(v["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "S2");
        assert!(v["tool_calls"][1]["extra_content"].is_null());
        p.id = "other".into();
        assert!(!assistant(&a, &p).to_string().contains("S1"));
        p.base_url = "https://generativelanguage.googleapis.com/v1beta/openai".into();
        let v = assistant(&a, &p).to_string();
        assert_eq!(v.matches("skip_thought_signature_validator").count(), 1, "{v}");
    }
}
