# Codex Meter repository instructions

Before changing this repository, read `codex.md` completely. It is the development handoff, architecture map, macOS setup guide, test matrix, privacy contract, and release checklist for this project.

Always preserve these rules:

- The product runtime is Rust; the macOS desktop is Tauri 2 over the shared Rust service. Do not restore the frozen Python v0.15 runtime to `main`.
- Never persist prompts, responses, reasoning text, source code, commands, tool output, headers, cookies, tokens, keys, or credentials.
- Never delete, recreate, or overwrite a user's `~/.codex-meter` while developing, installing, upgrading, or rolling back. Use temporary or `target/`-scoped homes in tests.
- Keep day/week/month/all, project, optional account, remote, pricing, and desktop results consistent. Explain all unpriced data rather than silently dropping it.
- Treat root `Cargo.toml` as the version source and use `node scripts/sync-versions.mjs --write` after a version change.
- Run the relevant Rust, PTY, desktop, privacy, performance, installer, and first-launch checks described in `codex.md`.
- Do not create or push a release tag, publish artifacts, alter signing secrets, or update the public Homebrew Tap without explicit user authorization.

The legacy `document.md` is historical product planning, not an implementation authority.
