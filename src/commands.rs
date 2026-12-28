//! Slash commands that start work: `/plan`, `/review`, `/fix`, those of the project, and skills.
//!
//! A command is more than a stored prompt. It gathers what the model needs up front (a diff, the output
//! of a failing test), can make the run read-only, and can keep it going until a check passes.
//! Commands that only touch the interface, such as `/model`, live in `ui/js/commands.js`.
use crate::agent::Start;
use crate::lang::{self, pick};
use crate::tools::{clip, show};
use crate::{detect, git, msg, skills, App};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Builtin {
    /// English name; also identifies the command.
    id: &'static str,
    tr: &'static str,
    args: (&'static str, &'static str),
    about: (&'static str, &'static str),
}

const BUILTIN: &[Builtin] = &[
    Builtin {
        id: "plan",
        tr: "plan",
        args: ("<iş>", "<task>"),
        about: (
            "Önce kodu okuyup plan çıkarır, hiçbir şeyi değiştirmez",
            "Reads the code and makes a plan, changes nothing",
        ),
    },
    Builtin {
        id: "fix",
        tr: "düzelt",
        args: ("[komut]", "[command]"),
        about: (
            "Komutu çalıştırır, geçene kadar hataları düzeltir",
            "Runs the command and fixes errors until it passes",
        ),
    },
    Builtin {
        id: "goal",
        tr: "hedef",
        args: ("<koşul>", "<condition>"),
        about: (
            "Koşul sağlanana kadar çalışır, her turda kontrol eder",
            "Works until the condition is met and checks after every round",
        ),
    },
    Builtin {
        id: "review",
        tr: "incele",
        args: ("[dal veya kayıt]", "[branch or commit]"),
        about: ("Değişikliklerdeki gerçek hataları bulur", "Finds real bugs in the changes"),
    },
    Builtin {
        id: "test",
        tr: "test",
        args: ("[dosya veya konu]", "[file or topic]"),
        about: ("Değişen kod için test yazıp çalıştırır", "Writes and runs tests for the changed code"),
    },
    Builtin {
        id: "init",
        tr: "tanıt",
        args: ("", ""),
        about: ("Projeyi inceleyip AGENTS.md hazırlar", "Studies the project and writes AGENTS.md"),
    },
];

/// Lower case without Turkish letters, so that `/duzelt` finds `/düzelt`.
pub fn fold(s: &str) -> String {
    let plain = |c: char| match c {
        'ı' | 'İ' | 'I' => 'i',
        'ş' | 'Ş' => 's',
        'ç' | 'Ç' => 'c',
        'ğ' | 'Ğ' => 'g',
        'ö' | 'Ö' => 'o',
        'ü' | 'Ü' => 'u',
        c => c.to_ascii_lowercase(),
    };
    s.chars().map(plain).collect()
}

/// Whether a name is taken by a command of RCode.
pub fn is_builtin(name: &str) -> bool {
    BUILTIN.iter().any(|b| b.id == fold(name) || fold(b.tr) == fold(name))
}

// ---------- commands of the project ----------

/// A Markdown file whose name is the command.
struct Custom {
    name: String,
    about: String,
    body: String,
    read_only: bool,
}

const PROJECT_DIRS: &[&str] = &[".rcode/commands", ".claude/commands"];

/// Splits a file into its `key: value` header between `---` lines, and the rest.
pub fn front_matter(text: &str) -> (Vec<(String, String)>, String) {
    let text = text.replace("\r\n", "\n");
    let Some((head, body)) = text.strip_prefix("---\n").and_then(|r| r.split_once("\n---")) else {
        return (vec![], text);
    };
    let mut keys: Vec<(String, String)> = vec![];
    for l in head.lines() {
        match (l.starts_with([' ', '\t']), l.split_once(':')) {
            // A long text may go on over several lines.
            (true, _) => {
                if let Some((_, v)) = keys.last_mut() {
                    *v = format!("{v} {}", l.trim());
                }
            }
            (_, Some((k, v))) => {
                let v = if matches!(v.trim(), ">" | "|" | ">-" | "|-" | ">+" | "|+") { "" } else { v };
                keys.push((k.trim().into(), v.trim().into()));
            }
            _ => {}
        }
    }
    for (_, v) in &mut keys {
        *v = v.trim().trim_matches('"').into();
    }
    (keys, body.trim_start_matches('-').trim_start().to_string())
}

fn custom(ws: &Path) -> Vec<Custom> {
    let mut out: Vec<Custom> = vec![];
    for dir in PROJECT_DIRS {
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(ws.join(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        for p in files.iter().filter(|p| p.extension().is_some_and(|x| x == "md")).take(100) {
            let (Some(name), Ok(text)) = (p.file_stem().and_then(|n| n.to_str()), std::fs::read_to_string(p))
            else {
                continue;
            };
            if out.iter().any(|c| fold(&c.name) == fold(name)) {
                continue;
            }
            let (keys, body) = front_matter(&text);
            let key = |k: &str| keys.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let first = body.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            let about = if key("description").is_empty() { clip(first, 90) } else { key("description") };
            out.push(Custom { name: name.into(), about, body, read_only: key("read-only") == "true" });
        }
    }
    out
}

pub fn list(app: &App, ws: &Path) -> Value {
    let built = BUILTIN.iter().map(|b| {
        json!({"id": b.id, "name": pick(b.tr, b.id), "alias": pick(b.id, b.tr),
            "args": pick(b.args.0, b.args.1), "about": pick(b.about.0, b.about.1)})
    });
    let own = custom(ws)
        .into_iter()
        .map(|c| json!({"id": c.name, "name": c.name, "alias": "", "args": "", "about": c.about}));
    let mut all: Vec<Value> = built.chain(own).collect();
    let taken: Vec<String> = all.iter().filter_map(|c| c["name"].as_str().map(fold)).collect();
    let free = |s: &Value| s["name"].as_str().is_some_and(|n| !taken.contains(&fold(n)));
    all.extend(skills::commands(app, ws).into_iter().filter(free));
    all.into()
}

/// Fills `$ARGUMENTS` and `$1` to `$9`. Arguments nobody asked for go to the end.
fn fill(body: &str, args: &str) -> String {
    let words = crate::mcp::split(args);
    let mut out = body.replace("$ARGUMENTS", args);
    let mut used = out != body;
    for n in (1..=9).rev() {
        let k = format!("${n}");
        if out.contains(&k) {
            used = true;
            out = out.replace(&k, words.get(n - 1).map_or("", String::as_str));
        }
    }
    if !used && !args.is_empty() {
        out += &format!("\n\n{args}");
    }
    out
}

// ---------- expanding ----------

/// Files a command without arguments is about: changed in this task, otherwise changed according to Git.
async fn changed_files(ws: &Path, mine: &[String]) -> String {
    let mut files: Vec<String> = mine.iter().map(|p| show(ws, Path::new(p))).collect();
    if files.is_empty() {
        files = git::changed(ws).await.unwrap_or_default();
    }
    files.truncate(60);
    files.join("\n")
}

const REVIEW: &str = "Review the diff below. Report only problems that this diff introduces and that its author would want to fix: wrong behaviour, crashes, lost data, security holes, broken callers, a case that will occur and is not handled. Leave out style, naming and guesses.\n\
Check every suspicion against the surrounding code before you report it, and read whatever files you need for that. Change nothing.\n\
Write one entry per problem, most serious first:\n\
**[1] Short title** `path:line`\n\
What goes wrong, and the input or situation that causes it. Then the fix, in one sentence.\n\
The number is the severity: [1] must be fixed before this ships, [2] should be fixed, [3] is minor.\n\
If you find nothing, say so in one sentence and do not invent entries. End with one sentence on whether this can ship.";

/// Turns `/name arguments` into a run. Returns `None` if there is no such command, so that
/// messages starting with a path are sent as they are.
pub async fn expand(app: &App, ws: &Path, mine: &[String], input: &str) -> Result<Option<Start>> {
    let Some(rest) = input.trim().strip_prefix('/') else { return Ok(None) };
    let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let (name, args) = (fold(name), args.trim());
    let mut st = Start { text: input.trim().into(), ..Default::default() };
    let Some(b) = BUILTIN.iter().find(|b| b.id == name || fold(b.tr) == name) else {
        if let Some(c) = custom(ws).into_iter().find(|c| fold(&c.name) == name) {
            st.note = format!("\n\n<command>\n{}\n</command>", fill(&c.body, args));
            (st.cmd, st.read_only) = (c.name, c.read_only);
        } else if let Some(s) = skills::find(app, ws, &name) {
            let text = s.content().replace("$ARGUMENTS", args);
            st.note = format!("\n\n<skill name=\"{}\">\n{text}\n</skill>", s.name);
            (st.cmd, st.read_only) = (s.name, s.read_only);
        } else {
            return Ok(None);
        }
        return Ok(Some(st));
    };
    st.cmd = b.id.into();
    let prompt = match b.id {
        "plan" => {
            if args.is_empty() {
                bail!(msg!("Yapılacak işi de yaz: /plan giriş ekranı ekle", "Add the task: /plan add a login page"));
            }
            st.read_only = true;
            "Make a plan for this task and change nothing yet. Read the code that matters first. Then write: what will change and where (files and functions), the steps in order, how the result will be checked, and only those questions that really need the user's decision. It should take a minute to read.".into()
        }
        "fix" => {
            let own = app.cfg.read().unwrap().project(&ws.to_string_lossy()).check;
            let cmd = match () {
                _ if !args.is_empty() => args.to_string(),
                _ if !own.trim().is_empty() => own.trim().to_string(),
                _ => match detect::check(ws) {
                    Some(c) => c,
                    None => bail!(msg!("Hangi komut geçmeli? Örneğin: /düzelt npm test", "Which command should pass? For example: /fix npm test")),
                },
            };
            st.info = cmd.clone();
            let p = format!("Make this command pass: {cmd}\nFind the cause and fix that. Do not weaken, skip or delete tests, and do not silence errors, unless the test itself is wrong; say so if it is. The command runs again on its own when you are done, so you need not run all of it yourself.");
            st.check = Some(cmd);
            p
        }
        "goal" => {
            if args.is_empty() {
                bail!(msg!("Hedefi de yaz: /hedef tüm testler geçsin ve README güncel olsun", "Add the goal: /goal all tests pass and the README is current"));
            }
            st.goal = Some(args.into());
            "Work until this goal is reached, without stopping to report progress in between. When you stop, the result is checked against the goal; show the evidence, such as command output, before you say it is done.".into()
        }
        "review" => {
            st.read_only = true;
            let t = git::target(ws, args).await?;
            st.info = t.label;
            format!("{REVIEW}\n\n<diff>\n{}\n</diff>", t.diff)
        }
        "test" => format!(
            "Write tests for {}.\nUse the test setup the project already has, and its style. Test behaviour that would break in practice: normal use, edges, errors; not private details. Run the tests. If one shows a real bug, do not bend the test: report the bug and leave the code as it is.",
            match (args, changed_files(ws, mine).await.as_str()) {
                ("", "") => "the main parts of the project".into(),
                ("", files) => format!("the code changed so far, in these files:\n{files}"),
                _ => args.to_string(),
            }
        ),
        "init" => "Study this project and write a short AGENTS.md in its root: how to build, test and run it, what is in which folder, and rules that follow from the code. Write only what you have verified, at most 60 lines. If the file exists, complete it instead of replacing it.".into(),
        _ => unreachable!("every built-in command is handled"),
    };
    st.note = format!("\n\n<command>\n{prompt}\nReply in {}.\n</command>", lang::name());
    Ok(Some(st))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_work_without_turkish_letters() {
        assert_eq!(fold("DÜZELT"), "duzelt");
        assert_eq!(fold("tanıt"), "tanit");
        assert_eq!(fold("Isı"), "isi");
    }

    #[test]
    fn arguments() {
        assert_eq!(fill("a $1 b $2", "x \"y z\""), "a x b y z");
        assert_eq!(fill("fix $ARGUMENTS now", "1 2"), "fix 1 2 now");
        assert_eq!(fill("do", "this"), "do\n\nthis");
        assert_eq!(fill("do $1", ""), "do ");
    }

    #[test]
    fn header() {
        let (k, b) = front_matter("---\r\nname: x\r\ndescription: \"a: b\"\r\n---\r\n\r\nBody\r\n");
        assert_eq!(k, [("name".into(), "x".into()), ("description".into(), "a: b".into())]);
        assert_eq!(b, "Body\n");
        assert_eq!(front_matter("Body").1, "Body");
        let (k, _) = front_matter("---\ndescription: >\n  two\n  lines\nother: 1\n---\n");
        assert_eq!(k, [("description".into(), "two lines".into()), ("other".into(), "1".into())]);
    }
}
