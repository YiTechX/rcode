---
name: frontend-design
description: Designing web pages, components and app screens with a look of their own. Use it when building or restyling anything people will see in a browser, unless the project already has a design system that settles the look.
---

# Designing interfaces

If the project has colours, components or a brand already, use them; then only the parts on layout, behaviour and looking at the result apply.

## Decide before you write code
- Who opens this, on what device, and what should they see or do first?
- What does the subject look like in real life? A bakery, a synthesizer shop and a tax tool have their own materials, colours, shapes and words. Take the design from there, not from other websites.
- Pick one idea that carries the page: an unusual layout, very large type, a picture, one interaction. Everything around it stays quiet.

Tell the user the direction in one sentence, then build it.

## What gives a template away
Leave these out unless the user asks for them:
- violet or blue gradients, gradient text, glowing blobs, glass on everything
- a centred hero with a small pill above the title, two buttons, and three equal cards with icons below
- emoji as icons, or an icon in a tinted square above every heading
- the same corner radius, shadow and padding everywhere, cards inside cards, a coloured line on the left of a box
- invented numbers, logos and customer quotes
- words such as seamless, elevate, unleash, next-generation
- everything fading in while scrolling

## Type
- One family with several weights is usually enough, two at most. The largest text is at least 2.5 times the size of the body text.
- Body 16 to 18px, line height 1.5 to 1.6, at most 70 characters per line. Large headings: line height 1.0 to 1.15 and slightly tighter letters.
- `text-wrap: balance` for headings, `pretty` for paragraphs, `font-variant-numeric: tabular-nums` for figures that change or line up.
- Put font files into the project (woff2, `font-display: swap`) instead of linking to a font service. Without one, use `system-ui`.

## Colour
- One neutral scale with a slight tint and one accent. The accent is only for what can be pressed or matters right now.
- Name colours by role as CSS variables: `--bg`, `--text`, `--muted`, `--line`, `--accent`.
- Contrast: 4.5:1 for text, 3:1 for large text and controls. The muted text is the one that fails, so calculate it.
- A dark theme gets its own values, not inverted ones: no pure black, calmer accents, `color-scheme: dark`.

## Layout
- All spacing from one scale: 4, 8, 12, 16, 24, 40, 64, 96. What belongs together is close; use space to separate things before you use lines and boxes.
- Grid and flex with `gap`. Few shared edges that everything lines up with.
- Sections differ: wide, offset, dense, empty. The same block five times makes a template.
- At 390px nothing scrolls sideways, and everything that can be tapped is at least 44px high.

## Behaviour
- Every control has hover, `:focus-visible`, pressed and disabled. Every list has an empty, a loading and an error state that say what to do next.
- Movement takes 120 to 250ms and uses only `transform` and `opacity`. One planned moment is better than ten small ones. Respect `prefers-reduced-motion`.
- `button` for actions, `a` for places, a `label` for every field, one `h1`, headings in order.

## Words
Write the text for this subject and in the user's language: what it does, concretely. A button says what happens ("Save changes", not "Submit"). If facts are missing, leave a visible placeholder and list it in your answer.

## Look at it
1. Open it in the browser and take a screenshot, wide and with `mobile: true`.
2. Look at it as a stranger. Where does the eye go first? What is crooked, cramped, or as loud as something more important?
3. Fix the three worst things and look again. Do this at least twice.
4. Try long texts, an empty state, the dark theme if there is one, and read the console.
