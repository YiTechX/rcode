---
name: security-review
description: Looking for security holes in a change or a whole project, without changing anything. Use it when the user asks whether code is safe, or before something with logins, payments, uploads or other input from outside is published.
read-only: true
---

# Security review

What to look at: $ARGUMENTS
If that is empty, take the changes that are not committed yet and those of this branch. If there are none, take the parts of the project that handle input from outside.

Change nothing. Commands that only read, such as `git diff`, `git log` and `git show`, are fine.

## How to go about it
1. List the ways in: routes, forms, uploads, messages, command-line arguments, files and settings that others can write.
2. Follow each value from there to where it is used: a query, a shell, a path, a page, a request, a permission check.
3. Ask at every step what happens if someone sends something else on purpose.

## What to check
- **Who may do this:** every route that reads or changes data checks who is asking, and also whether that record belongs to them. An id from the address is not a permission. Checks that exist only in the interface do not count.
- **Injection:** SQL put together from strings, shell commands with input in them, templates, `eval`, unsafe loading (`pickle`, `yaml.load`, Java and PHP objects).
- **Pages:** `innerHTML`, `dangerouslySetInnerHTML`, `v-html`, links that allow `javascript:`, `postMessage` without a check of the origin.
- **Files:** paths built from input (`../`, absolute paths, links), uploads without limits on type and size, archives that unpack outside their folder.
- **Requests to addresses from input:** internal addresses, redirects, other schemes.
- **Sessions:** cookies without `HttpOnly`, `Secure` and `SameSite`, tokens that never expire, reset links that can be guessed or used twice, actions without protection against forged requests, CORS that accepts every origin with cookies.
- **Secrets:** keys in the code, in the history, in what is sent to the browser, in logs and error pages. Passwords need argon2, bcrypt or scrypt; tokens need a secure random source.
- **Money and limits:** prices or amounts taken from the client, negative numbers, the same request twice at once, no limit on login attempts, body size or list length.
- **Language models:** text from outside that can trigger tools, secrets in prompts, model output that is run or shown without a check.

## The report
Order by severity. For each finding:
- **Critical, high, medium or low**, and `file:line`
- what someone sends and what they get from it, as a concrete example
- the smallest fix

Report only what you have followed through the code. If one step is an assumption, say so. Leave out style, missing headers that change nothing, and what the framework already prevents. If you found nothing, say that, and name what you did and did not look at.
