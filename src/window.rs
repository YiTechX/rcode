//! The window RCode runs in, and links that belong into the user's own browser.
use crate::{browser, msg, App};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn start(c: &mut Command) -> io::Result<()> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ())
}

/// Opens an address in the browser the user has chosen for the whole system.
pub fn link(url: &str) -> io::Result<()> {
    if let Some(outside) = browser::outside_wsl() {
        return start(Command::new(outside).arg(url));
    }
    if cfg!(windows) {
        return start(Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]));
    }
    start(Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(url))
}

/// Opens Chrome or Edge as a window without an address bar, or else the default browser.
pub fn open(app: &App, url: &str) {
    let (path, shared) = {
        let c = app.cfg.read().unwrap();
        (c.browser_path.clone(), c.share_browser)
    };
    let window = format!("--app={url}");
    let opened = match (browser::outside_wsl(), browser::find(&path)) {
        // It cannot keep its files in a folder of Linux, so the window belongs to the daily browser.
        (Some(outside), _) => start(Command::new(outside).arg(window)),
        (None, Some(e)) => {
            let mut c = Command::new(e);
            c.arg(window).args(browser::root_flags());
            if !shared {
                c.arg(format!("--user-data-dir={}", app.dir.join("window").display()))
                    .arg("--window-size=1360,880")
                    .args(browser::lean_flags());
            }
            start(&mut c)
        }
        (None, None) => link(url),
    };
    if let Err(e) = opened {
        eprintln!(
            "{}",
            msg!(
                "Pencere açılamadı ({e}). Adresi tarayıcıda aç.",
                "Could not open a window ({e}). Open the address in a browser."
            )
        );
    }
}

// ---------- the files of a task ----------

/// Shows a folder in the file manager, or a file in its folder.
pub fn reveal(p: &Path) -> io::Result<()> {
    let folder = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
    if browser::outside_wsl().is_some() {
        let out = Command::new("wslpath").arg("-w").arg(folder).output()?;
        return start(Command::new("explorer.exe").arg(String::from_utf8_lossy(&out.stdout).trim()));
    }
    #[cfg(windows)]
    {
        // Explorer reads its command line in its own way: quotes stand around the path alone.
        use std::os::windows::process::CommandExt;
        let select = if p.is_dir() { "" } else { "/select," };
        start(Command::new("explorer").raw_arg(format!("{select}\"{}\"", p.display())))
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("open");
        start(if p.is_dir() { c.arg(p) } else { c.arg("-R").arg(p) })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    start(Command::new("xdg-open").arg(folder))
}

pub struct Editor {
    pub name: &'static str,
    program: PathBuf,
}

/// Editors by their command, and the names of their folders on Windows and apps on macOS.
const EDITORS: &[(&str, &str, &str, &str)] = &[
    ("code", "VS Code", "Microsoft VS Code", "Visual Studio Code"),
    ("cursor", "Cursor", "cursor", "Cursor"),
    ("windsurf", "Windsurf", "Windsurf", "Windsurf"),
    ("codium", "VSCodium", "VSCodium", "VSCodium"),
    ("zed", "Zed", "Zed", "Zed"),
];

/// The first editor that is installed.
pub fn editor() -> Option<Editor> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    EDITORS.iter().find_map(|(cmd, name, folder, app)| {
        let mut all: Vec<PathBuf> = vec![];
        if cfg!(windows) {
            let own = std::env::var_os("LocalAppData").map(|d| Path::new(&d).join("Programs").join(folder));
            for d in dirs.iter().cloned().chain(own.map(|d| d.join("bin"))) {
                all.extend(["cmd", "exe"].map(|end| d.join(format!("{cmd}.{end}"))));
            }
        } else {
            all.extend(dirs.iter().map(|d| d.join(cmd)));
        }
        if cfg!(target_os = "macos") {
            all.push(format!("/Applications/{app}.app/Contents/Resources/app/bin/{cmd}").into());
        }
        let program = all.into_iter().find(|p| p.is_file())?;
        Some(Editor { name, program })
    })
}

impl Editor {
    /// Opens a folder, and a file in it.
    pub fn open(&self, folder: &Path, file: Option<&Path>) -> io::Result<()> {
        let mut c = Command::new(&self.program);
        c.arg(folder).args(file);
        // The command of VS Code is a script, which would flash a console.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        start(&mut c)
    }
}
