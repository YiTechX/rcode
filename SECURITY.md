# Security

## Report a problem

Please do not open a public issue. Use **Security > Report a vulnerability** on the GitHub page of this project. Say which version and system you use, and what someone could do with the problem. Fixes go into the newest version only.

## What to expect from RCode

An agent does what a model tells it to, and a model can be misled: by a file in the project, a web page, the output of a command. RCode tells the model to treat all of that as data, but no instruction prevents it reliably. What the agent is *able* to do is decided by the mode, and that is enforced by the program, not by the model.

| | Protects | Does not protect |
|---|---|---|
| **Plan** | refuses writes, clicks and all commands except a short list of read-only ones | reading: everything in the folder can be sent to your provider |
| **Safe** | shows every change and command before it happens | what you approve without reading |
| **Sandbox** (Linux, macOS) | commands have no network, write only inside the folder and cannot see `.ssh`, `.aws`, `.gnupg`, `.kube`, `.docker`, the logins of `gh` and `gcloud`, and RCode's settings | other files of your user can be read; code written into the folder runs with your full rights once *you* start it |
| **Turbo** | asks for commands that look risky, and for anything outside the folder | the list of risky commands is a guess from their text and easy to get around |
| **Full access** | nothing | |

Use **Sandbox**, a virtual machine or a container for projects you do not trust. Windows has no sandbox; there the Sandbox mode asks for every command instead.

## Details worth knowing

- **Keys** are stored as plain text in `config.json`, readable only by your user on Linux and macOS. The file tools cannot open that folder in any mode, but a command you allow in Safe, Turbo or Full access can. A key that RCode finds in an environment variable such as `ANTHROPIC_API_KEY` is copied there if you choose it.
- **Environment variables** whose names look like secrets are hidden from commands, except in Full access.
- **Project rules** (which commands may run without asking) are kept with your settings and not in the project, so a repository cannot give itself permissions. Its `AGENTS.md`, commands and skills are read, though. They can only make a run stricter, never freer.
- **MCP servers** run as normal programs outside the sandbox. Their tools ask in every mode but Full access.
- **The agent's browser** has its own profile and does not see the sign-ins of your everyday browser. If you sign in there, the agent can act with that account.
- **The window** gets its pages from a server on `127.0.0.1`. It answers only if the request carries the secret made at this start and if `Host` and `Origin` are its own, which keeps other web pages out. Programs that already run as your user are not kept out.
- **The live preview** comes from a second server on `127.0.0.1`, under a random name of its own, so a page in it cannot reach the window or its secret. It serves files of the project folder without hidden ones, or passes on the server of the project. Scripts of the page run as in your browser, with internet access, in every mode.
- **Text from the model** is shown escaped, and the page may load scripts and pictures only from RCode itself.
- **Undo** covers files the agent changed with its own tools, not what a command changed. Use Git for that.
