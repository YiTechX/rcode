---
name: discord-bot
description: "Building or repairing a Discord bot or webhook: slash commands, buttons, forms, moderation, tickets, roles, music, hosting. Use it for discord.js, discord.py and similar projects."
---

# Discord bots

Take the library the project uses. For a new bot: discord.js (Node) or discord.py (Python), whichever the user knows. Read its documentation for the installed version with `web_fetch`; both changed a lot between major versions.

## The token
- It comes from an environment variable or `.env`, never from the code. Add `.env` to `.gitignore` before the first commit and make an `.env.example` without the value.
- Never ask for it in the conversation. Tell the user in which file and line to put it. If a token was ever committed or posted, it must be reset in the Developer Portal; deleting the message is not enough.

## What the user must do themselves
Give these as short steps, because you cannot do them:
1. discord.com/developers/applications → New Application → Bot → Reset Token, and put it into `.env`.
2. Switch on under *Privileged Gateway Intents* only what the bot needs: *Message Content* to read ordinary messages, *Server Members* for joins and member lists.
3. Installation: scopes `bot` and `applications.commands`, and only the permissions it needs. Not Administrator.

## Building
- Slash commands instead of `!commands`: they explain themselves and need no message content.
- While developing register commands for one server; they appear at once. Register globally when finished. Do it in a separate script, not at every start.
- **Answer within 3 seconds.** If the work can take longer, defer the reply first and edit it afterwards. This is the most common cause of "The application did not respond".
- Private answers (errors, settings) as ephemeral.
- Buttons and menus must work after a restart: put what they need into `custom_id` (at most 100 characters) and handle them in one place, not in a collector that is gone after the restart.
- Check permissions on the server side in every command, and also that the bot's own role is above the role it is to give or the member it is to ban.
- Catch errors per command: log them, tell the user something short, and keep the bot running.
- Do not send user text with mentions switched on: `allowedMentions: { parse: [] }`.
- Keep data that must survive a restart in SQLite, not in a variable.
- The library waits for rate limits by itself. Do not send messages to many members or rename things in a loop; that gets bots banned. No self-bots: automating a user account breaks Discord's rules.

## Checking
Without a token you can still load every command file, build its JSON and test the logic apart from Discord. Say clearly that the bot was not online. With a token in `.env`, start it as a background command, look for the ready event and any error, and ask the user to try the command. Do not print the environment.

## Common errors
- `Used disallowed intents`: switch the intent on in the portal. - `Missing Access` or `Missing Permissions`: channel rights or the order of roles. - Commands do not appear: not registered, wrong application id, or the scope is missing; reload Discord. - Message text is empty: the Message Content intent.

## Running it all the time
It stops when the computer sleeps. Offer a small server with `systemd`, or Docker with `restart: unless-stopped`. Hosts that put an app to sleep without web requests do not suit a bot.
