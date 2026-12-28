//! MCP client. Local servers talk over stdin and stdout, remote ones over HTTP ("streamable HTTP").
//! Servers start with the first task and stop when idle.
use crate::config::McpServer;
use crate::msg;
use crate::shell::{detach, kill_tree};
use crate::tools::{clip, Output};
use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

const PROTOCOL: &str = "2025-06-18";

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>;

enum Link {
    Process { tx: mpsc::UnboundedSender<Value>, pending: Pending, pid: u32 },
    Http { http: reqwest::Client, url: String, headers: HeaderMap, session: Mutex<Option<HeaderValue>> },
}

pub struct Client {
    link: Link,
    next: AtomicU64,
    /// Tool definitions under their full names, `mcp__server__tool`.
    pub tools: Vec<Value>,
    /// Full name to the name the server knows.
    names: HashMap<String, String>,
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Link::Process { pid, .. } = self.link {
            kill_tree(pid);
        }
    }
}

/// Providers accept only these characters in tool names.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// Splits a command line, respecting quotes.
pub fn split(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (vec![], String::new(), None, false);
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            (_, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn is_remote(command: &str) -> bool {
    let c = command.trim();
    c.starts_with("https://") || c.starts_with("http://")
}

fn spawn(s: &McpServer) -> Result<Link> {
    let parts = split(&s.command);
    let (exe, args) =
        parts.split_first().ok_or_else(|| anyhow!(msg!("Komut boş", "The command is empty")))?;
    let mut c = if cfg!(windows) {
        // npx and uvx are .cmd files there and cannot be started directly.
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(exe);
        c
    } else {
        tokio::process::Command::new(exe)
    };
    c.args(args)
        .envs(&s.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    detach(&mut c);
    let mut child = c.spawn().with_context(|| msg!("{exe} başlatılamadı", "Could not start {exe}"))?;
    let pid = child.id().unwrap_or(0);
    let (mut w, r) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let pending: Pending = Default::default();
    tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if w.write_all(format!("{m}\n").as_bytes()).await.is_err() || w.flush().await.is_err() {
                break;
            }
        }
    });
    let (answers, reply) = (pending.clone(), tx.clone());
    tokio::spawn(async move {
        let _child = child;
        let mut lines = BufReader::new(r).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if v.get("method").is_some() {
                // A request from the server. Only ping is supported.
                let id = &v["id"];
                if v["method"] == "ping" {
                    let _ = reply.send(json!({"jsonrpc": "2.0", "id": id, "result": {}}));
                } else if !id.is_null() {
                    let e = json!({"code": -32601, "message": "not supported"});
                    let _ = reply.send(json!({"jsonrpc": "2.0", "id": id, "error": e}));
                }
            } else if let Some(s) = v["id"].as_u64().and_then(|i| answers.lock().unwrap().remove(&i)) {
                let _ = s.send(v);
            }
        }
        answers.lock().unwrap().clear();
    });
    Ok(Link::Process { tx, pending, pid })
}

impl Client {
    pub async fn start(s: &McpServer, http: &reqwest::Client) -> Result<Client> {
        let link = if is_remote(&s.command) {
            let mut headers = HeaderMap::new();
            for (k, v) in &s.env {
                let name = HeaderName::try_from(k.as_str());
                let (Ok(name), Ok(mut v)) = (name, HeaderValue::try_from(v.as_str())) else {
                    bail!(msg!("Başlık geçersiz: {k}", "Invalid header: {k}"))
                };
                v.set_sensitive(true);
                headers.insert(name, v);
            }
            Link::Http {
                http: http.clone(),
                url: s.command.trim().into(),
                headers,
                session: Default::default(),
            }
        } else {
            spawn(s)?
        };
        let mut c = Client { link, next: 1.into(), tools: vec![], names: HashMap::new() };
        let me = json!({"name": "rcode", "version": env!("CARGO_PKG_VERSION")});
        let hello = json!({"protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": me});
        c.call("initialize", hello, 60).await?;
        c.notify("notifications/initialized").await;
        let mut cursor = Value::Null;
        loop {
            let page = if cursor.is_null() { json!({}) } else { json!({"cursor": cursor}) };
            let r = c.call("tools/list", page, 30).await?;
            for t in r["tools"].as_array().into_iter().flatten() {
                c.add_tool(&s.name, t);
            }
            cursor = r["nextCursor"].clone();
            if !cursor.is_string() || c.tools.len() > 200 {
                return Ok(c);
            }
        }
    }

    fn add_tool(&mut self, server: &str, t: &Value) {
        let Some(name) = t["name"].as_str() else { return };
        let full: String = format!("mcp__{}__{}", clean(server), clean(name)).chars().take(64).collect();
        let mut schema = t["inputSchema"].clone();
        if !schema["properties"].is_object() {
            schema = json!({"type": "object", "properties": {}});
        }
        let about = clip(t["description"].as_str().unwrap_or(name), 400);
        self.tools.push(json!({"name": full, "description": about, "parameters": schema}));
        self.names.insert(full, name.into());
    }

    async fn notify(&self, method: &str) {
        let m = json!({"jsonrpc": "2.0", "method": method});
        match &self.link {
            Link::Process { tx, .. } => {
                let _ = tx.send(m);
            }
            Link::Http { .. } => {
                let _ = self.post(&m, 20).await;
            }
        }
    }

    async fn call(&self, method: &str, params: Value, secs: u64) -> Result<Value> {
        let closed = || anyhow!(msg!("MCP sunucusu kapandı", "The MCP server closed"));
        let late = || {
            anyhow!(msg!(
                "MCP sunucusu {secs} saniyede yanıt vermedi",
                "The MCP server did not answer in {secs} seconds"
            ))
        };
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let m = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let limit = Duration::from_secs(secs);
        let v = match &self.link {
            Link::Process { tx, pending, .. } => {
                let (answer, rx) = oneshot::channel();
                pending.lock().unwrap().insert(id, answer);
                tx.send(m).map_err(|_| closed())?;
                let r = tokio::time::timeout(limit, rx).await;
                pending.lock().unwrap().remove(&id);
                r.map_err(|_| late())?.map_err(|_| closed())?
            }
            Link::Http { .. } => {
                let answer = async {
                    let r = self.post(&m, secs).await?;
                    read_answer(r, id).await
                };
                tokio::time::timeout(limit, answer).await.map_err(|_| late())??
            }
        };
        if let Some(e) = v.get("error") {
            bail!("{}", e["message"].as_str().unwrap_or("MCP error"));
        }
        Ok(v["result"].clone())
    }

    async fn post(&self, m: &Value, secs: u64) -> Result<reqwest::Response> {
        let Link::Http { http, url, headers, session } = &self.link else { bail!("not a remote server") };
        let mut rq = http
            .post(url)
            .headers(headers.clone())
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", PROTOCOL)
            .timeout(Duration::from_secs(secs))
            .json(m);
        if let Some(s) = session.lock().unwrap().clone() {
            rq = rq.header("mcp-session-id", s);
        }
        let r = rq.send().await.map_err(|e| anyhow!("{}", e.without_url()))?;
        if let Some(s) = r.headers().get("mcp-session-id") {
            *session.lock().unwrap() = Some(s.clone());
        }
        let status = r.status().as_u16();
        match status {
            200..=299 => Ok(r),
            401 | 403 => bail!(msg!(
                "Sunucu girişi reddetti ({status}). Başlıklara geçerli bir Authorization değeri ekle.",
                "The server refused access ({status}). Add a valid Authorization value to the headers."
            )),
            _ => bail!("HTTP {status}: {}", clip(r.text().await.unwrap_or_default().trim(), 200)),
        }
    }

    /// Runs a tool given by its full name.
    pub async fn run(&self, name: &str, a: &Value) -> Result<Output> {
        let n = self.names.get(name).ok_or_else(|| anyhow!("Unknown tool: {name}"))?;
        let r = self.call("tools/call", json!({"name": n, "arguments": a}), 180).await?;
        let (mut text, mut image) = (String::new(), None);
        for c in r["content"].as_array().into_iter().flatten() {
            let s = |k: &str| c[k].as_str().unwrap_or("");
            match s("type") {
                "text" => {
                    text += s("text");
                    text.push('\n');
                }
                "image" => image = Some(format!("data:{};base64,{}", s("mimeType"), s("data"))),
                "" => {}
                t => text += &format!("[{t}]\n"),
            }
        }
        if text.is_empty() && !r["structuredContent"].is_null() {
            text = r["structuredContent"].to_string();
        }
        let text = clip(text.trim_end(), 16_000);
        if r["isError"] == true {
            bail!("{text}");
        }
        let text = if text.is_empty() { "(no output)".into() } else { text };
        Ok(Output { text, meta: Value::Null, image })
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    fn alive(&self) -> bool {
        match &self.link {
            Link::Process { tx, .. } => !tx.is_closed(),
            Link::Http { .. } => true,
        }
    }
}

/// The answer is either one JSON object or an event stream that contains it.
async fn read_answer(r: reqwest::Response, id: u64) -> Result<Value> {
    let kind = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
    if !kind.contains("text/event-stream") {
        return Ok(r.json().await?);
    }
    let (mut buf, mut chunks) = (vec![], r.bytes_stream());
    while let Some(c) = chunks.next().await {
        buf.extend_from_slice(&c?);
        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else { continue };
            match serde_json::from_str::<Value>(data.trim()) {
                Ok(v) if v["id"] == id => return Ok(v),
                _ => {}
            }
        }
    }
    bail!("the server closed the stream without an answer")
}

impl crate::App {
    /// Starts the enabled servers. One that fails does not stop the task; its error is returned.
    pub async fn mcp_ready(&self) -> (Vec<Value>, Vec<String>) {
        let list: Vec<McpServer> =
            self.cfg.read().unwrap().mcp.iter().filter(|m| m.enabled).cloned().collect();
        let mut map = self.mcp.lock().await;
        map.retain(|n, c| c.alive() && list.iter().any(|m| &m.name == n));
        let missing = list.iter().filter(|m| !map.contains_key(&m.name));
        let start = missing.map(|m| async move { (m.name.clone(), Client::start(m, &self.http).await) });
        let mut errors = vec![];
        for (name, r) in futures_util::future::join_all(start).await {
            match r {
                Ok(c) => {
                    map.insert(name, Arc::new(c));
                }
                Err(e) => errors.push(format!("{name}: {e:#}")),
            }
        }
        // The order must stay the same, or prompt caches stop working.
        let tools = list.iter().filter_map(|m| map.get(&m.name)).flat_map(|c| c.tools.clone()).collect();
        (tools, errors)
    }

    pub async fn mcp_find(&self, tool: &str) -> Option<Arc<Client>> {
        self.mcp.lock().await.values().find(|c| c.has(tool)).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(command: String) -> McpServer {
        McpServer { name: "x y".into(), command, env: Default::default(), enabled: true }
    }

    #[test]
    fn splits_quotes() {
        assert_eq!(split(r#"npx -y "a b" 'c' """#), ["npx", "-y", "a b", "c", ""]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn talks_to_a_local_server() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("s.py");
        let code = r#"
import sys,json
for l in sys.stdin:
    m=json.loads(l)
    if 'id' not in m: continue
    r={'initialize':{'capabilities':{}},'tools/list':{'tools':[{'name':'add.2','description':'Adds','inputSchema':{'type':'object','properties':{'a':{'type':'integer'}}}}]}}.get(m['method'])
    if m['method']=='tools/call': r={'content':[{'type':'text','text':m['params']['name']+str(m['params']['arguments']['a']+1)}]}
    print(json.dumps({'jsonrpc':'2.0','id':m['id'],'result':r}),flush=True)
"#;
        std::fs::write(&f, code).unwrap();
        let http = reqwest::Client::new();
        let c = Client::start(&server(format!("python3 {}", f.display())), &http).await.unwrap();
        assert_eq!(c.tools[0]["name"], "mcp__x_y__add_2");
        assert_eq!(c.run("mcp__x_y__add_2", &json!({"a": 4})).await.unwrap().text, "add.25");
        assert!(Client::start(&server("no-such-command-rcode".into()), &http).await.is_err());
    }

    #[tokio::test]
    async fn talks_to_a_remote_server() {
        use axum::http::StatusCode;
        use axum::response::IntoResponse;
        async fn answer(h: HeaderMap, axum::Json(m): axum::Json<Value>) -> axum::response::Response {
            let has = |k: &str, v: &str| h.get(k).is_some_and(|x| x == v);
            if !has("authorization", "Bearer k") {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            let reply = |r: Value| json!({"jsonrpc": "2.0", "id": m["id"], "result": r});
            match m["method"].as_str().unwrap() {
                "initialize" => ([("mcp-session-id", "s1")], axum::Json(reply(json!({})))).into_response(),
                _ if !has("mcp-session-id", "s1") => StatusCode::BAD_REQUEST.into_response(),
                "tools/list" => {
                    let body = format!(
                        ": hi\ndata: {{\"method\":\"x\"}}\n\ndata: {}\n\n",
                        reply(json!({"tools": [{"name": "t"}]}))
                    );
                    ([("content-type", "text/event-stream")], body).into_response()
                }
                "tools/call" => axum::Json(reply(json!({"structuredContent": {"n": 1}}))).into_response(),
                _ => StatusCode::ACCEPTED.into_response(),
            }
        }
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        let r = axum::Router::new().route("/mcp", axum::routing::post(answer));
        tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut s = server(url);
        assert!(Client::start(&s, &http).await.is_err());
        s.env.insert("Authorization".into(), "Bearer k".into());
        let c = Client::start(&s, &http).await.unwrap();
        assert_eq!(c.run("mcp__x_y__t", &json!({})).await.unwrap().text, r#"{"n":1}"#);
    }
}
