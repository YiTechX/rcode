//! Files of a task to look at and to pass on: pictures, sound and video for the window, the project as
//! a zip archive, and a conversation as a page.
use super::workspace::inside;
use super::{fail, Fail, R, S};
use crate::{config, msg, preview, tools, window, App};
use anyhow::{bail, Context, Result};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

pub fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/sessions/:id/raw", get(raw))
        .route("/sessions/:id/about", get(about))
        .route("/sessions/:id/zip", post(archive))
        .route("/sessions/:id/page", post(page))
}

/// Sort of a file that the window can show or play itself. Pages and drawings with scripts are not
/// among them: under the address of the window they would have its rights.
pub fn media(kind: &'static str) -> Option<&'static str> {
    match kind.split_once('/')? {
        ("image", "svg+xml") => None,
        (sort @ ("image" | "audio" | "video"), _) => Some(sort),
        ("application", "pdf") => Some("pdf"),
        _ => None,
    }
}

type Params = Query<HashMap<String, String>>;

async fn raw(
    State(app): S,
    Path(id): Path<String>,
    Query(q): Params,
    h: HeaderMap,
) -> Result<Response, Fail> {
    let p = inside(&app, &app.session(&id)?.folder(), q.get("path").map_or("", String::as_str))?;
    let kind = preview::kind(&p);
    if !matches!(media(kind), Some("image" | "audio" | "video")) {
        return Err(Fail(StatusCode::UNSUPPORTED_MEDIA_TYPE, String::new()));
    }
    Ok(preview::send(&p, kind, &h, true).await?)
}

async fn about(State(app): S, Path(id): Path<String>, Query(q): Params) -> R {
    let p = inside(&app, &app.session(&id)?.folder(), q.get("path").map_or("", String::as_str))?;
    let m = std::fs::metadata(&p)?;
    if !m.is_file() {
        return fail(msg!("Bu bir dosya değil", "This is not a file"));
    }
    Ok(Json(json!({"size": m.len(), "media": media(preview::kind(&p))})))
}

// ---------- passing on ----------

/// A new name in the folder for downloads, or in the home folder if there is none.
fn target(name: &str, end: &str) -> Result<PathBuf> {
    let home = config::home().context("No home folder")?;
    let dir = Some(home.join("Downloads")).filter(|d| d.is_dir()).unwrap_or(home);
    let name: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '-' })
        .take(60)
        .collect();
    let name = match name.trim_matches([' ', '.', '-']) {
        "" => "rcode",
        n => n,
    };
    let free = (1..1000).map(|n| match n {
        1 => dir.join(format!("{name}.{end}")),
        _ => dir.join(format!("{name} ({n}).{end}")),
    });
    free.into_iter().find(|p| !p.exists()).context("No free name")
}

#[derive(Deserialize)]
struct Page {
    name: String,
    text: String,
}

async fn page(State(app): S, Path(id): Path<String>, Json(b): Json<Page>) -> R {
    app.session(&id)?;
    let p = target(&b.name, "html")?;
    std::fs::write(&p, b.text)?;
    // It is there, even if no file manager opens.
    let _ = window::reveal(&p);
    Ok(Json(json!({"path": p})))
}

async fn archive(State(app): S, Path(id): Path<String>) -> R {
    let ws = app.session(&id)?.folder();
    let done = tokio::task::spawn_blocking(move || -> Result<_> {
        let name = ws.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let p = target(&name, "zip")?;
        // Links could lead out of the folder, so they are left out.
        let files = tools::walk(&ws).build().flatten().filter(|e| e.file_type().is_some_and(|t| t.is_file()));
        let (mut list, mut kept) = (vec![], 0);
        for e in files {
            match secret(&e.file_name().to_string_lossy()) {
                true => kept += 1,
                false => list.push((
                    format!("{name}/{}", tools::show(&ws, e.path()).replace('\\', "/")),
                    e.into_path(),
                )),
            }
        }
        let made = zip(BufWriter::new(File::create(&p)?), &list);
        if made.is_err() {
            let _ = std::fs::remove_file(&p);
        }
        made?;
        Ok((p, list.len(), kept))
    });
    let (p, files, kept) = done.await??;
    let _ = window::reveal(&p);
    Ok(Json(json!({"path": p, "files": files, "kept": kept})))
}

/// Files that usually hold keys and passwords. They are never packed.
fn secret(name: &str) -> bool {
    let n = name.to_lowercase();
    let example = ["example", "sample", "template"].iter().any(|e| n.ends_with(e));
    (n == ".env" || n.starts_with(".env.")) && !example
        || [".pem", ".key", ".p12", ".pfx", ".keystore"].iter().any(|e| n.ends_with(e))
        || n.starts_with("id_rsa")
        || n.starts_with("id_ed25519")
        || [".npmrc", ".netrc", "credentials.json"].contains(&n.as_str())
}

/// Writes files as they are into a zip archive. Older readers stop at 4 GB, so this does too.
fn zip(mut out: impl Write, files: &[(String, PathBuf)]) -> Result<()> {
    let (mut index, mut at) = (vec![], 0u64);
    if files.len() > 65_000 {
        bail!(msg!("Çok fazla dosya var", "There are too many files"));
    }
    for (name, path) in files {
        let mut data = vec![];
        File::open(path)?.read_to_end(&mut data)?;
        if at + data.len() as u64 > 2_000_000_000 {
            bail!(msg!(
                "Proje zip için çok büyük (en fazla 2 GB)",
                "The project is too large for a zip (at most 2 GB)"
            ));
        }
        let (size, sum) = (data.len() as u32, crc(&data));
        // Version 2.0, names in UTF-8, not compressed, 1 January 1980.
        let mut head = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0];
        for n in [sum, size, size] {
            head.extend(n.to_le_bytes());
        }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        out.write_all(b"PK\x03\x04")?;
        out.write_all(&head)?;
        out.write_all(name.as_bytes())?;
        out.write_all(&data)?;
        index.extend(b"PK\x01\x02\x14\x00");
        index.extend(&head);
        index.extend([0; 10]);
        index.extend((at as u32).to_le_bytes());
        index.extend(name.as_bytes());
        at += 4 + head.len() as u64 + name.len() as u64 + data.len() as u64;
    }
    out.write_all(&index)?;
    out.write_all(b"PK\x05\x06\0\0\0\0")?;
    let n = (files.len() as u16).to_le_bytes();
    out.write_all(&[n, n].concat())?;
    out.write_all(&(index.len() as u32).to_le_bytes())?;
    out.write_all(&(at as u32).to_le_bytes())?;
    out.write_all(&[0, 0])?;
    Ok(out.flush()?)
}

/// Checksum of the zip format.
fn crc(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let (mut t, mut i) = ([0; 256], 0);
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 {
                c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !data.iter().fold(!0, |c, b| TABLE[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives() {
        assert_eq!(crc(b"123456789"), 0xCBF4_3926);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a");
        std::fs::write(&p, "hello").unwrap();
        let mut out = vec![];
        zip(&mut out, &[("p/ş.txt".into(), p.clone()), ("p/b".into(), p)]).unwrap();
        // The end points at the index, and the index at the second file.
        let n = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        let index = n(out.len() - 6);
        assert_eq!(&out[index..index + 4], b"PK\x01\x02");
        assert_eq!(&out[index + n(out.len() - 10)..][..4], b"PK\x05\x06");
        let second = n(index + 46 + "p/ş.txt".len() + 42);
        assert_eq!(&out[second..second + 4], b"PK\x03\x04");
        assert!(out[second..].starts_with(b"PK\x03\x04") && out[second + 30..].starts_with(b"p/bhello"));
    }

    #[test]
    fn keys_stay_at_home() {
        for n in [".env", ".env.local", "server.pem", "id_rsa", ".npmrc"] {
            assert!(secret(n), "{n}");
        }
        for n in [".env.example", "env.js", "keyboard.js", "index.html"] {
            assert!(!secret(n), "{n}");
        }
    }

    #[test]
    fn only_harmless_kinds_are_shown_under_our_address() {
        assert_eq!(media("video/mp4"), Some("video"));
        for k in ["text/html; charset=utf-8", "image/svg+xml", "text/javascript; charset=utf-8"] {
            assert_eq!(media(k), None);
        }
    }
}
