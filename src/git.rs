//! Git: the panel, the diffs behind `/review`, and separate worktrees for tasks.
//! Everything here runs because the user clicked or typed a command, never on the model's initiative.
use crate::msg;
use crate::tools::clip;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// Longest diff that is put into a prompt.
const MAX_DIFF: usize = 60_000;

pub async fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let mut c = tokio::process::Command::new("git");
    // A repository can name a program in `core.fsmonitor`; looking at the status must not run code.
    c.args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=false", "--literal-pathspecs"])
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    let o = match tokio::time::timeout(Duration::from_secs(90), c.output()).await {
        Err(_) => bail!(msg!("Git 90 saniyede bitmedi", "Git did not finish in 90 seconds")),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!(msg!("Git bu bilgisayarda kurulu değil", "Git is not installed on this computer"))
        }
        Ok(r) => r?,
    };
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if err.contains("Please tell me who you are") || err.contains("empty ident") {
        bail!(msg!(
            "Git adını bilmiyor. Terminal sekmesinde şunları çalıştır: git config --global user.name \"Adın\" ve git config --global user.email \"adres\"",
            "Git does not know your name. Run these in the Terminal tab: git config --global user.name \"Your name\" and git config --global user.email \"address\""
        ));
    }
    bail!("{}", clip(if err.trim().is_empty() { out.trim() } else { err.trim() }, 600));
}

async fn ok(dir: &Path, args: &[&str]) -> bool {
    git(dir, args).await.is_ok()
}

pub async fn root(ws: &Path) -> Result<PathBuf> {
    match git(ws, &["rev-parse", "--show-toplevel"]).await {
        Ok(r) => Ok(PathBuf::from(r.trim())),
        Err(_) => bail!(msg!("Bu klasör bir Git deposu değil", "This folder is not a Git repository")),
    }
}

// ---------- status ----------

/// Reads `status --porcelain=v1 -z -b`: details of the branch, and the changed files.
fn parse(s: &str) -> (Value, Vec<Value>) {
    let mut it = s.split('\0').filter(|x| !x.is_empty());
    let head = it.next().unwrap_or("").trim_start_matches("## ");
    let count = |k: &str| {
        let digits: String =
            head.split_once(k).map_or("", |(_, r)| r).chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u32>().unwrap_or(0)
    };
    let name = head.trim_start_matches("No commits yet on ");
    let name = name.split("...").next().unwrap_or("").split(" [").next().unwrap_or("");
    let info = json!({"branch": name, "remote": head.contains("..."), "ahead": count("ahead "), "behind": count("behind ")});
    let mut files = vec![];
    while let Some(e) = it.next() {
        let (Some(st), Some(path)) = (e.get(..2), e.get(3..)) else { continue };
        let has = |c: char| st.contains(c);
        let old = if has('R') || has('C') { it.next() } else { None };
        let state = match () {
            _ if st == "??" => "A",
            _ if has('U') => "U",
            _ if has('D') => "D",
            _ if has('R') => "R",
            _ if has('A') => "A",
            _ => "M",
        };
        files.push(json!({"path": path, "old": old, "st": state, "new": st == "??"}));
    }
    (info, files)
}

async fn read_status(ws: &Path) -> Result<(Value, Vec<Value>)> {
    Ok(parse(&git(ws, &["status", "--porcelain=v1", "-z", "-b", "-uall", "--", "."]).await?))
}

pub async fn status(ws: &Path) -> Result<Value> {
    if !ok(ws, &["rev-parse", "--is-inside-work-tree"]).await {
        git(ws, &["--version"]).await?;
        return Ok(json!({"repo": false}));
    }
    let (mut v, files) = read_status(ws).await?;
    let lines = |s: String| s.lines().map(String::from).collect::<Vec<_>>();
    v["repo"] = true.into();
    v["total"] = files.len().into();
    v["files"] = files.into_iter().take(500).collect();
    let branches = git(ws, &["branch", "--format=%(refname:short)"]).await.unwrap_or_default();
    v["branches"] = lines(branches).into_iter().take(200).collect();
    v["has_remote"] = (!git(ws, &["remote"]).await?.trim().is_empty()).into();
    let log = git(ws, &["log", "-15", "--format=%h%x1f%ct%x1f%s"]).await.unwrap_or_default();
    v["log"] = lines(log)
        .iter()
        .map(|l| {
            let p: Vec<&str> = l.splitn(3, '\u{1f}').collect();
            let at = p.get(1).and_then(|t| t.parse::<u64>().ok()).unwrap_or(0) * 1000;
            json!({"id": p.first(), "at": at, "msg": p.get(2)})
        })
        .collect();
    Ok(v)
}

/// Current branch without starting a process, for the list of folders.
pub fn branch_name(ws: &Path) -> Option<String> {
    let mut dir = Some(ws);
    while let Some(d) = dir {
        let dot = d.join(".git");
        // In a worktree `.git` is a file that points to the real folder.
        let real = match std::fs::read_to_string(&dot) {
            Ok(t) => d.join(t.trim().strip_prefix("gitdir: ")?),
            Err(_) => dot,
        };
        if let Ok(h) = std::fs::read_to_string(real.join("HEAD")) {
            let h = h.trim();
            return Some(
                h.strip_prefix("ref: refs/heads/").map_or_else(|| h.chars().take(7).collect(), String::from),
            );
        }
        dir = d.parent();
    }
    None
}

// ---------- panel actions ----------

/// Difference of one file to the last commit. The path is relative to the repository.
pub async fn diff(ws: &Path, path: &str) -> Result<String> {
    let root = root(ws).await?;
    let old = git(&root, &["show", &format!("HEAD:{path}")]).await.unwrap_or_default();
    let new = read(&root.join(path))?;
    Ok(crate::tools::diff(&old, &new).0)
}

/// Text of a file; empty if it is gone. Symbolic links are not followed.
fn read(p: &Path) -> Result<String> {
    if p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        return Ok(String::new());
    }
    match std::fs::read(p) {
        Ok(b) if b.len() > 2_000_000 || b.contains(&0) => {
            bail!(msg!("İkili veya çok büyük dosya", "Binary or very large file"))
        }
        Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Err(_) => Ok(String::new()),
    }
}

pub async fn commit(ws: &Path, text: &str, files: &[String]) -> Result<()> {
    if text.trim().is_empty() {
        bail!(msg!("Kayıt mesajı yaz", "Write a commit message"));
    }
    if files.is_empty() {
        bail!(msg!("En az bir dosya seç", "Select at least one file"));
    }
    let root = root(ws).await?;
    let f: Vec<&str> = files.iter().map(String::as_str).collect();
    git(&root, &[&["add", "-A", "--"], &f[..]].concat()).await?;
    let mut args = vec!["commit", "-q", "-m", text.trim()];
    // Git refuses to commit only some files while a merge is being finished.
    if !ok(&root, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).await {
        args.push("--");
        args.extend(&f);
    }
    git(&root, &args).await?;
    Ok(())
}

/// Paths of all changed files, including the old names of renamed ones.
pub async fn changed(ws: &Path) -> Result<Vec<String>> {
    let (_, files) = read_status(ws).await?;
    let names = files.iter().flat_map(|f| [f["path"].as_str(), f["old"].as_str()]).flatten();
    Ok(names.map(String::from).collect())
}

/// Throws away the changes of one file: back to the last commit, or deleted if it is new.
pub async fn discard(ws: &Path, path: &str) -> Result<()> {
    let root = root(ws).await?;
    if ok(&root, &["cat-file", "-e", &format!("HEAD:{path}")]).await {
        git(&root, &["checkout", "-q", "HEAD", "--", path]).await?;
        return Ok(());
    }
    let p = root.join(path);
    let real = crate::policy::resolve(&root, path);
    if !real.starts_with(crate::policy::canon(&root)?) {
        bail!(msg!("Bu yol deponun dışında", "This path is outside the repository"));
    }
    let _ = git(&root, &["rm", "-q", "--cached", "--", path]).await;
    std::fs::remove_file(p)?;
    Ok(())
}

pub async fn switch(ws: &Path, name: &str, create: bool) -> Result<()> {
    if name.starts_with('-') || !ok(ws, &["check-ref-format", "--branch", name]).await {
        bail!(msg!("Dal adı geçersiz", "Invalid branch name"));
    }
    let mut args = vec!["switch", "-q"];
    if create {
        args.push("-c");
    }
    args.push(name);
    git(ws, &args).await?;
    Ok(())
}

pub async fn push(ws: &Path) -> Result<()> {
    let (v, _) = read_status(ws).await?;
    if v["remote"] == true {
        git(ws, &["push"]).await?;
        return Ok(());
    }
    let list = git(ws, &["remote"]).await?;
    let Some(remote) = list.lines().find(|r| *r == "origin").or(list.lines().next()) else {
        bail!(msg!(
            "Uzak depo tanımlı değil. Terminal sekmesinde `git remote add origin ADRES` çalıştır.",
            "There is no remote. Run `git remote add origin ADDRESS` in the Terminal tab."
        ))
    };
    git(ws, &["push", "-u", remote, v["branch"].as_str().unwrap_or("HEAD")]).await?;
    Ok(())
}

pub async fn pull(ws: &Path) -> Result<()> {
    git(ws, &["pull", "--ff-only"]).await.map(|_| ())
}

// ---------- diffs for prompts ----------

/// Branch that changes are compared to, if it is not the current one.
pub async fn base(ws: &Path) -> Option<String> {
    let cur = git(ws, &["rev-parse", "--abbrev-ref", "HEAD"]).await.ok()?;
    let head = git(ws, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]).await.unwrap_or_default();
    for b in [head.trim(), "main", "master"] {
        let same = b == cur.trim() || b.strip_prefix("origin/") == Some(cur.trim());
        if !b.is_empty() && !same && ok(ws, &["rev-parse", "-q", "--verify", b]).await {
            return Some(b.into());
        }
    }
    None
}

/// All uncommitted changes as one diff, with new files in full.
pub async fn uncommitted(ws: &Path) -> Result<String> {
    let root = root(ws).await?;
    let mut out = git(ws, &["diff", "HEAD", "--", "."]).await.unwrap_or_default();
    let (_, files) = read_status(ws).await?;
    for f in files.iter().filter(|f| f["new"] == true).take(40) {
        let p = f["path"].as_str().unwrap_or("");
        let Ok(t) = read(&root.join(p)) else { continue };
        out += &format!("--- /dev/null\n+++ b/{p}\n{}", crate::tools::diff("", &t).0);
        if out.len() > MAX_DIFF * 2 {
            break;
        }
    }
    Ok(out)
}

pub struct Target {
    /// For the user: what is being looked at.
    pub label: String,
    pub diff: String,
}

/// Finds out what a review should look at. Without an argument: uncommitted changes, otherwise the
/// difference to the main branch, otherwise the last commit. The argument may be a branch or a commit.
pub async fn target(ws: &Path, arg: &str) -> Result<Target> {
    root(ws).await?;
    let arg = arg.trim();
    if arg.starts_with('-') {
        bail!(msg!("Dal veya kayıt adı geçersiz", "Invalid branch or commit name"));
    }
    let limit = |label: String, diff: String| {
        let n = diff.chars().count();
        let diff = if n > MAX_DIFF {
            format!(
                "{}\n[diff cut: {MAX_DIFF} of {n} characters shown; read the remaining files yourself]",
                clip(&diff, MAX_DIFF)
            )
        } else {
            diff
        };
        Target { label, diff }
    };
    if !arg.is_empty() {
        if !ok(ws, &["rev-parse", "-q", "--verify", &format!("{arg}^{{commit}}")]).await {
            bail!(msg!(
                "\"{arg}\" adında bir dal veya kayıt yok",
                "There is no branch or commit called \"{arg}\""
            ));
        }
        let is_branch = ok(ws, &["rev-parse", "-q", "--verify", &format!("refs/heads/{arg}")]).await
            || ok(ws, &["rev-parse", "-q", "--verify", &format!("refs/remotes/{arg}")]).await;
        if is_branch {
            let d = git(ws, &["diff", &format!("{arg}...HEAD"), "--", "."]).await?;
            return Ok(limit(msg!("{arg} dalına göre fark", "difference to {arg}"), d));
        }
        let d = git(ws, &["show", "--format=%s%n%b", arg, "--", "."]).await?;
        return Ok(limit(msg!("{arg} kaydı", "commit {arg}"), d));
    }
    let d = uncommitted(ws).await?;
    if !d.trim().is_empty() {
        return Ok(limit(msg!("kaydedilmemiş değişiklikler", "uncommitted changes"), d));
    }
    if let Some(b) = base(ws).await {
        let d = git(ws, &["diff", &format!("{b}...HEAD"), "--", "."]).await?;
        if !d.trim().is_empty() {
            return Ok(limit(msg!("{b} dalına göre fark", "difference to {b}"), d));
        }
    }
    let d = git(ws, &["show", "--format=%s%n%b", "HEAD", "--", "."]).await;
    match d {
        Ok(d) => Ok(limit(msg!("son kayıt", "last commit"), d)),
        Err(_) => bail!(msg!("Depoda henüz bir şey yok", "There is nothing in this repository yet")),
    }
}

/// Address of the page that opens a pull request with the text filled in.
pub async fn pull_request_url(ws: &Path, title: &str, body: &str) -> Option<String> {
    let remote = git(ws, &["remote", "get-url", "origin"]).await.ok()?;
    let branch = git(ws, &["rev-parse", "--abbrev-ref", "HEAD"]).await.ok()?;
    let base = base(ws).await.map(|b| b.trim_start_matches("origin/").to_string());
    compare_url(remote.trim(), base.as_deref().unwrap_or("main"), branch.trim(), title, body)
}

fn compare_url(remote: &str, base: &str, branch: &str, title: &str, body: &str) -> Option<String> {
    let r = remote.trim_end_matches('/').trim_end_matches(".git");
    let (host, path) = match r.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => r.split_once(':')?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    let page = format!("https://{host}/{path}");
    let u = if host.contains("github") {
        let q = [("expand", "1"), ("title", title), ("body", body)];
        reqwest::Url::parse_with_params(&format!("{page}/compare/{base}...{branch}"), q).ok()?
    } else if host.contains("gitlab") {
        let q = [
            ("merge_request[source_branch]", branch),
            ("merge_request[title]", title),
            ("merge_request[description]", body),
        ];
        reqwest::Url::parse_with_params(&format!("{page}/-/merge_requests/new"), q).ok()?
    } else {
        return None;
    };
    Some(u.into())
}

// ---------- worktrees ----------

/// Creates a branch with its own folder next to the repository. Returns the matching workspace in it.
pub async fn add_worktree(ws: &Path) -> Result<(PathBuf, String)> {
    let root = root(ws).await?;
    if !ok(ws, &["rev-parse", "-q", "--verify", "HEAD"]).await {
        bail!(msg!("Önce depoda ilk kaydı yap", "Make a first commit in this repository"));
    }
    let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or("repo".into());
    let parent = root.parent().ok_or_else(|| anyhow!("no parent folder"))?.join(".rcode-worktrees");
    let prefix = git(ws, &["rev-parse", "--show-prefix"]).await?;
    for n in 1..1000 {
        let (folder, branch) = (parent.join(format!("{name}-{n}")), format!("rcode/{n}"));
        if folder.exists() || ok(ws, &["rev-parse", "-q", "--verify", &format!("refs/heads/{branch}")]).await
        {
            continue;
        }
        git(ws, &["worktree", "add", "-q", "-b", &branch, &folder.to_string_lossy()]).await?;
        return Ok((folder.join(prefix.trim()), branch));
    }
    bail!("too many worktrees in {}", parent.display())
}

/// Merges the branch of a worktree into the folder it was split from and removes the worktree.
pub async fn merge_worktree(ws: &Path, origin: &Path) -> Result<String> {
    if !read_status(ws).await?.1.is_empty() {
        bail!(msg!(
            "Önce bu görevdeki değişiklikleri Git sekmesinden kaydet",
            "Commit the changes of this task in the Git tab first"
        ));
    }
    let folder = root(ws).await?;
    let branch = git(ws, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let branch = branch.trim();
    if let Err(e) = git(origin, &["merge", "--no-edit", branch]).await {
        let _ = git(origin, &["merge", "--abort"]).await;
        bail!(msg!(
            "Birleştirilemedi, hiçbir şey değişmedi. {e}",
            "Could not merge, nothing was changed. {e}"
        ));
    }
    git(origin, &["worktree", "remove", &folder.to_string_lossy()]).await?;
    let _ = git(origin, &["branch", "-d", branch]).await;
    Ok(branch.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn repo() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let w = crate::policy::canon(t.path()).unwrap().join("proj");
        std::fs::create_dir(&w).unwrap();
        git(&w, &["init", "-q", "-b", "main"]).await.unwrap();
        let set = [
            ("user.name", "t"),
            ("user.email", "t@example.com"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ];
        for (k, v) in set {
            git(&w, &["config", k, v]).await.unwrap();
        }
        (t, w)
    }
    fn write(w: &Path, f: &str, s: &str) {
        std::fs::write(w.join(f), s).unwrap();
    }

    #[test]
    fn parses_status() {
        let (v, f) =
            parse("## main...origin/main [ahead 2, behind 1]\0 M a b.txt\0R  new\0old\0?? ş.rs\0UU c\0");
        assert_eq!(v, json!({"branch":"main","remote":true,"ahead":2,"behind":1}));
        let s: Vec<_> = f.iter().map(|x| (x["path"].as_str().unwrap(), x["st"].as_str().unwrap())).collect();
        assert_eq!(s, [("a b.txt", "M"), ("new", "R"), ("ş.rs", "A"), ("c", "U")]);
        assert_eq!(f[1]["old"], "old");
        assert_eq!(parse("## No commits yet on main\0").0["branch"], "main");
    }

    #[test]
    fn pull_request_addresses() {
        let u = |r: &str| compare_url(r, "main", "x", "a b", "c&d");
        let want = "https://github.com/o/r/compare/main...x?expand=1&title=a+b&body=c%26d";
        for r in [
            "git@github.com:o/r.git",
            "https://github.com/o/r",
            "https://user:pw@github.com/o/r.git",
            "ssh://git@github.com/o/r.git",
        ] {
            assert_eq!(u(r).as_deref(), Some(want), "{r}");
        }
        assert!(u("https://gitlab.com/g/s/r.git")
            .unwrap()
            .starts_with("https://gitlab.com/g/s/r/-/merge_requests/new?"));
        assert_eq!(u("/srv/repo.git"), None);
    }

    #[tokio::test]
    async fn commits_only_selected_files() {
        let (_t, w) = repo().await;
        write(&w, "a", "1\n");
        write(&w, "b", "2\n");
        commit(&w, "first", &["a".into()]).await.unwrap();
        let s = status(&w).await.unwrap();
        assert_eq!(
            (&s["branch"], &s["total"], &s["log"][0]["msg"]),
            (&json!("main"), &json!(1), &json!("first"))
        );
        assert_eq!(branch_name(&w).as_deref(), Some("main"));
        write(&w, "a", "1\n3\n");
        assert!(diff(&w, "a").await.unwrap().contains("+3"));
        discard(&w, "a").await.unwrap();
        discard(&w, "b").await.unwrap();
        assert!(changed(&w).await.unwrap().is_empty() && !w.join("b").exists());
        std::fs::remove_file(w.join("a")).unwrap();
        commit(&w, "gone", &["a".into()]).await.unwrap();
        switch(&w, "side", true).await.unwrap();
        assert!(switch(&w, "--force", false).await.is_err());
        assert_eq!(status(&w).await.unwrap()["branch"], "side");
        assert!(push(&w).await.is_err());
        assert_eq!(status(w.parent().unwrap()).await.unwrap()["repo"], false);
    }

    #[tokio::test]
    async fn picks_what_to_review() {
        let (_t, w) = repo().await;
        assert!(target(&w, "").await.is_err());
        write(&w, "a", "1\n");
        assert!(target(&w, "").await.unwrap().diff.contains("+++ b/a"));
        commit(&w, "first", &["a".into()]).await.unwrap();
        assert!(target(&w, "").await.unwrap().diff.contains("first"));
        switch(&w, "side", true).await.unwrap();
        write(&w, "a", "2\n");
        commit(&w, "second", &["a".into()]).await.unwrap();
        let t = target(&w, "").await.unwrap();
        assert!(t.label.contains("main") && t.diff.contains("+2"));
        assert!(target(&w, "main").await.unwrap().diff.contains("+2"));
        assert!(target(&w, "HEAD~1").await.unwrap().diff.contains("first"));
        assert!(target(&w, "nothing").await.is_err() && target(&w, "--output=x").await.is_err());
    }

    #[tokio::test]
    async fn worktree_and_back() {
        let (_t, w) = repo().await;
        assert!(add_worktree(&w).await.is_err());
        std::fs::create_dir(w.join("sub")).unwrap();
        write(&w, "sub/a", "1\n");
        commit(&w, "first", &["sub/a".into()]).await.unwrap();
        let (dir, branch) = add_worktree(&w.join("sub")).await.unwrap();
        assert_eq!((branch.as_str(), dir.join("a").exists()), ("rcode/1", true));
        assert_eq!(branch_name(&dir).as_deref(), Some("rcode/1"));
        write(&dir, "a", "2\n");
        assert!(merge_worktree(&dir, &w).await.is_err());
        commit(&dir, "second", &["sub/a".into()]).await.unwrap();
        merge_worktree(&dir, &w).await.unwrap();
        assert_eq!(std::fs::read_to_string(w.join("sub/a")).unwrap(), "2\n");
        assert!(!dir.exists());
    }
}
