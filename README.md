# RCode

A coding agent that runs on your computer and works with the model you choose. It reads and writes files, runs commands, uses a browser, and shows you every step. One program of about 7 MB, written in Rust.

[Türkçe](README.tr.md)

![A task in RCode: the steps on the left, the page the agent is testing on the right](docs/images/task.en.png)

## Install

**Windows, macOS, Linux:** download the archive for your system from [Releases](../../releases), unpack it and start `rcode`.

**From source,** with [Rust](https://rustup.rs) 1.89 or newer:

```sh
cargo build --release
./target/release/rcode
```

RCode shows its window with Chrome, Edge or Chromium, so one of them has to be installed.

On Linux, the Sandbox mode needs `bubblewrap`. Ubuntu 24.04 [blocks it](https://github.com/microsoft/vscode/issues/316046) until you load the profile it brings for it:

```sh
sudo apt install bubblewrap apparmor-profiles
sudo install -m 0644 /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/
sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict
```

> **Windows blocks the program?** The releases are not signed yet. *SmartScreen* lets you continue with **More info > Run anyway**. *Smart App Control* [has no exception for single programs](https://support.microsoft.com/windows/smart-app-control-faq-285ea03d-fa88-4d56-882e-6698afdb7003); use the Linux version in WSL there. Turning it off lowers the protection of the whole computer, so do that only if you want it off anyway.

## Start

1. Open RCode and pick a service: Claude, OpenAI, Gemini, OpenRouter, DeepSeek, Grok, GLM, Kimi, or any other address that speaks the format of OpenAI or Anthropic. Ollama and LM Studio are found on their own and need no key.
2. Paste the key. RCode checks it, offers the models of that service and tries the one you pick.
3. Choose a folder, or start without one: a new project gets a folder in `rcode-projects` in your home folder.
4. Say what you want.

It works in a terminal too, for scripts and CI:

```sh
rcode ~/project -p "fix the failing tests" --mode turbo
rcode ~/project -p "/review main" --json
```

## Modes

The mode decides what happens without asking. You can change it at any time with <kbd>Shift</kbd> <kbd>Tab</kbd>.

| Mode | Files | Commands | Browser |
|---|---|---|---|
| **Plan** | reads only | only read-only ones such as `git status` | asks before opening a page, cannot click |
| **Safe** | asks | asks, except read-only ones | asks |
| **Sandbox** | free inside the folder, never outside | isolated and without internet | asks, except to open files of the folder |
| **Turbo** | free inside the folder, asks outside | asks for risky ones | free |
| **Full access** | free | free | free |

MCP tools ask in every mode but Full access. Sandbox uses `bubblewrap` on Linux and `sandbox-exec` on macOS. **There is no sandbox on Windows**, so in this mode every command asks there. Turbo recognises risky commands by their text; that catches accidents, not attacks. Read [SECURITY.md](SECURITY.md) before you let an agent work on code you do not trust.

![A file change waiting for approval](docs/images/approval.en.png)

## Commands

Type `/` in the message field.

| Command | What it does |
|---|---|
| `/plan <task>` | reads the code and makes a plan, changes nothing |
| `/fix [command]` | runs the command and fixes errors until it passes |
| `/goal <condition>` | works until the condition is met and checks after every round |
| `/review [branch or commit]` | finds real bugs in the changes |
| `/test [file or topic]` | writes and runs tests for the changed code |
| `/init` | studies the project and writes `AGENTS.md` |
| `/commit [message]`, `/pr` | commits, and writes the message if you do not; opens a pull request filled in |
| `/undo` | goes back to an earlier message, and the files too if you want |
| `/compact`, `/context` | frees up context, shows what fills it and what it cost |
| `/remember <note>` | adds a note that applies to this project from now on |

`@` mentions a file, `!` runs a command yourself and adds its output. A Markdown file in `.rcode/commands` becomes a command of its own.

**Skills** are instructions for one kind of work. The model sees only their names and loads the text when it fits. Built in: `browser-use`, `frontend-design`, `threejs`, `threejs-video`, `game`, `video`, `discord-bot`, `publish`, `github`, `data`, `debugging`, `security-review`, `documents`, `skill-creator`. RCode also finds the skills in `.agents/skills` and `.claude/skills`, in the project and in your home folder. To add more, paste a GitHub link under Settings, Skills; only add those of people you trust, because the agent follows them.

**MCP servers** add more tools, over stdin or HTTP (*Settings > MCP*).

## See the page while it is made

When the agent writes an HTML page, or a server it started answers, the page opens in the **Preview** tab and follows every change. Projects with a `dev` script can be started from there. Press **Point** and click on a part of the page, or on a spot in a 3D scene, to say what you mean; its selector, styles and, with React, Vue or Svelte, its source go along with your message. Errors of the page appear below it, with a button to have them fixed.

Servers keep running in the background. You see their output and can stop them above the message field.

## Review what it did

Every task shows its changes as a diff. Undo one file or all of them, or click a line to leave a note for the next message. Git, files, a terminal and the agent's browser are in the same panel. With **Separate copy**, a task works in its own Git worktree and branch, so several can run at once.

![The changes of a finished task](docs/images/changes.en.png)

## Share it

Files the agent makes for you appear as cards in the conversation; pictures, sound and video play there. The menu of a task packs the project as a zip archive or saves the conversation as a page that opens in any browser. The archive leaves out ignored files and files that usually hold keys, such as `.env`. Look through both before you send them.

## Memory, helpers, phone

Say "remember that ..." and later tasks know it. Large jobs can be split among helper agents, which costs more tokens. Under Settings, Phone a QR code lets a phone in the same network watch tasks, write, approve and stop. The connection is not encrypted: use it in your own network only.

## Its own look

Ask for it: "make the theme pink", "add a cat that walks along the bottom". RCode writes `~/RCode-tema/custom.css` and the window changes at once. For new behaviour it writes `custom.js`; the window shows you the code and runs it only if you allow it, because it has all the rights of the window. Reset under Settings, Appearance.

## Discord status

Make an application called RCode at discord.com/developers and paste its Application ID under Settings, Appearance. You choose what your profile shows; file names and the text of a task are never sent.

## Updates

RCode asks GitHub twice a day whether there is a new version and, by default, installs it; it applies the next time RCode opens. Switch either off under Settings, About.

## Memory and tokens

| | Private memory |
|---|---|
| RCode itself | 5 to 6 MB |
| its window, as a Chrome with its own profile | about 190 MB |
| its window in the browser you have open anyway (*Settings > Appearance*) | about 25 MB more |

Measured on Linux with Chromium while no task was running. What your browser takes depends on its version and your screen. The agent's own browser and MCP servers start when they are needed and stop after three idle minutes.

To save tokens, RCode keeps its instructions and tool list unchanged so that prompt caches work, shortens old tool output in batches, summarises a conversation at 80,000 tokens, and does wide searches in a separate conversation, with a cheaper model if you set one. *Settings > Usage* shows what each model cost, and *Settings > Model* has a spending limit per message for models with a known price.

## Your data

- Everything stays on your computer. RCode has no server and collects nothing. Requests go to the provider you picked, to the pages and servers your task uses, and, for updates, to GitHub.
- Settings, keys and conversations are in the `rcode` folder of your system's configuration directory. **Keys are not encrypted.** On Linux and macOS only your user can read the file.
- The window talks to a local server on `127.0.0.1` that accepts only requests with a secret made at every start.

## Good to know

- macOS builds are made automatically and have not been tried by hand yet. The same is true for a window started from WSL.
- The preview needs Chrome, Edge or Firefox. In Safari, its addresses ending in `.localhost` may not open.
- Tools need a model that supports tool calls. Small local models often do badly at this, and Ollama needs a context of at least 32,000 tokens.

## Contribute

[CONTRIBUTING.md](CONTRIBUTING.md) says how to build and test, [docs/architecture.md](docs/architecture.md) how the code is put together.

[MIT](LICENSE). Fonts, marks and libraries of others are listed in [THIRD-PARTY.md](THIRD-PARTY.md).
