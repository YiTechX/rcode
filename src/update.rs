//! New versions, from the releases of RCode on GitHub.
//!
//! A downloaded program only replaces the running one if its checksum is the one GitHub names and it
//! starts and says that it is the new version. The old program stays beside it until the next start,
//! so the change applies when RCode is opened again.
use crate::{msg, App};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

const LATEST: &str = "https://api.github.com/repos/YiTechX/rcode/releases/latest";
const EVERY: Duration = Duration::from_secs(12 * 3600);
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    /// The newer version, if there is one.
    pub version: Option<String>,
    /// Its page, for those who install it by hand.
    pub page: String,
    /// It has replaced the program and applies at the next start.
    pub installed: bool,
    pub busy: bool,
    /// Why it could not be installed.
    pub error: String,
}

#[derive(Debug)]
struct Release {
    version: String,
    page: String,
    /// Address and SHA-256 of the archive for this system.
    file: Option<(String, String)>,
}

fn number(v: &str) -> Option<[u64; 3]> {
    let mut parts = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let n = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(n)
}

/// Name of the archive of a release for this system, as `scripts/pack.sh` makes it.
fn archive(version: &str) -> Option<String> {
    let (system, end) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => ("windows-x64", "zip"),
        ("linux", "x86_64") => ("linux-x64", "tar.gz"),
        ("macos", "x86_64") => ("macos-x64", "tar.gz"),
        ("macos", "aarch64") => ("macos-arm64", "tar.gz"),
        _ => return None,
    };
    Some(format!("rcode-{version}-{system}.{end}"))
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent("rcode").timeout(Duration::from_secs(120)).build()?)
}

async fn latest(url: &str) -> Result<Option<Release>> {
    let r = client()?.get(url).send().await?;
    // No release yet.
    if r.status().as_u16() == 404 {
        return Ok(None);
    }
    let v: Value = r.error_for_status()?.json().await?;
    let tag = v["tag_name"].as_str().unwrap_or("");
    let version = tag.trim_start_matches('v').to_string();
    if number(&version) <= number(CURRENT) {
        return Ok(None);
    }
    let wanted = archive(&version);
    let asset =
        v["assets"].as_array().into_iter().flatten().find(|a| a["name"].as_str() == wanted.as_deref());
    let file = asset.and_then(|a| {
        let sum = a["digest"].as_str()?.strip_prefix("sha256:")?;
        Some((a["browser_download_url"].as_str()?.to_string(), sum.to_lowercase()))
    });
    Ok(Some(Release { version, page: v["html_url"].as_str().unwrap_or("").to_string(), file }))
}

/// Looks for a newer version and, if wanted, puts it in the place of `program`.
pub async fn check(app: &App, install: bool) -> Result<()> {
    check_at(app, install, LATEST, &std::env::current_exe()?).await
}

async fn check_at(app: &App, install: bool, url: &str, program: &Path) -> Result<()> {
    {
        let mut s = app.update.lock().unwrap();
        if s.busy || s.installed {
            return Ok(());
        }
        s.busy = true;
    }
    let found = latest(url).await;
    let mut next = app.update.lock().unwrap().clone();
    next.busy = false;
    let release = match found {
        Ok(r) => r,
        Err(e) => {
            app.update.lock().unwrap().busy = false;
            return Err(e);
        }
    };
    next.version = release.as_ref().map(|r| r.version.clone());
    next.page = release.as_ref().map(|r| r.page.clone()).unwrap_or_default();
    next.error.clear();
    if let Some(r) = release.filter(|_| install) {
        match replace(&r, program).await {
            Ok(()) => next.installed = true,
            Err(e) => next.error = format!("{e:#}"),
        }
    }
    *app.update.lock().unwrap() = next;
    Ok(())
}

/// Where the program that was replaced is kept until the next start.
fn old(program: &Path) -> PathBuf {
    program.with_extension("old")
}

pub fn clean_up() {
    if let Ok(p) = std::env::current_exe() {
        let _ = std::fs::remove_file(old(&p));
    }
}

async fn replace(r: &Release, program: &Path) -> Result<()> {
    let (url, sum) = r.file.as_ref().ok_or_else(|| {
        anyhow!(msg!("Bu sistem için indirilecek dosya yok", "There is no file to download for this system"))
    })?;
    let folder = program.parent().context("No folder")?;
    // Beside the program, so that it can be moved there in one step.
    let work = folder.join(format!(".rcode-update-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&work).with_context(|| {
        msg!("RCode'un klasörüne yazılamıyor", "The folder of RCode cannot be written to")
    })?;
    let done = fetch_into(r, url, sum, program, &work).await;
    let _ = std::fs::remove_dir_all(&work);
    done
}

async fn fetch_into(r: &Release, url: &str, sum: &str, program: &Path, work: &Path) -> Result<()> {
    let bytes = client()?.get(url).send().await?.error_for_status()?.bytes().await?;
    let found = ring::digest::digest(&ring::digest::SHA256, &bytes);
    let found: String = found.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if found != sum {
        bail!(msg!("İndirilen dosya bozuk, kurulmadı", "The download is damaged and was not installed"));
    }
    let name = archive(&r.version).context("No archive")?;
    std::fs::write(work.join(&name), &bytes)?;
    // The tar of Windows reads zip archives; another tar earlier in the PATH may not.
    let tar = match std::env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => PathBuf::from(root).join("System32").join("tar.exe"),
        _ => "tar".into(),
    };
    let mut unpack = Command::new(tar);
    unpack.args(["-xf", &name]).current_dir(work);
    run(unpack).await?;
    let inside = name.trim_end_matches(".zip").trim_end_matches(".tar.gz");
    let new = work.join(inside).join(if cfg!(windows) { "rcode.exe" } else { "rcode" });
    // Windows may refuse to start an unsigned program. Then the old one stays.
    let mut try_it = Command::new(&new);
    try_it.arg("--version");
    let said = run(try_it).await?;
    if said.trim() != format!("rcode {}", r.version) {
        bail!(msg!("Yeni program çalışmadı, kurulmadı", "The new program did not run and was not installed"));
    }
    // A running program can be renamed, but not written over.
    let _ = std::fs::remove_file(old(program));
    std::fs::rename(program, old(program))?;
    if let Err(e) = std::fs::rename(&new, program) {
        std::fs::rename(old(program), program)?;
        return Err(e.into());
    }
    Ok(())
}

async fn run(mut c: Command) -> Result<String> {
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // no console window
    c.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(30), c.output()).await??;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Looks now and then while RCode is open.
pub async fn watch(app: Arc<App>) {
    clean_up();
    tokio::time::sleep(Duration::from_secs(8)).await;
    loop {
        let (look, install) = {
            let c = app.cfg.read().unwrap();
            (c.update_check, c.auto_update && !cfg!(debug_assertions))
        };
        if look {
            // Without a network the next time will do.
            let _ = check(&app, install).await;
        }
        tokio::time::sleep(EVERY).await;
    }
}

pub fn status(app: &App) -> Value {
    json!(*app.update.lock().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(number("v0.10.0") > number("0.9.9"));
        assert_eq!(number("nightly"), None);
        assert_eq!(number("1.2"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn replaces_the_program_only_if_the_download_is_right() {
        use axum::{routing::get, Json, Router};
        let t = tempfile::tempdir().unwrap();
        let name = archive("99.0.0").unwrap();
        let inside = t.path().join(name.trim_end_matches(".tar.gz"));
        std::fs::create_dir(&inside).unwrap();
        std::fs::write(inside.join("rcode"), "#!/bin/sh\necho rcode 99.0.0\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(inside.join("rcode"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let pack = std::process::Command::new("tar")
            .args(["-czf", &name])
            .arg(inside.file_name().unwrap())
            .current_dir(t.path())
            .status();
        assert!(pack.unwrap().success());
        let bytes = std::fs::read(t.path().join(&name)).unwrap();
        let sum: String = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let release = |digest: String| {
            json!({"tag_name": "v99.0.0", "html_url": "page", "assets":
                [{"name": name, "digest": digest, "browser_download_url": format!("{at}/file")}]})
        };
        let (good, bad) = (release(format!("sha256:{sum}")), release("sha256:00".into()));
        let site = Router::new()
            .route("/good", get(move || async { Json(good) }))
            .route("/bad", get(move || async { Json(bad) }))
            .route("/file", get(move || async { bytes }));
        tokio::spawn(async { axum::serve(l, site).await });

        let program = t.path().join("rcode");
        std::fs::write(&program, "old").unwrap();
        let app = App::new(t.path().into(), Config::default(), reqwest::Client::new(), String::new(), 0);
        check_at(&app, true, &format!("{at}/bad"), &program).await.unwrap();
        assert!(!app.update.lock().unwrap().installed && !app.update.lock().unwrap().error.is_empty());
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "old");
        check_at(&app, false, &format!("{at}/good"), &program).await.unwrap();
        assert_eq!(app.update.lock().unwrap().version.as_deref(), Some("99.0.0"));
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "old");
        check_at(&app, true, &format!("{at}/good"), &program).await.unwrap();
        assert!(app.update.lock().unwrap().installed);
        assert!(std::fs::read_to_string(&program).unwrap().contains("99.0.0"));
        assert_eq!(std::fs::read_to_string(old(&program)).unwrap(), "old");
        // Nothing but the program and the one it replaced.
        assert!(!std::fs::read_dir(t.path()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".rcode")));
    }
}
