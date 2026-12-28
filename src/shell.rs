//! Running commands: process handling, the sandbox and trimming of output.
use crate::App;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How a command may run.
#[derive(Clone, Copy, PartialEq)]
pub enum Access {
    /// No network, writes only inside the workspace, folders with credentials hidden.
    Sandbox,
    /// Like the user's shell, but without environment variables that look like secrets.
    Normal,
    /// Exactly like the user's shell.
    Full,
}

/// Whether the sandbox really works on this machine, tested once.
pub fn sandbox_available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let mut c;
        if cfg!(target_os = "linux") {
            c = std::process::Command::new("bwrap");
            c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--unshare-all", "true"]);
        } else if cfg!(target_os = "macos") {
            c = std::process::Command::new("sandbox-exec");
            c.args(["-p", "(version 1)(allow default)", "/usr/bin/true"]);
        } else {
            return false;
        }
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c.status().is_ok_and(|s| s.success())
    })
}

/// Folders with credentials that exist on this machine.
fn secret_dirs(app: &App) -> Vec<PathBuf> {
    let home = crate::config::home().unwrap_or_default();
    [".ssh", ".aws", ".gnupg", ".kube", ".docker", ".config/gh", ".config/gcloud"]
        .iter()
        .map(|d| home.join(d))
        .chain([app.dir.clone()])
        .filter(|p| p.is_dir())
        .collect()
}

fn looks_secret(name: &str) -> bool {
    let n = name.to_uppercase();
    ["KEY", "SECRET", "TOKEN", "PASSWORD", "PASSWD", "CREDENTIAL"].iter().any(|s| n.contains(s))
}

/// Profile for macOS `sandbox-exec`.
fn seatbelt(ws: &Path, hidden: &[PathBuf]) -> String {
    let q = |p: &Path| format!("\"{}\"", p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""));
    let mut s = format!(
        "(version 1)(allow default)(deny network*)(deny file-write*)\
         (allow file-write* (subpath {}) (subpath \"/private/tmp\") (subpath \"/private/var/folders\") (literal \"/dev/null\"))\
         (deny file-write* (subpath {}) (literal {}))",
        q(ws),
        q(&ws.join(".git/hooks")),
        q(&ws.join(".git/config")),
    );
    for p in hidden {
        s += &format!("(deny file-read* file-write* (subpath {}))", q(p));
    }
    s
}

/// PowerShell alone would report success for a program that failed. The exit code is that of the last
/// command, as in other shells. A program may write to stderr and still succeed, so its code counts first.
fn powershell(cmd: &str) -> String {
    format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8\n{cmd}\n\
         if ($?) {{ exit 0 }} elseif ($null -ne $LASTEXITCODE) {{ exit $LASTEXITCODE }} else {{ exit 1 }}"
    )
}

pub fn build(app: &App, ws: &Path, cwd: &Path, cmd: &str, access: Access) -> Command {
    let mut c;
    if access == Access::Sandbox && cfg!(target_os = "macos") {
        c = Command::new("sandbox-exec");
        c.arg("-p").arg(seatbelt(ws, &secret_dirs(app))).args(["sh", "-c", cmd]);
    } else if access == Access::Sandbox {
        c = Command::new("bwrap");
        c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp"]);
        c.arg("--bind").arg(ws).arg(ws);
        // A writable hook would be a way to run code outside the sandbox later.
        for g in [".git/hooks", ".git/config"] {
            let p = ws.join(g);
            if p.exists() {
                c.arg("--ro-bind").arg(&p).arg(&p);
            }
        }
        for p in secret_dirs(app) {
            c.arg("--tmpfs").arg(p);
        }
        c.args(["--unshare-all", "--die-with-parent", "--new-session", "--chdir"]);
        c.arg(cwd).args(["sh", "-c", cmd]);
    } else if cfg!(windows) {
        c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"])
            .arg(powershell(cmd));
    } else {
        c = Command::new("sh");
        c.args(["-c", cmd]);
    }
    c.current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.env("PAGER", "cat").env("GIT_PAGER", "cat").env("GIT_TERMINAL_PROMPT", "0").env("NO_COLOR", "1");
    // Python keeps what it prints to itself for a long time if nobody seems to be watching.
    c.env("PYTHONUNBUFFERED", "1");
    if access != Access::Full {
        for (k, _) in std::env::vars_os() {
            if looks_secret(&k.to_string_lossy()) {
                c.env_remove(k);
            }
        }
    }
    detach(&mut c);
    c
}

/// Own process group, so that children can be stopped together. No console window on Windows.
pub fn detach(c: &mut Command) {
    #[cfg(unix)]
    c.process_group(0);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    #[cfg(not(any(unix, windows)))]
    let _ = c;
}

/// Stops a process together with its children.
pub fn kill_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(unix)]
    // SAFETY: a plain system call. The pid belongs to a process group created by `detach`.
    unsafe {
        libc::killpg(pid as i32, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .creation_flags(0x0800_0000)
            .output();
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum End {
    /// Finished; `None` if a signal ended it.
    Exit(Option<i32>),
    Timeout,
    Cancelled,
}

/// A running command whose output is being collected.
pub struct Proc {
    pub pid: u32,
    child: Child,
    rx: mpsc::Receiver<Vec<u8>>,
    out: Vec<u8>,
    /// Bytes of a character that has not arrived completely yet.
    partial: Vec<u8>,
}

impl Proc {
    pub fn spawn(mut c: Command) -> Result<Proc> {
        let mut child = c.spawn().context("Could not start the shell")?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>(64);
        fn read(mut r: impl AsyncReadExt + Unpin + Send + 'static, tx: mpsc::Sender<Vec<u8>>) {
            tokio::spawn(async move {
                let mut b = vec![0; 8192];
                while let Ok(n) = r.read(&mut b).await {
                    if n == 0 || tx.send(b[..n].to_vec()).await.is_err() {
                        break;
                    }
                }
            });
        }
        read(child.stdout.take().expect("piped"), tx.clone());
        read(child.stderr.take().expect("piped"), tx);
        Ok(Proc { pid: child.id().unwrap_or(0), child, rx, out: vec![], partial: vec![] })
    }

    /// Collects output until the command ends, the time is up or the task is stopped.
    /// The process keeps running after `Timeout`; it is killed after `Cancelled`.
    pub async fn wait(
        &mut self,
        limit: Duration,
        cancel: &CancellationToken,
        on: &mut (dyn FnMut(String) + Send),
    ) -> Result<End> {
        let deadline = tokio::time::Instant::now() + limit;
        let mut open = true;
        let mut exit = None;
        loop {
            if let (false, Some(code)) = (open, exit) {
                return Ok(End::Exit(code));
            }
            tokio::select! {
                c = self.rx.recv(), if open => match c {
                    Some(c) => self.push(c, on),
                    None => open = false,
                },
                st = self.child.wait(), if exit.is_none() => exit = Some(st?.code()),
                // The shell is done but something it left behind keeps the pipe open.
                _ = tokio::time::sleep(Duration::from_millis(400)), if exit.is_some() => open = false,
                _ = tokio::time::sleep_until(deadline) => return Ok(End::Timeout),
                _ = cancel.cancelled() => {
                    kill_tree(self.pid);
                    return Ok(End::Cancelled);
                }
            }
        }
    }

    fn push(&mut self, chunk: Vec<u8>, on: &mut (dyn FnMut(String) + Send)) {
        self.partial.extend_from_slice(&chunk);
        let end = match std::str::from_utf8(&self.partial) {
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => self.partial.len(),
        };
        let whole: Vec<u8> = self.partial.drain(..end).collect();
        on(strip_ansi(&String::from_utf8_lossy(&whole)));
        self.out.extend(chunk);
        if self.out.len() > 4_000_000 {
            self.out.drain(100_000..2_100_000);
        }
    }

    pub fn text(&self) -> String {
        strip_ansi(&String::from_utf8_lossy(&self.out))
    }

    /// Passes on what a background process prints until it ends, and returns its exit code. Nothing is
    /// collected here.
    pub async fn follow(mut self, on: &mut (dyn FnMut(&str) + Send)) -> Option<i32> {
        let mut text = |s: String| on(&s);
        let code = loop {
            tokio::select! {
                Some(c) = self.rx.recv() => self.push(c, &mut text),
                st = self.child.wait() => break st.ok().and_then(|s| s.code()),
            }
            self.out.clear();
        };
        // Its last words may still be on the way.
        while let Ok(Some(c)) = tokio::time::timeout(Duration::from_millis(200), self.rx.recv()).await {
            self.push(c, &mut text);
        }
        code
    }
}

pub fn strip_ansi(s: &str) -> String {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    let r = R.get_or_init(|| {
        regex::Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07|\r(?:\n)?").expect("regex")
    });
    r.replace_all(s, |c: &regex::Captures| if c[0].starts_with('\r') { "\n" } else { "" }).into()
}

/// Shortens output for the model: repeated lines become one, and only the start and end of long text stay.
pub fn squeeze(s: &str, max: usize) -> String {
    let mut o = String::new();
    let (mut last, mut repeated) = (None, 0usize);
    for l in s.lines().map(str::trim_end).chain([""]) {
        if last == Some(l) {
            repeated += 1;
            continue;
        }
        if repeated > 0 {
            if last != Some("") {
                o += &format!("[repeated {repeated} more times]\n");
            }
            repeated = 0;
        }
        o += l;
        o.push('\n');
        last = Some(l);
    }
    let s = o.trim_end();
    let n = s.chars().count();
    if n <= max {
        return s.into();
    }
    // Errors tend to be at the end.
    let (head, tail) = (max / 4, max * 7 / 10);
    let start: String = s.chars().take(head).collect();
    let end: String = s.chars().skip(n - tail).collect();
    format!("{start}\n[{} characters omitted]\n{end}", n - head - tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squeeze_collapses_and_caps() {
        assert_eq!(squeeze("a\nb\nb\nb\nc", 100), "a\nb\n[repeated 2 more times]\nc");
        let long: String = (0..9000).map(|i| format!("{i}\n")).collect();
        let r = squeeze(&long, 10_000);
        assert!(r.len() < 10_000 && r.starts_with("0\n") && r.ends_with("8999"));
    }

    #[test]
    fn removes_terminal_codes() {
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m\r\na\rb"), "red\na\nb");
    }

    #[test]
    fn seatbelt_quotes_paths() {
        let s = seatbelt(Path::new("/Users/ş/a \"b\""), &[PathBuf::from("/k")]);
        assert!(
            s.contains(r#"(subpath "/Users/ş/a \"b\"")"#) && s.contains(r#"file-write* (subpath "/k")"#),
            "{s}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn characters_are_never_split() {
        let mut c = Command::new("sh");
        c.args(["-c", r"printf '\305'; sleep .2; printf '\237x'; exit 4"]);
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        detach(&mut c);
        let mut p = Proc::spawn(c).unwrap();
        let mut live = String::new();
        let end =
            p.wait(Duration::from_secs(5), &CancellationToken::new(), &mut |s| live += &s).await.unwrap();
        assert_eq!((end, live.as_str(), p.text().as_str()), (End::Exit(Some(4)), "şx", "şx"));
    }
}
