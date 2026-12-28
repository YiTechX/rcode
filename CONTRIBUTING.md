# Contributing

Bug reports and small fixes are welcome as they are. For anything larger, open an issue first, so that nobody writes something that does not fit. *Türkçe yazabilirsin.*

## Build and test

You need [Rust](https://rustup.rs) 1.89 or newer, and Chrome, Edge or Chromium.

```sh
cargo run -- path/to/a/folder
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

The tests start a small provider of their own, so they need no key and no internet. Those for the browser are skipped if none is installed; `RCODE_BROWSER` sets its path.

Set `RCODE_HOME` to an empty folder to try something without touching your own settings.

On Linux, a program for Windows is built with `cargo build --release --target x86_64-pc-windows-gnu` (package `mingw-w64`), and one that runs on any Linux with `--target x86_64-unknown-linux-musl` (package `musl-tools`).

## What makes a change easy to accept

- It does one thing, and says why.
- It follows [the rules in docs/architecture.md](docs/architecture.md#rules-that-hold-everything-together).
- Behaviour that can break has a test. `agent_tests.rs` shows how to script a conversation in a few lines.
- It costs nothing when it is not used: no new process, no words added to every request, no dependency where twenty lines do.
- Texts are short, plain, and in both languages. If you do not speak Turkish, write the English one twice and say so.
- Changes to the window come with a picture, in the dark and the light theme.

RCode leaves out what few people would use. A skill, a command in `.rcode/commands` or an MCP server is often the better place for an idea.

## Releases

1. Set the version in `Cargo.toml`, run `cargo check`, and describe the changes in `CHANGELOG.md`.
2. `git tag v0.3.0 && git push origin v0.3.0`. GitHub builds the programs and drafts the release. Look at it and publish it.

**Signing for Windows.** *Smart App Control* runs a program it does not know only with a certificate from an authority that Windows trusts. [SignPath Foundation](https://signpath.org) signs open source projects for free, [on some conditions](https://signpath.org/terms): the project is public, has a release already and has some reputation, and everybody in the team uses a second factor to sign in. Once it has accepted the project:

1. Install its GitHub app for this repository, and create the project `rcode` with the signing policy `release-signing` and this artifact configuration:

   ```xml
   <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
     <zip-file>
       <pe-file path="rcode.exe" product-name="RCode">
         <authenticode-sign/>
       </pe-file>
     </zip-file>
   </artifact-configuration>
   ```

2. Add the variable `SIGNPATH_ORGANIZATION` (the id of your organisation there) and the secret `SIGNPATH_API_TOKEN` to this repository. From the next tag on, the workflow has the program signed. It waits up to two hours for your approval at SignPath.
3. Add the *Code signing policy* its conditions ask for to the README, and take out the note that the releases are not signed.

By sending a change you agree that it is published under the [MIT licence](LICENSE).
