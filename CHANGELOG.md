# Changes

## 0.11.1

- A call that waits for approval says so instead of "running", and a risky one is marked in amber.
- A folded group of steps is a small framed line with the number of changed lines.
- Ctrl+K also opens providers, skills, appearance and usage.

## 0.11.0

- A new look: black, the page as a framed sheet, a greeting in the middle, the folder joined to the message box, suggestions as small buttons, and skills and phone in the side bar.

## 0.10.1

- Companions are redrawn: one flat colour, a soft rim, a shape of their own and a face of two strokes.

## 0.10.0

- Companions: pick one of eight under Settings, Appearance; it hops while a task runs.
- Helpers now use the model of the task, know the shell and the project's instructions, and report back when they run out of steps.

## 0.9.1

- A thought that comes as a short summary shows that sentence instead of "Thought", and summaries that arrived stuck together are set apart.

## 0.9.0

- Discord status: enter a Discord application ID under Settings, Appearance, and your profile shows what RCode is doing, the model, plan progress and changed files, with buttons to get RCode. Off by default; you choose what it shows, and file names and task text are never sent.

## 0.8.0

- RCode can change its own look: ask for a colour theme or a little pet. It writes `~/RCode-tema/custom.css`, which applies at once. For new behaviour it can also write `custom.js`, which runs only after you have seen it and allowed it. Settings, Appearance resets both.

## 0.7.0

- Memory: the agent can note a preference or a fact for later tasks. It asks first; the notes are under Settings, Project and Model.
- Helpers: large jobs can be split among several agents that work at the same time, under the same permissions.
- Phone: watch tasks, write, approve and stop from a phone in the same network. Off until you switch it on under Settings, Phone.

## 0.6.0

- RCode tells you about new versions and installs them by itself; they apply the next time it opens. A download is only installed if its checksum matches the one GitHub names and the new program runs. Both can be switched off under Settings, About.

## 0.5.3

- The plan and the other lists above the message box open upwards and no longer cover it.

## 0.5.2

- New skill `threejs-video`: renders a Three.js scene frame by frame to a smooth MP4. It needs Node, ffmpeg, and Chrome or Edge.

## 0.5.1

- More movement: the message box travels from the home screen to its place, the marks of the open task and tab slide, steps and paragraphs come in softly, and the theme fades over.

## 0.5.0

- Six new skills: games, video and sound, Discord bots, publishing, GitHub, and data with charts.
- Movement: menus grow out of their button, sheets and messages come up softly, the mark of a choice slides. It stays off if your system asks for less movement.
- Add skills from GitHub: paste a link in the settings and choose. Skills made for other agents work too.

## 0.4.1

- Calmer colours: the side bar, the page and the boxes on it are now easy to tell apart, and small text is easier to read.
- The home screen says what each suggestion does.
- The settings are in groups.

## 0.4.0

- Files the agent hands over appear as cards in the conversation. Pictures, sound and video play right there.
- The file tab plays sound and video and shows PDF files.
- Pass on your work: the project as a zip archive, without ignored files and without files that usually hold keys, or a conversation as a page that opens in any browser.

## 0.3.1

- Links to files of the project in an answer can be clicked. They used to stay plain text.

## 0.3.0

- Live preview: the page the agent makes, or the server it starts, opens next to the conversation and follows every change.
- Point at a part of the page, or at a spot in a 3D scene, to say what you mean. Errors of the page can be sent to the agent with one click.
- Background commands keep their output, show their address and can be stopped. The model hears when one ends.
- The model knows the window, so it can say where to look.
- When a service fails, the window says why while it waits to ask again.
- Spending limit per message.
- Open a task's folder in the file manager or a file in your editor; copy a conversation as Markdown.

## 0.2.0

The first version.

- Works with Claude, OpenAI, Gemini, OpenRouter, DeepSeek, Grok, GLM, Kimi, Ollama, LM Studio, and other services that speak the format of OpenAI or Anthropic.
- Five modes from Plan to Full access, and a sandbox for commands on Linux and macOS.
- Reads and changes files, runs commands and servers, uses a browser, reads and searches the web, connects to MCP servers.
- Commands that do more than fill in a prompt: `/plan`, `/fix`, `/goal`, `/review`, `/test`, `/init`, `/commit`, `/pr`, `/undo`, `/compact`, `/context`, `/remember`.
- Seven built-in skills, and support for the skill folders of other agents.
- Keeps going when a service is busy: it waits as long as the service asks, counts down, asks again if an answer breaks off, and goes on without a picture that the service refuses.
- Panel with changes, Git, files, terminal and the agent's browser. Tasks can work in a separate Git worktree.
- Runs in a window or in the terminal, in English and Turkish.
