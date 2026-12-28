---
name: publish
description: Putting a website, app or server online, connecting a domain, or finding out why the published version does not work. Use it for GitHub Pages, Cloudflare, Netlify, Vercel, Docker or an own server.
---

# Going online

Publishing makes something visible to everyone. Prepare everything, then ask once before the step that does it, naming what goes where. Do not create accounts or paid services, and do not choose a paid plan.

## 1. What is it?
- **Only files** (HTML, CSS, JS, or a build that ends in `dist`, `build` or `out`): GitHub Pages, Cloudflare or Netlify. Free and enough.
- **Framework with a server part** (Next.js, Nuxt, SvelteKit): the host the project already has settings for, otherwise one with an adapter for it.
- **Own server, database, sockets, bot:** Docker or `systemd` on a server. A host for static files cannot run it.

Look for existing settings first (`wrangler.toml`, `netlify.toml`, `vercel.json`, `.github/workflows`, `Dockerfile`) and stay with them.

## 2. Before it goes out
- Run the real build and open its result through a local server, not the development version.
- Search for secrets in the build as well as in the code: everything in browser code is public, also variables that begin with `VITE_` or `NEXT_PUBLIC_`. Keys belong on the server. `.env` must be in `.gitignore`; check with `git ls-files | grep -i env` whether it was committed before. If so, the key must be replaced.
- Addresses: no `localhost` left. File names in the right case, because servers tell `Logo.png` from `logo.png` and Windows does not.
- Title, description, icon and preview picture are there, and it works on a phone.

## 3. Publishing
Sign-ins happen in the user's terminal or browser. Give them the command (`npx wrangler login`, `gh auth login`) and wait; never ask for a password or token in the conversation.

- **GitHub Pages:** the page is at `/repo/`, so addresses beginning with `/` break. Set the base path (`base: '/repo/'` in Vite) or use relative ones. Folders beginning with `_` need an empty `.nojekyll`. Private repositories need a paid plan.
- **Page with its own routes:** reloading `/about` gives 404 until every address leads to `index.html`. Set the host's redirect rule.
- **Own server:** app as its own user, not root; listens on 127.0.0.1; Caddy or nginx in front for HTTPS; restarts by itself; only ports 22, 80 and 443 open. Back up the database before each update.
- **Domain:** tell the user the exact records (type, name, value). It can take from minutes to a day. Do not remove MX records; mail depends on them.

## 4. Look at the real address
Open the public address with `browser_open`, also as a phone: page, console errors, one inner page after reloading, one form. "Build succeeded" does not mean that it works.

If it works locally but not online, compare in this order: build log, version of Node or Python, environment variables at the host, upper and lower case, base path, cache.

Finish with the address, how to publish the next version in one command, and how to go back.
