//! Anthropic's Messages.
use super::{object, refusal::provider_error, Delta, OnDelta, Request, Turn};
use crate::session::{Call, Msg};
use anyhow::Result;
use serde_json::{json, Value};

fn image(url: &str) -> Option<Value> {
    let (kind, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    Some(json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}}))
}

pub fn body(rq: &Request) -> Value {
    let vision = rq.provider.sees(rq.model);
    let mut out: Vec<Value> = vec![];
    // Neighbouring messages of one role are merged; tool results must all sit in the next user message.
    let mut push = |role: &str, blocks: Vec<Value>| {
        if let Some(last) = out.last_mut().filter(|l| l["role"] == role) {
            if let Some(a) = last["content"].as_array_mut() {
                a.extend(blocks);
                return;
            }
        }
        out.push(json!({"role": role, "content": blocks}));
    };
    for m in rq.messages {
        match m {
            Msg::User(u) => {
                let mut b: Vec<Value> = u.images.iter().filter(|_| vision).filter_map(|x| image(x)).collect();
                b.push(json!({"type": "text", "text": format!("{}{}", u.text, u.note)}));
                push("user", b);
            }
            Msg::Summary { text, .. } => push("user", vec![json!({"type": "text", "text": text})]),
            Msg::Assistant(a) => match &a.raw {
                Some(Value::Array(r)) if a.by == rq.provider.id => push("assistant", r.clone()),
                _ => {
                    let mut b = vec![];
                    if !a.text.trim().is_empty() {
                        b.push(json!({"type": "text", "text": a.text}));
                    }
                    b.extend(a.calls.iter().map(
                        |c| json!({"type": "tool_use", "id": c.id, "name": c.name, "input": object(&c.args)}),
                    ));
                    if !b.is_empty() {
                        push("assistant", b);
                    }
                }
            },
            Msg::Tool(t) => {
                let text = if t.content.is_empty() { "(empty)" } else { t.content.as_str() };
                let mut c = vec![json!({"type": "text", "text": text})];
                c.extend(t.image.as_deref().filter(|_| vision).and_then(image));
                push(
                    "user",
                    vec![
                        json!({"type": "tool_result", "tool_use_id": t.call, "content": c, "is_error": !t.ok}),
                    ],
                );
            }
            Msg::Error { .. } | Msg::Note { .. } => {}
        }
    }
    let mut b = json!({
        "model": rq.model, "max_tokens": rq.max_tokens, "system": rq.system, "messages": out,
        "stream": true, "cache_control": {"type": "ephemeral"},
    });
    if !rq.tools.is_empty() {
        b["tools"] = rq
            .tools
            .iter()
            .map(|t| {
                // Without the last field a long file arrives in one piece at the end.
                json!({"name": t["name"], "description": t["description"], "input_schema": t["parameters"],
                    "eager_input_streaming": true})
            })
            .collect();
    }
    // Older models do not know this; they say so once.
    b["thinking"] = json!({"type": "adaptive", "display": "summarized"});
    if !rq.effort.is_empty() {
        b["output_config"] = json!({"effort": rq.effort});
    }
    b
}

/// Returns true when the message is complete.
pub fn event(t: &mut Turn, blocks: &mut Vec<Value>, v: &Value, on: OnDelta<'_>) -> Result<bool> {
    let append = |b: &mut Value, k: &str, s: &str| match &mut b[k] {
        Value::String(old) => old.push_str(s),
        other => *other = s.into(),
    };
    match v["type"].as_str().unwrap_or("") {
        "error" => return Err(provider_error(&v["error"])),
        "message_start" => {
            let u = &v["message"]["usage"];
            let n = |k: &str| u[k].as_u64().unwrap_or(0);
            t.cached = n("cache_read_input_tokens");
            t.input = n("input_tokens") + t.cached + n("cache_creation_input_tokens");
        }
        "content_block_start" => {
            let mut b = v["content_block"].clone();
            if b["type"] == "tool_use" {
                b["input"] = "".into();
                on(Delta::Tool(b["name"].as_str().unwrap_or("")));
            }
            blocks.push(b);
        }
        "content_block_delta" => {
            let i = v["index"].as_u64().unwrap_or(0) as usize;
            let Some(b) = blocks.get_mut(i) else { return Ok(false) };
            let d = &v["delta"];
            let s = |k: &str| d[k].as_str().unwrap_or("");
            match s("type") {
                "text_delta" => {
                    append(b, "text", s("text"));
                    t.text += s("text");
                    on(Delta::Text(s("text")));
                }
                "thinking_delta" => {
                    append(b, "thinking", s("thinking"));
                    t.think += s("thinking");
                    on(Delta::Think(s("thinking")));
                }
                "signature_delta" => append(b, "signature", s("signature")),
                "input_json_delta" => {
                    append(b, "input", s("partial_json"));
                    on(Delta::Args(s("partial_json")));
                }
                _ => {}
            }
        }
        "message_delta" => {
            if let Some(s) = v["delta"]["stop_reason"].as_str() {
                t.stop = s.into();
            }
            if let Some(n) = v["usage"]["output_tokens"].as_u64() {
                t.output = n;
            }
        }
        "message_stop" => return Ok(true),
        _ => {}
    }
    Ok(false)
}

/// Turns the collected blocks into the form that is sent back, and fills in the tool calls.
pub fn finish(t: &mut Turn, blocks: Vec<Value>) -> Value {
    let mut out = vec![];
    for mut b in blocks {
        if b["type"] == "tool_use" {
            let args = b["input"].as_str().unwrap_or("").to_string();
            let s = |k: &str| b[k].as_str().unwrap_or("").to_string();
            t.calls.push(Call { id: s("id"), name: s("name"), args: args.clone() });
            b["input"] = object(&args);
        }
        // The API rejects empty text blocks.
        if b["type"] == "text" && b["text"].as_str().is_none_or(|s| s.trim().is_empty()) {
            continue;
        }
        out.push(b);
    }
    Value::Array(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_signature_of_thoughts() {
        let (mut t, mut b) = (Turn::default(), vec![]);
        for e in [
            json!({"type":"message_start","message":{"usage":{"input_tokens":5,"cache_read_input_tokens":10}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"SIG"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"list_dir","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\".\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}),
        ] {
            assert!(!event(&mut t, &mut b, &e, &mut |_| {}).unwrap());
        }
        let raw = finish(&mut t, b);
        assert_eq!(raw[0]["signature"], "SIG");
        assert_eq!(raw[1]["input"]["path"], ".");
        assert_eq!((t.input, t.cached, t.calls[0].name.as_str()), (15, 10, "list_dir"));
    }
}
