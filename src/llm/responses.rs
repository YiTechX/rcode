//! OpenAI's Responses. Nothing is kept on the server: the conversation is sent every time, with the
//! encrypted thoughts of the model in the places where they were.
use super::{object, refusal::provider_error, Delta, OnDelta, Request, Turn};
use crate::session::{Call, Msg};
use anyhow::Result;
use serde_json::{json, Value};

pub fn body(rq: &Request) -> Value {
    let vision = rq.provider.sees(rq.model);
    let text = |s: &str| json!({"type": "input_text", "text": s});
    let image = |url: &String| json!({"type": "input_image", "image_url": url});
    let mut input: Vec<Value> = vec![];
    for m in rq.messages {
        match m {
            Msg::User(u) => {
                let mut parts = vec![text(&format!("{}{}", u.text, u.note))];
                parts.extend(u.images.iter().filter(|_| vision).map(image));
                input.push(json!({"role": "user", "content": parts}));
            }
            Msg::Summary { text: t, .. } => input.push(json!({"role": "user", "content": [text(t)]})),
            Msg::Assistant(a) => {
                let own = a.raw.as_ref().filter(|_| a.by == rq.provider.id);
                if let Some(items) = own.and_then(|r| r["items"].as_array()) {
                    input.extend(items.iter().cloned());
                    continue;
                }
                if !a.text.trim().is_empty() {
                    input.push(json!({"role": "assistant", "content": a.text}));
                }
                input.extend(a.calls.iter().map(|c| {
                    json!({"type": "function_call", "call_id": c.id, "name": c.name, "arguments": object(&c.args).to_string()})
                }));
            }
            Msg::Tool(t) => {
                let mut parts = vec![text(&t.content)];
                parts.extend(t.image.iter().filter(|_| vision).map(image));
                input.push(json!({"type": "function_call_output", "call_id": t.call, "output": parts}));
            }
            Msg::Error { .. } | Msg::Note { .. } => {}
        }
    }
    let mut b = json!({
        "model": rq.model, "instructions": rq.system, "input": input, "stream": true, "store": false,
        "reasoning": {"summary": "auto"},
    });
    if !rq.effort().is_empty() {
        b["reasoning"]["effort"] = rq.effort().into();
    }
    if !rq.tools.is_empty() {
        let one = |t: &Value| {
            json!({"type": "function", "name": t["name"], "description": t["description"],
                "parameters": t["parameters"], "strict": false})
        };
        b["tools"] = rq.tools.iter().map(one).collect();
    }
    b
}

/// Returns true when the answer is complete.
pub fn event(t: &mut Turn, items: &mut Vec<Value>, v: &Value, on: OnDelta<'_>) -> Result<bool> {
    let delta = v["delta"].as_str().unwrap_or("");
    let item = &v["item"];
    match v["type"].as_str().unwrap_or("") {
        "error" => return Err(provider_error(if v["error"].is_null() { v } else { &v["error"] })),
        "response.failed" => return Err(provider_error(&v["response"]["error"])),
        "response.output_text.delta" | "response.refusal.delta" => {
            t.text += delta;
            on(Delta::Text(delta));
        }
        "response.reasoning_summary_part.added" if !t.think.is_empty() => {
            t.think += "\n\n";
            on(Delta::Think("\n\n"));
        }
        "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
            t.think += delta;
            on(Delta::Think(delta));
        }
        "response.output_item.added" if item["type"] == "function_call" => {
            on(Delta::Tool(item["name"].as_str().unwrap_or("")));
        }
        "response.function_call_arguments.delta" => on(Delta::Args(delta)),
        "response.output_item.done" => {
            let s = |k: &str| item[k].as_str().unwrap_or("").to_string();
            if item["type"] == "function_call" {
                t.calls.push(Call { id: s("call_id"), name: s("name"), args: s("arguments") });
            }
            items.push(item.clone());
        }
        "response.completed" | "response.incomplete" => {
            let r = &v["response"];
            let u = &r["usage"];
            t.input = u["input_tokens"].as_u64().unwrap_or(0);
            t.output = u["output_tokens"].as_u64().unwrap_or(0);
            t.cached = u["input_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
            if r["incomplete_details"]["reason"] == "max_output_tokens" {
                t.stop = "length".into();
            }
            return Ok(true);
        }
        _ => {}
    }
    Ok(false)
}

/// An answer that came in one piece, as events.
pub fn whole(v: Value) -> Vec<Value> {
    let mut out = vec![];
    if !v["error"].is_null() {
        out.push(json!({"type": "error", "error": v["error"]}));
    }
    for item in v["output"].as_array().into_iter().flatten() {
        for part in item["content"].as_array().into_iter().flatten().filter(|_| item["type"] == "message") {
            out.push(json!({"type": "response.output_text.delta", "delta": part["text"]}));
        }
        out.push(json!({"type": "response.output_item.done", "item": item}));
    }
    out.push(json!({"type": "response.completed", "response": v}));
    out
}

#[cfg(test)]
mod tests {
    use super::super::{finish, Wire};
    use super::*;
    use crate::config::Provider;
    use crate::session::{AssistantMsg, ToolMsg};

    #[test]
    fn thoughts_and_calls_go_back_as_they_came() {
        let reasoning =
            json!({"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "SECRET"});
        let call = json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "list_dir", "arguments": "{\"path\":\".\"}"});
        let (mut t, mut items) = (Turn::default(), vec![]);
        for e in [
            json!({"type": "response.reasoning_summary_part.added"}),
            json!({"type": "response.reasoning_summary_text.delta", "delta": "Looking."}),
            json!({"type": "response.output_item.done", "item": reasoning}),
            json!({"type": "response.output_text.delta", "delta": "Bakıyorum."}),
            json!({"type": "response.output_item.added", "item": {"type": "function_call", "name": "list_dir"}}),
            json!({"type": "response.function_call_arguments.delta", "delta": "{\"path\":\".\"}"}),
            json!({"type": "response.output_item.done", "item": call}),
        ] {
            assert!(!event(&mut t, &mut items, &e, &mut |_| {}).unwrap());
        }
        let end = json!({"type": "response.completed", "response": {"usage": {
            "input_tokens": 9, "input_tokens_details": {"cached_tokens": 4}, "output_tokens": 3}}});
        assert!(event(&mut t, &mut items, &end, &mut |_| {}).unwrap());
        let t = finish(Wire::Responses, t, items).unwrap();
        assert_eq!((t.text.as_str(), t.think.as_str(), t.input, t.cached), ("Bakıyorum.", "Looking.", 9, 4));
        assert_eq!((t.calls[0].id.as_str(), t.calls[0].args.as_str()), ("call_1", r#"{"path":"."}"#));

        let a =
            AssistantMsg { text: t.text, calls: t.calls, raw: t.raw, by: "p".into(), ..Default::default() };
        let messages = [
            Msg::Assistant(a),
            Msg::Tool(ToolMsg { call: "call_1".into(), content: "a.txt".into(), ..Default::default() }),
        ];
        let mut p = Provider { id: "p".into(), ..Default::default() };
        let input = |p: &Provider| {
            let tools = [json!({"name": "x", "parameters": {}})];
            let (messages, tools) = (&messages[..], &tools[..]);
            body(&Request {
                provider: p,
                model: "m",
                effort: "high",
                max_tokens: 1,
                system: "s",
                messages,
                tools,
                patience: 0,
            })
        };
        let b = input(&p);
        assert_eq!((&b["input"][0], &b["input"][1]), (&reasoning, &call));
        assert_eq!(b["input"][2]["output"][0]["text"], "a.txt");
        assert_eq!((&b["store"], &b["tools"][0]["strict"]), (&json!(false), &json!(false)));
        // Another provider sees what was said and done, but not the thoughts.
        p.id = "other".into();
        let b = input(&p);
        assert!(!b.to_string().contains("SECRET"));
        assert_eq!(
            (&b["input"][0]["content"], &b["input"][1]["call_id"]),
            (&json!("Bakıyorum."), &json!("call_1"))
        );
    }

    #[test]
    fn reads_answers_that_do_not_stream() {
        let v = json!({"output": [{"type": "message", "content": [{"type": "output_text", "text": "Merhaba"}]}],
            "usage": {"input_tokens": 2, "output_tokens": 1}});
        let (mut t, mut items) = (Turn::default(), vec![]);
        for e in whole(v) {
            event(&mut t, &mut items, &e, &mut |_| {}).unwrap();
        }
        assert_eq!((t.text.as_str(), t.input, items.len()), ("Merhaba", 2, 1));
    }
}
