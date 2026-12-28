//! Command line: options, and running one task in the terminal without a window (`-p`).
use crate::config::ModelRef;
use crate::policy::{canon, Mode};
use crate::session::{now, Data, Decision, Session};
use crate::tools::clip;
use crate::{agent, background, msg, shell, App};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};

pub struct Options {
    pub folder: Option<PathBuf>,
    pub port: u16,
    pub open: bool,
    pub prompt: Option<String>,
    pub mode: Option<Mode>,
    pub model: Option<String>,
    pub json: bool,
}

fn help() -> String {
    msg!(
        "rcode [KLASÖR] [seçenekler]

  -p, --prompt GÖREV   pencere açmadan terminalde çalış; /düzelt gibi komutlar da olur
  --mode MOD           plan, safe, sandbox, turbo veya full
  --model MODEL        model adı veya sağlayıcı/model
  --json               -p ile: her olayı bir JSON satırı olarak yaz
  --port N             bağlantı noktası (varsayılan 4517)
  --no-open            pencere açma, yalnızca adresi yazdır
  -h, --help           bu yardım
  -V, --version        sürüm

Ortam değişkenleri:
  RCODE_HOME           ayar klasörü
  RCODE_BROWSER        Chrome, Edge veya Chromium yolu",
        "rcode [FOLDER] [options]

  -p, --prompt TASK    run in the terminal without a window; commands such as /fix work too
  --mode MODE          plan, safe, sandbox, turbo or full
  --model MODEL        model name, or provider/model
  --json               with -p: print every event as a line of JSON
  --port N             port (default 4517)
  --no-open            do not open a window, only print the address
  -h, --help           this help
  -V, --version        version

Environment:
  RCODE_HOME           settings folder
  RCODE_BROWSER        path of Chrome, Edge or Chromium"
    )
}

/// Reads the options. `None` means that help or the version was printed.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Option<Options>> {
    let mut o =
        Options { folder: None, port: 4517, open: true, prompt: None, mode: None, model: None, json: false };
    let mut args = args;
    while let Some(a) = args.next() {
        let mut value =
            || args.next().ok_or_else(|| anyhow!(msg!("{a} bir değer ister", "{a} needs a value")));
        match a.as_str() {
            "-h" | "--help" => {
                println!("{}", help());
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("rcode {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--no-open" => o.open = false,
            "--json" => o.json = true,
            "-p" | "--prompt" => o.prompt = Some(value()?),
            "--model" => o.model = Some(value()?),
            "--mode" => {
                let v = value()?;
                o.mode = Some(
                    Mode::parse(&v)
                        .ok_or_else(|| anyhow!(msg!("Bilinmeyen mod: {v}", "Unknown mode: {v}")))?,
                );
            }
            "--port" => {
                let v = value()?;
                o.port = v
                    .parse()
                    .map_err(|_| anyhow!(msg!("Geçersiz bağlantı noktası: {v}", "Invalid port: {v}")))?;
            }
            a if a.starts_with('-') => {
                bail!("{}: {a}\n\n{}", msg!("Bilinmeyen seçenek", "Unknown option"), help())
            }
            p => {
                let folder = canon(p.as_ref());
                o.folder = Some(
                    folder.map_err(|_| anyhow!(msg!("Klasör bulunamadı: {p}", "Folder not found: {p}")))?,
                );
            }
        }
    }
    Ok(Some(o))
}

/// Finds "model" or "provider/model" among the saved providers. Model names may contain slashes.
fn find_model(app: &App, wanted: &str) -> Result<ModelRef> {
    let cfg = app.cfg.read().unwrap();
    for p in &cfg.providers {
        let own = [&p.name, &p.id].iter().find_map(|n| wanted.strip_prefix(n.as_str())?.strip_prefix('/'));
        if let Some(m) = own {
            return Ok((p.id.clone(), m.into()));
        }
    }
    let p = cfg.providers.iter().find(|p| p.models.iter().any(|m| m == wanted));
    let p = p.ok_or_else(|| anyhow!(msg!("Model bulunamadı: {wanted}", "Model not found: {wanted}")))?;
    Ok((p.id.clone(), wanted.into()))
}

/// Runs one task and prints what happens. Answers go to stdout, everything else to stderr.
pub async fn run(app: Arc<App>, o: Options, prompt: String) -> Result<()> {
    let (mode, mut chosen) = {
        let c = app.cfg.read().unwrap();
        (o.mode.unwrap_or(c.mode), (c.provider.clone(), c.model.clone()))
    };
    if let Some(m) = &o.model {
        chosen = find_model(&app, m)?;
    }
    if chosen.1.is_empty() {
        bail!(msg!(
            "Önce `rcode` ile pencereyi açıp Ayarlar'dan bir sağlayıcı ekle.",
            "Open the window with `rcode` first and add a provider in Settings."
        ));
    }
    if mode == Mode::Full {
        eprintln!(
            "{}",
            msg!("Tam erişim: komutlar sorulmadan çalışacak.", "Full access: commands run without asking.")
        );
    }
    let ws = o.folder.map_or_else(|| canon(&std::env::current_dir()?), Ok)?;
    let s = Arc::new(Session::new(Data {
        id: uuid::Uuid::new_v4().simple().to_string(),
        workspace: ws.to_string_lossy().into(),
        mode,
        provider: chosen.0,
        model: chosen.1,
        created: now(),
        ..Default::default()
    }));
    let mut rx = app.tx.subscribe();
    agent::send(&app, &s, &prompt, vec![], vec![]).await?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let (mut failed, mut waiting) = (false, false);
    loop {
        use tokio::sync::broadcast::error::RecvError;
        let raw = tokio::select! {
            r = rx.recv() => match r {
                Ok(r) => r,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
            _ = tokio::signal::ctrl_c() => {
                if let Some(c) = &*s.running.lock().unwrap() {
                    c.cancel();
                }
                failed = true;
                continue;
            }
        };
        let e: Value = serde_json::from_str(&raw)?;
        let kind = e["t"].as_str().unwrap_or("");
        if o.json && !matches!(kind, "delta" | "wait") {
            println!("{raw}");
        }
        failed |= e["msg"]["role"] == "error";
        match kind {
            "approval" => {
                let d = decide(&e["card"], &mut lines).await?;
                if let Some((_, tx)) =
                    s.approvals.lock().unwrap().remove(e["card"]["id"].as_str().unwrap_or(""))
                {
                    let _ = tx.send(d);
                }
            }
            "end" => break,
            _ if o.json => {}
            "delta" if e["k"] == "text" => {
                print!("{}", e["v"].as_str().unwrap_or(""));
                let _ = std::io::stdout().flush();
            }
            "status" => eprintln!("  {}", e["v"].as_str().unwrap_or("")),
            // Comes every second; the first one says it all.
            "wait" => {
                let text = e["v"].as_str().unwrap_or("");
                if !waiting && !text.is_empty() {
                    eprintln!("  {text}");
                }
                waiting = !text.is_empty();
            }
            "msg" => print_message(&e["msg"]),
            _ => {}
        }
    }
    if !o.json {
        let (i, n) = s.data.lock().unwrap().tokens;
        eprintln!("\n{}", msg!("{i} giriş, {n} çıkış belirteci", "{i} input, {n} output tokens"));
    }
    for pid in background::running(&app, None) {
        shell::kill_tree(pid);
    }
    app.mcp.lock().await.clear();
    if failed {
        std::process::exit(1);
    }
    Ok(())
}

fn print_message(m: &Value) {
    let text = m["text"].as_str().unwrap_or("");
    match m["role"].as_str().unwrap_or("") {
        "assistant" => {
            if !text.is_empty() {
                println!();
            }
            for c in m["calls"].as_array().into_iter().flatten() {
                let a: Value =
                    c["args"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
                const KEYS: &[&str] = &[
                    "command", "path", "pattern", "url", "query", "task", "question", "text", "key", "name",
                ];
                let what = KEYS.iter().find_map(|k| a[*k].as_str()).unwrap_or("");
                let line = clip(what.lines().next().unwrap_or(""), 100);
                eprintln!("  {} {line}", c["name"].as_str().unwrap_or(""));
            }
        }
        "tool" if m["ok"] == false => eprintln!("  ! {}", clip(m["content"].as_str().unwrap_or(""), 300)),
        "user" if m["auto"] == true => eprintln!("  > {}", clip(text, 600)),
        "note" => eprintln!("  {text}"),
        "error" => eprintln!("{}: {text}", msg!("Hata", "Error")),
        _ => {}
    }
}

type Lines = tokio::io::Lines<BufReader<tokio::io::Stdin>>;

/// Asks in the terminal. Without one the answer is no, rather than a silent yes.
async fn decide(card: &Value, lines: &mut Lines) -> Result<Decision> {
    let get = |k: &str| card[k].as_str().unwrap_or("");
    if !std::io::stdin().is_terminal() {
        return Ok(Decision::Deny("No terminal is attached to approve this.".into()));
    }
    if card["tool"] == "ask_user" {
        eprintln!("\n{}", get("title"));
        let options: Vec<&str> =
            card["options"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        for (i, o) in options.iter().enumerate() {
            eprintln!("  {}. {o}", i + 1);
        }
        eprint!("> ");
        let line = lines.next_line().await?.unwrap_or_default();
        let picked = line.trim().parse::<usize>().ok().and_then(|n| options.get(n.wrapping_sub(1)));
        return Ok(Decision::Answer(picked.map_or(line, |o| o.to_string())));
    }
    eprintln!("\n{}: {}\n{}", get("why"), get("title"), clip(get("detail"), 2000));
    eprint!(
        "{} ",
        msg!("İzin ver? [e = evet, h = hep, Enter = hayır]", "Allow? [y = yes, a = always, Enter = no]")
    );
    let line = lines.next_line().await?.unwrap_or_default().trim().to_lowercase();
    Ok(match line.as_str() {
        "e" | "y" => Decision::Once,
        "h" | "a" => Decision::Always,
        _ => Decision::Deny(String::new()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Option<Options>> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn options() {
        let o = read(&[".", "-p", "do it", "--mode", "turbo", "--model", "a/b", "--json"]).unwrap().unwrap();
        assert!(o.folder.is_some() && o.json && o.open);
        assert_eq!(
            (o.prompt.as_deref(), o.mode, o.model.as_deref()),
            (Some("do it"), Some(Mode::Turbo), Some("a/b"))
        );
        assert!(read(&["--port", "x"]).is_err() && read(&["-p"]).is_err());
        assert!(read(&["--nope"]).is_err() && read(&["/no/such/folder"]).is_err());
    }
}
