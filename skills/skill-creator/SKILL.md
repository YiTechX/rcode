---
name: skill-creator
description: Turning work the user does repeatedly into a skill, or improving one. Use it when the user wants something to be done the same way every time, or asks for a new skill or slash command.
---

# Making a skill

A skill is a folder with a `SKILL.md`. RCode shows only its name and description until it is needed, so it costs almost nothing while it is not in use.

## 1. Find out what it is for
Take it from the conversation if the work was just done here: the steps, the corrections the user made, the result they liked. Otherwise ask, one question at a time: what triggers it, what goes in, what a good result looks like, what went wrong before.

## 2. Choose the place
- Only this project, shared through Git: `.rcode/skills/<name>/SKILL.md`
- All projects: `.agents/skills/<name>/SKILL.md` in the home folder, where other agents find it too. That is outside the workspace, so the user is asked. If it is refused, give them the text to paste under Settings, Skills.

The name is short, in lower case, with dashes. The user calls it with `/name`.

## 3. Write it

```markdown
---
name: release-notes
description: Writing release notes from the Git history. Use it when the user asks for release notes, a changelog or "what is new".
---

# Release notes

1. `git describe --tags --abbrev=0` gives the last version, `git log <tag>..HEAD --oneline` the changes since then.
2. Keep what users notice. Leave out refactoring, tests and dependency updates.
3. Write one line each, starting with what people can do now: "You can now sort the list by date."
4. Put it at the top of `CHANGELOG.md` and show it to the user before committing.
```

- **The description decides whether it is ever used.** Say what it does and when, in words the user would say. One line, at most 300 characters.
- Write down what a good model cannot know: the order of steps, exact commands, names, limits, taste, mistakes that happened before. Leave out general knowledge.
- Say what to do, and give the reason if it is not obvious. One complete example is worth more than a page of rules.
- Stay below 60 lines. Longer material goes into files next to it, with a line that says when to read which.
- `$ARGUMENTS` is replaced by what the user types after `/name`.
- Optional in the header: `read-only: true` if it must not change anything, `disable-model-invocation: true` if only the user may start it.

## 4. Try it
Go through one real case using only what the text says. Wherever you had to guess, the text is missing something. Then tell the user the command and what it does.
