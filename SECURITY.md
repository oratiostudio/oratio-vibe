# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Use GitHub's private reporting instead:
**Security tab → "Report a vulnerability"** on this repository. Include what you found, how to reproduce it, and
the impact you expect. You'll get an acknowledgement, and we'll coordinate a fix and disclosure with you.

## Scope

Project Explorer runs on your machine, reads local folders and git repositories by calling the `git` CLI, optionally asks
`gh` for open pull requests, and can start VS Code, a Terminal running `claude`, or your browser. Issues of particular interest:

- a way to make the app write to a repository, or run a command other than the fixed ones it uses;
- command or argument injection through repository data (branch names, file paths, roadmap text, commit messages) into the
  launchers, in particular the shell command built for "Open in Claude";
- a launcher that can be pointed outside a project folder, or at a link that is not `https://github.com/`;
- anything that lets repository content run code or reach the app's IPC commands (e.g. via the webview or a Mermaid label);
- ways to make the MCP server write, or to act on a folder other than the one it was started with, including through
  prompt injection in roadmap text, branch names or commit messages;
- weaknesses in the build/release pipeline.

## How the project defends itself

- The scanner only runs `git` and `gh` query commands and reads files. The launchers in `src-tauri/src/lib.rs` accept only a
  folder that has `.git` or `.github`, keep file paths inside it, single-quote and escape everything they hand to a shell or
  AppleScript, and never let a prompt start with `-`. They have unit tests.
- The one write into a project is the *Create prompts/dev-lead.md* button: it writes the bundled starter prompt with
  `create_new` (never overwrites), refuses a `prompts` entry that is not a folder inside the project, and has unit tests.
- Approving a run (the Run tab) writes two files, a Markdown hand-off and a JSON record, to the app's own data folder and
  never into a project; every item file and the lead prompt must resolve inside the project. The hand-off prompt is fixed
  text that carries no tracker text; item text sits in delimited data blocks, one line each, with the closing delimiter
  neutralised. The quoting for the macOS, Windows (PowerShell `-EncodedCommand`) and Linux launchers is unit-tested, and one
  test runs the generated command in a real shell to check a hostile prompt arrives as one untouched argument. The app starts
  no unattended session and has no write tool in its MCP server.
- Diagrams are rendered with Mermaid's `strict` security level; clicks are handled by the app, not by Mermaid.
- CI runs CodeQL (JavaScript/TypeScript, Rust, GitHub Actions), `cargo audit`, `npm audit`, Clippy, and dependency
  review on pull requests. Dependabot keeps npm, Cargo and GitHub Actions dependencies current.
- All third-party GitHub Actions are pinned to full commit SHAs, and workflows request least-privilege tokens.
- Release builds are not code-signed yet. Every release file carries a GitHub build-provenance attestation; see
  "Verify a download" in the README.
