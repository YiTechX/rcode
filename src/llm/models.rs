//! The list of models a server offers.
use super::{auth, network, refusal::explain};
use crate::config::{Kind, ModelInfo, Provider};
use crate::msg;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

/// Model ids, and whatever the provider says about size, price and image support.
pub async fn models(
    http: &reqwest::Client,
    p: &Provider,
) -> Result<(Vec<String>, BTreeMap<String, ModelInfo>)> {
    let url = p.url(if p.kind == Kind::Anthropic { "models?limit=1000" } else { "models" });
    let r = auth(p, http.get(url)).timeout(Duration::from_secs(25)).send().await.map_err(network)?;
    let status = r.status();
    let body = r.text().await.map_err(network)?;
    if !status.is_success() {
        bail!(explain(status.as_u16(), &body));
    }
    if p.host() == "openrouter.ai" {
        // Its list is public and says nothing about the key.
        let r =
            auth(p, http.get(p.url("key"))).timeout(Duration::from_secs(25)).send().await.map_err(network)?;
        let status = r.status().as_u16();
        if status >= 400 {
            bail!(explain(status, &r.text().await.unwrap_or_default()));
        }
    }
    let v: Value = serde_json::from_str(&body).map_err(|_| {
        anyhow!(msg!(
            "Bu adreste bir model hizmeti bulunamadı. Adresin tamamını hizmetin belgesinden kopyala.",
            "There is no model service at this address. Copy the full address from the documentation of the service."
        ))
    })?;
    let list = v["data"].as_array().or(v["models"].as_array()).or(v.as_array());
    let list = list.ok_or_else(|| anyhow!(msg!("Model listesi bulunamadı", "No model list found")))?;
    let mut ids = vec![];
    let mut info = BTreeMap::new();
    for m in list {
        let Some(id) = m["id"].as_str().or(m["name"].as_str()) else { continue };
        let id = id.trim_start_matches("models/").to_string();
        let i = model_info(m);
        if i != ModelInfo::default() {
            info.insert(id.clone(), i);
        }
        ids.push(id);
    }
    ids.sort();
    ids.dedup();
    Ok((ids, info))
}

fn model_info(m: &Value) -> ModelInfo {
    let context = ["context_length", "context_window", "max_context_length", "max_input_tokens"]
        .iter()
        .find_map(|k| m[*k].as_u64())
        .unwrap_or(0);
    // Prices come as dollars per token, usually as text.
    let price = |k: &str| {
        let v = &m["pricing"][k];
        let n = v.as_f64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0.0);
        if n > 0.0 && n < 0.01 {
            (n * 1e6 * 10_000.0).round() / 10_000.0
        } else {
            0.0
        }
    };
    let vision = m["architecture"]["input_modalities"].as_array().map(|a| a.iter().any(|x| x == "image"));
    ModelInfo { context, input: price("prompt"), output: price("completion"), vision }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_model_details() {
        let m = json!({"id":"a","context_length":200000,"pricing":{"prompt":"0.000003","completion":"0.000015"},
            "architecture":{"input_modalities":["text","image"]}});
        let i = ModelInfo { context: 200_000, input: 3.0, output: 15.0, vision: Some(true) };
        assert_eq!(model_info(&m), i);
        assert_eq!(model_info(&json!({"id":"b","pricing":{"prompt":"-1"}})), ModelInfo::default());
    }
}
