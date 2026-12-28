# How RCode is put together

One program, two halves. The **engine** (`src/`) runs the agent and a small web server on `127.0.0.1`. The **interface** (`ui/`) is plain HTML, CSS and JavaScript, compiled into the program and shown in a Chrome or Edge window without an address bar. They talk through a JSON API and one WebSocket, so either half can be replaced: `rcode -p` uses the engine without any window.

## The way of a message

```
composer.js          POST /api/sessions/ID/send
api/tasks.rs         agent::send        expands /commands, adds project notes, saves the message
agent.rs             drive              the loop, until the model calls no more tools
  llm/               stream             asks the model; pieces go to the window as they arrive
  tools.rs           prepare            checks the arguments, says what the call is about to do
  policy.rs          decide             allow, ask or deny, depending on the mode
  agent.rs           wait_for_user      shows the approval card, if it has to ask
  tools.rs           execute            does it; the result goes back to the model
stream.js, thread.js                    draw what comes over the WebSocket
```

Before a run may end, `may_end` checks what was asked for: the project's check command, the command of `/fix`, or the condition of `/goal`. A failure goes back to the model.

## Files

| | |
|---|---|
| `main.rs`, `cli.rs` | start, options, running without a window |
| `app.rs` | what everything shares: settings, tasks, browser, MCP |
| `agent.rs` | the loop, approvals, checks, summaries, exploring |
| `agent_tests.rs` | the whole loop against a scripted provider |
| `policy.rs` | modes, risky and harmless commands, project rules |
| `tools.rs`, `shell.rs`, `browser.rs`, `web.rs`, `mcp.rs` | what the model can do |
| `background.rs`, `detect.rs` | commands that keep running; what a project can be started with and which pages it has |
| `preview.rs`, `ui/page.js` | the live preview: a second local server that shows files or passes on a project's server, and the script it adds to every page |
| `llm/` | the wire formats: `chat` (most services), `responses` (OpenAI), `messages` (Anthropic); `refusal` learns what a server does not support, `pace` leaves a busy one alone |
| `commands.rs`, `skills.rs` | slash commands and skills |
| `session.rs`, `config.rs`, `usage.rs` | what is saved, and how |
| `git.rs`, `projects.rs`, `window.rs` | worktrees and diffs, folders for new projects, opening windows |
| `server.rs`, `api/` | the local server and its routes |

In `ui/js`, `state.js` holds what is known, `shell.js` puts the window together, `thread.js` draws a conversation, and every tab of the panel is a module of its own.

## Rules that hold everything together

- **Every tool call passes `policy::decide`.** A new tool gets its `Action` in `tools::prepare`; nothing runs before that.
- **The history only grows** while a task runs. The system message and the tool list never change in between, otherwise the provider's prompt cache is lost. `session::prune` shortens old output in large steps for the same reason, and not at all for Anthropic, whose signed thoughts would become invalid.
- **Locks are short.** `data.lock()` is never held across an `.await`, nor in the arguments of a call that locks again, such as `app.add(...)`.
- **What people read is written twice,** where it is used: `msg!("{n} dosya", "{n} files")` in Rust, `L('dosya', 'files')` in JavaScript. What the model reads is English.
- **Text of a model or a tool is never markup.** `h()` inserts text as text; only `markdown.js` makes HTML, and it escapes its input first.
- **A previewed page is a stranger.** It has its own port and random host name, never gets the secret of the window, and talks to it only through `postMessage`, whose origin is checked on both sides.
- **The window stays calm.** Black or white surfaces, thin lines, one grey for hover. No gradients, shadows on the page, or bouncing. Things that move use `transform`, are laid out once, and stay below 7 ms per frame, so that 144 Hz screens keep up.
- **Nothing loads from the internet.** The page's policy forbids it.

## Adding something

**A tool.** Describe it in `tools::schema` (every word there is sent with every request), say what it does in `prepare`, run it in `execute`, and give it a verb in `thread.js`. The test `definitions_stay_small` guards the size.

**A slash command.** If it starts work, add it to `BUILTIN` in `commands.rs` and write its prompt in `expand`. If it only concerns the window, add it to `LOCAL` in `ui/js/commands.js`.

**A skill.** Put a `SKILL.md` into `skills/<name>` and add a line to `BUILTIN` in `skills.rs`.

**A service.** Add an entry to `SERVICES` in `ui/js/services.js`, and its environment variable to `KNOWN_KEYS` in `api/settings.rs`. If it refuses part of a request, teach `llm/refusal.rs` what to leave out instead of testing for its name.

**A file of the interface.** Add it to the lists at the top of `server.rs`.
