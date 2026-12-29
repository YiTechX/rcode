---
name: customize
description: "Changing RCode itself (this app, its window): theme colours, fonts, animations, a pet, new buttons or panels. Use it whenever the user wants RCode to look or behave differently."
---

# Changing RCode's window

RCode reads one extra style sheet: `~/RCode-tema/custom.css`. It comes after RCode's own styles and applies within a few seconds, without a restart. Write it with write_file or edit_file under exactly that path. Read it first if it exists and keep what the user added before.

Use CSS wherever it is enough. For new behaviour write `~/RCode-tema/custom.js` (see Script). Files from the internet are blocked. What the script cannot do means changing RCode's source code (github.com/YiTechX/rcode, Rust) and building it again; say so if asked.

## Colours

Set these on `:root` and `:root[data-theme=light]` (the user may use either theme):

`--bg` page, `--side` side bar, `--box` boxes, `--pop` menus and dialogs, `--fill1` `--fill2` `--fill3` hover layers, `--line` borders, `--tx` `--tx2` `--tx3` text from strong to faint, `--main` `--main-hover` `--on-main` main buttons, `--link`.

A colour theme changes backgrounds, borders and main buttons together. Keep text easy to read: dark text on light backgrounds, light on dark.

## Parts of the window

`#side` side bar, `#main` conversation, `#panel` right panel, `.comp` message box.

## A pet

Use `body::after` with `position: fixed`, `pointer-events: none`, `z-index: 50`, and draw it as an SVG in a `data:image/svg+xml,` address (write `#` as `%23`). Move it with `@keyframes` on `transform` only, and stop the movement under `@media (prefers-reduced-motion: reduce)`. Do not let it cover the message box.

## Script

`~/RCode-tema/custom.js` runs in RCode's window as an ES module. The window shows the code to the user and runs it only after they allow it, again after every change, so tell them to expect that question and keep the file short and readable. It runs when the page is already there. Add your own elements to `document.body` with `createElement`; do not use `innerHTML`, inline handlers or `eval` (blocked). Do not read the token or call RCode's API unless the user asked for something that needs it, and then say so.

## Never

Do not send anything about the user anywhere. Do not hide or move buttons, approval cards or settings. If the window looks broken, the user can reset the look under Settings, Appearance, or delete the file.
