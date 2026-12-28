---
name: debugging
description: Finding the real cause of a bug, a crash, a failing or flaky test, or something slow. Use it when the cause is not obvious at first sight, or when a first fix did not help.
---

# Finding the cause

No fix before you can say what is wrong and show it. A change that "might help" costs more time than it saves.

1. **See it happen.** Find the shortest command or the fewest clicks that show the error, run it and keep the output. If you cannot make it happen, say so and add logging where it would show, instead of guessing.
2. **Read all of the error.** The first error counts; later ones are often its echo. Go to the first line of the trace that belongs to this project, and read that code and its callers.
3. **Halve the distance.** Print the value in the middle between where it is right and where it is wrong, then take the half with the mistake. Did it work before? `git log --oneline -15 -- <file>` and `git bisect` find the change. Is there a similar case that works? Compare the two.
4. **One idea at a time.** Write it as a sentence: "X happens because Y". Pick the cheapest test that could prove it wrong. Undo every experiment that did not help before you start the next one.
5. **Fix it where the wrong value is made,** not where it blows up. A null check at the crash hides the bug. Search for the same mistake elsewhere.
6. **Prove it.** Run step 1 again, then the tests. If the project has tests, add one that fails without the fix.
7. **Clean up.** Read `git diff` and remove logs and experiments.

## After three attempts that failed
Stop changing code. List what you know for certain and what you only assumed, then check the assumptions:
- Does the file you edit really run? Put in an obvious error and see whether anything changes. It may be an old build, a cache, or a second copy.
- Are the version, folder, branch, port and environment variables what you think they are?
- Does the library do what you believe? Read its source or documentation for the installed version.

## Where to look first
- **Only on one machine:** versions (`node -v` against the lock file), environment variables, upper and lower case in paths, `\` and `/`, line endings, time zone, language settings.
- **Only sometimes:** order of asynchronous work, a missing `await`, state shared between tests, clock, random numbers, network. Run it 20 times in a loop and count failures before and after the fix.
- **Nothing happens at all:** an empty `catch`, a promise nobody waits for, a handler attached before the element exists, a request that failed quietly.
- **Slow:** measure before you change anything. Time the halves, look for work repeated in a loop (queries, layout, parsing), and change only the largest part.
- **More and more memory:** listeners, timers and caches that are never removed.
- **On a web page:** console errors from `browser_read`, the state with `browser_eval`, and requests with `performance.getEntriesByType('resource').filter(r => r.responseStatus >= 400).map(r => r.name)`.

## The answer
The cause in one sentence, what you changed, and how you checked it. If a part is still a guess, say which.
