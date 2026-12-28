//! What a project can do, judged by its files: how it is tested and started, and which pages it has.
use crate::tools;
use serde_json::Value;
use std::path::Path;

fn text(ws: &Path, f: &str) -> String {
    std::fs::read_to_string(ws.join(f)).unwrap_or_default()
}

/// The program that manages the packages of a Node project.
fn node(ws: &Path) -> &'static str {
    let has = |f: &str| ws.join(f).is_file();
    match () {
        _ if has("pnpm-lock.yaml") => "pnpm",
        _ if has("yarn.lock") => "yarn",
        _ if has("bun.lockb") || has("bun.lock") => "bun",
        _ => "npm",
    }
}

/// The settings of a Node project, if the folder holds one.
fn package(ws: &Path) -> Option<Value> {
    serde_json::from_str(&text(ws, "package.json")).ok().filter(Value::is_object)
}

/// Command that tests the project.
pub fn check(ws: &Path) -> Option<String> {
    let has = |f: &str| ws.join(f).is_file();
    if let Some(v) = package(ws) {
        let t = v["scripts"]["test"].as_str().unwrap_or("");
        if !t.is_empty() && !t.contains("no test specified") {
            let tool = node(ws);
            return Some(format!("{tool}{} test", if tool == "bun" { " run" } else { "" }));
        }
    }
    let c = match () {
        _ if has("Cargo.toml") => "cargo test",
        _ if has("go.mod") => "go test ./...",
        _ if has("pytest.ini") || has("conftest.py") || text(ws, "pyproject.toml").contains("pytest") => {
            "python3 -m pytest -q"
        }
        _ if text(ws, "Makefile").lines().any(|l| l.starts_with("test:")) => "make test",
        _ => return None,
    };
    Some(c.into())
}

/// Joins commands so that the next one runs only if the one before it succeeded.
fn chain(steps: &[String]) -> String {
    if !cfg!(windows) {
        return steps.join(" && ");
    }
    // PowerShell 5, which comes with Windows, does not know `&&`.
    let mut all = steps.iter().rev();
    let last = all.next().cloned().unwrap_or_default();
    all.fold(last, |rest, s| format!("{s}; if ($?) {{ {rest} }}"))
}

/// The command that starts the project in a folder, without changing to it.
fn start(dir: &Path) -> Option<Vec<String>> {
    let python = if cfg!(windows) { "python" } else { "python3" };
    if let Some(v) = package(dir) {
        let script = ["dev", "start", "serve"].into_iter().find(|s| v["scripts"][s].is_string())?;
        let tool = node(dir);
        let needs = ["dependencies", "devDependencies"]
            .iter()
            .any(|d| v[d].as_object().is_some_and(|d| !d.is_empty()));
        let mut steps = vec![];
        if needs && !dir.join("node_modules").is_dir() {
            steps.push(format!("{tool} install"));
        }
        steps.push(format!("{tool} run {script}"));
        return Some(steps);
    }
    if dir.join("manage.py").is_file() {
        return Some(vec![format!("{python} manage.py runserver")]);
    }
    // Only a file that starts its own server; for the others there is more than one right way.
    let runs =
        |f: &str| ["app.run(", "uvicorn.run(", "socketio.run("].iter().any(|r| text(dir, f).contains(r));
    let file = ["app.py", "main.py", "server.py", "run.py"].into_iter().find(|f| runs(f))?;
    Some(vec![format!("{python} {file}")])
}

/// Commands that start the project: of the folder itself, or else of its parts, such as `frontend`.
pub fn starts(ws: &Path) -> Vec<String> {
    if let Some(steps) = start(ws) {
        return vec![chain(&steps)];
    }
    let mut parts: Vec<_> = std::fs::read_dir(ws)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        // Such a name can be written into a command as it is.
        .filter(|n| n.chars().all(|c| c.is_alphanumeric() || "_-.".contains(c)) && !n.starts_with(['.', '-']))
        .filter(|n| n != "node_modules")
        .collect();
    parts.sort();
    let all = parts.iter().filter_map(|n| {
        let mut steps = start(&ws.join(n))?;
        steps.insert(0, format!("cd {n}"));
        Some(chain(&steps))
    });
    all.take(4).collect()
}

fn is_html(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// Whether a file is a page as it stands. Templates and the entry page of a bundler are not.
pub fn is_page(name: &str, t: &str) -> bool {
    let raw = ["{%", "{{", "<%", "%PUBLIC_URL%", "<?php"].iter().any(|m| t.contains(m));
    let bundled = t.contains("src=\"/src/") && [".ts\"", ".tsx\"", ".jsx\""].iter().any(|e| t.contains(e));
    is_html(Path::new(name)) && !raw && !bundled
}

/// HTML files that can be looked at, the most likely one first.
pub fn pages(ws: &Path) -> Vec<String> {
    let mut found: Vec<(usize, bool, String)> = tools::walk(ws)
        .max_depth(Some(5))
        .build()
        .flatten()
        .take(20_000)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()) && is_html(e.path()))
        .map(|e| (e.depth(), !e.file_name().eq_ignore_ascii_case("index.html"), tools::show(ws, e.path())))
        .take(200)
        .collect();
    found.sort();
    let looks = |f: &String| {
        let small = std::fs::metadata(ws.join(f)).is_ok_and(|m| m.len() < 5_000_000);
        !small || is_page(f, &text(ws, f))
    };
    found.into_iter().take(30).map(|(_, _, f)| f).filter(looks).take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        for (f, s) in files {
            let p = t.path().join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        }
        t
    }

    #[test]
    fn finds_the_test_command() {
        let t = folder(&[]);
        let w = |f: &str, s: &str| std::fs::write(t.path().join(f), s).unwrap();
        assert_eq!(check(t.path()), None);
        w("Makefile", "all:\ntest: all\n");
        assert_eq!(check(t.path()).as_deref(), Some("make test"));
        w("package.json", r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#);
        assert_eq!(check(t.path()).as_deref(), Some("make test"));
        w("package.json", r#"{"scripts":{"test":"node --test"}}"#);
        assert_eq!(check(t.path()).as_deref(), Some("npm test"));
        w("pnpm-lock.yaml", "");
        assert_eq!(check(t.path()).as_deref(), Some("pnpm test"));
    }

    #[test]
    fn finds_how_a_project_starts() {
        assert!(starts(folder(&[("a.txt", "")]).path()).is_empty());
        let vite = r#"{"scripts":{"build":"x","dev":"vite"},"devDependencies":{"vite":"1"}}"#;
        let t = folder(&[("package.json", vite), ("yarn.lock", "")]);
        let first = if cfg!(windows) {
            "yarn install; if ($?) { yarn run dev }"
        } else {
            "yarn install && yarn run dev"
        };
        assert_eq!(starts(t.path()), [first]);
        std::fs::create_dir(t.path().join("node_modules")).unwrap();
        assert_eq!(starts(t.path()), ["yarn run dev"]);
        // Two halves, and a folder whose name would need quoting.
        let t = folder(&[
            ("backend/app.py", "app.run(debug=True)"),
            ("frontend/package.json", r#"{"scripts":{"start":"x"}}"#),
            ("a & b/package.json", r#"{"scripts":{"start":"x"}}"#),
        ]);
        let all = starts(t.path());
        assert_eq!(all.len(), 2, "{all:?}");
        assert!(all[0].contains("cd backend") && all[0].contains("app.py"));
        assert!(all[1].contains("cd frontend") && all[1].contains("npm run start"));
    }

    #[test]
    fn finds_pages() {
        let t = folder(&[
            ("about.html", "<h1>"),
            ("index.html", "<h1>"),
            ("site/INDEX.HTM", "<h1>"),
            ("templates/base.html", "{% block x %}"),
            ("node_modules/x/index.html", "<h1>"),
            ("notes.md", ""),
        ]);
        assert_eq!(pages(t.path()), ["index.html", "about.html", "site/INDEX.HTM"]);
        assert!(!is_page("a.html", r#"<script type="module" src="/src/main.tsx"></script>"#));
        assert!(is_page("a.html", r#"<script type="module" src="/src/main.js"></script>"#));
        assert!(!is_page("a.txt", "<p>"));
    }
}
