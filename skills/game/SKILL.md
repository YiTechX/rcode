---
name: game
description: "Making or improving a 2D game or the feel of any game: movement, collisions, enemies, levels, score, sound. Use it for browser games, and for Godot, Unity or Pygame projects. For 3D scenes load threejs as well."
---

# Making a game

A game is good when moving in it is already fun. Build that first, with plain shapes, and add the rest around it.

1. **One sentence.** What does the player do every second, what makes it harder, how does it end? Everything that does not serve the sentence waits.
2. **Smallest playable version.** Player, one danger, one goal, losing, starting again. Play it in the browser before you add anything.
3. **Then depth:** levels or rising difficulty, enemies that behave differently, a best score that is kept.
4. **Then feel and sound,** see below.

Take the engine of the project. For a new small game use one HTML file with a canvas and no library; it opens in the preview at once. Take Phaser for many sprites, tile maps or physics.

## The loop
- Fixed steps, free drawing. Add up the time that passed, update in steps of 1/120 s, then draw. Limit the time added per frame to 0.1 s, or a hidden tab makes everything jump.
- Never move by a fixed amount per frame: on a 144 Hz screen the game runs more than twice as fast.
- Keep state (positions, health, timers) apart from drawing. One value says where the game is: `menu`, `play`, `pause`, `over`.
- Reuse bullets and particles instead of creating them all the time.
- Canvas size: CSS size times `devicePixelRatio`, then scale the context. Otherwise it is blurry.

## Movement
- Speed up and slow down over 0.05 to 0.15 s instead of jumping to full speed. Normalise diagonals.
- Platformer: let the player jump up to 0.1 s after leaving an edge, remember a jump pressed 0.1 s too early, make a short press a low jump, and fall faster than you rise.
- Collisions: move along x and resolve, then along y and resolve. Fast objects need smaller steps, or they pass through walls. Hit boxes slightly smaller than the picture for the player, slightly larger for things to collect.
- Read keys by `event.code`, so that WASD works on every keyboard. Keep a set of keys held down, clear it when the window loses focus, and stop arrow keys and space from scrolling the page. Add touch if it may be played on a phone.

## Feel
- Every action answers at once: a flash of 0.05 s on a hit, a short stop, a few particles, a small shake that dies away in 0.2 s. Little of each. Offer to switch shaking off.
- Sound can be made without files: an oscillator and a gain that falls quickly. Browsers allow sound only after the first key or click.
- The player must see why they lost. Starting again takes one key and less than a second.

## Checking
Play it with `browser_open` and `browser_key`: does it start, can you win and lose, does restarting leave anything behind? Keys pressed through tools are slow, so for later levels put the state on `window` and set it with `browser_eval`. Look at a screenshot of every state, and read the console. Take the test hook out or tell the user about it.

Say how to play it, and what you could not judge, such as whether the difficulty is right.
