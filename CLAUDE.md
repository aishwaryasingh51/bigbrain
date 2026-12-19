# Big Brain

Opus (Claude) and Neon (Gemini via agy) work as one brain. This repo holds the
rules, helper scripts and the terminal UI. Specs: `docs/tui/SPEC.md`, `docs/tui/VISUAL.md`.

## Status
The repo is public. Never commit personal data; the privacy gate below still applies.

## TUI (`tui/`)
Rust 2024, Ratatui 0.30 + tachyonfx 0.25 + crossterm 0.29 + clap. One binary: `bigbrain-tui`.
Run all commands from `tui/`:
- Build: `cargo build` (Linux needs the alsa-lib dev headers for `rodio`, e.g. `libasound2-dev` / `alsa-lib`)
- Sound cues are off by default: `--sound` or `BIGBRAIN_SOUND=1`; silent with `--static`/reduce motion. Check one: `bigbrain-tui sound-test answer|approval|spark`.
- Test: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check`
- Run: `cargo run -- --screen idle|thinking|answering [--t 1.0] [--static] [--ascii] [--reduce-motion] [--no-mouse]`
- Dump without a TTY: `cargo run -- --screen thinking --dump 140x40`
- Keys: with chat on (`--watch`) the input has focus: type, Enter sends (newline: ^j always, Shift+Enter where the terminal speaks the kitty keyboard protocol, backslash then Enter, Alt+Enter when idle; ^s or Alt+Enter steers now while the brains work), Enter while they work queues the message (strip above the box; ^x or a click on its x removes one; it sends when both halves are idle), Esc Esc within 1s while they work stops both and keeps the box focused (also the Stop button and ^c while working; never quits; an Esc that closes a menu does not count; Stop pauses the queue, Enter on an empty box resumes it, sending a new message also lets it go on), `/` opens the command menu (/help /cls /quit local, /clear /compact /model /usage shared, /opus or /neon to one half; unknown sends nothing), `@` opens the file picker (Up/Down, Enter or Tab picks, Esc closes), Esc (idle) leaves the box, ^c clears a draft (Up recalls it; on an empty box press twice to quit), ^q quits at once on an empty box and asks again when there is a draft, PgUp/PgDn scroll (past the top/bottom of an answer they step to the earlier/later turn), Tab expand split, ^b hero/compact. Editing: Alt/^+Left/Right word jump, ^w or Alt+Backspace delete word, ^k kill to end of line, ^a/^e line start/end, Up/Down recall sent messages (on the first/last line). A click never blurs the box in a chat, and typing while blurred refocuses it and inserts the key, so no text is lost. After a deliberate Esc on an empty box the shortcuts act: `c` copy, `x` unqueue, `?` help, Q Q stop the pair, i/Enter type, Up/Down/Home/End scroll. Demo and watch-only (no chat): q quits, 1/2/3 screens and Space pause only without live data. A failed send puts the text back in the box (or at the front of the paused queue) and removes the turn. The input limit is 20000 characters; a cut paste keeps a warning until the box is sent or emptied; a paste into a blurred box focuses it. `?` is the help card.
- Mouse (on by default): wheel scrolls the transcript (3 rows), click the chat box to focus and place the cursor, click the approval bar's Approve/Deny/Peek buttons (same gates as a/d/p, risky still needs a second click within 5s), clicking elsewhere keeps the box focused in a chat (only Esc leaves it). `--no-mouse` or `BIGBRAIN_MOUSE=0` hands the mouse back to the terminal (native text selection). Bracketed paste is on: pasted newlines stay in the box and never send.
- Approvals: a pending approval shows a bar above the chat box. On macOS, Esc then a/d/p is the primary route (Option rarely acts as Alt in terminals; Option+A/D/P only if it is Meta); elsewhere Alt+A approve, Alt+D deny, Alt+P peek also work. Esc focuses the bar, then a/d/p (plain a/d/p never act while typing). Risky commands (push, delete, secrets, config, ...) need a second press within 5s. Only the plain Claude Code yes/no prompt is answerable (key `1` / `esc`, verified on Claude Code 2.1.339); everything else is Peek-only. The command shown and risk-checked is NEVER parsed off the screen: each half writes the full command to `<spool>/<session>.<opus|neon>.pending` (`telemetry/pending.rs`); no fresh file, or several commands, means Peek-only. The screen only supplies the prompt shape and a whole-region staleness fingerprint. Agy parser plugs in at `approval::agy_prompt_stub`.
- Chat: `bigbrain-tui answer <session>` delivers the joint answer (markdown on stdin, `--help` shows the disagreement front matter). Messages go to the Opus terminal with `hc send` (`--relay <terminal>` overrides).

Do not commit a broken build. A Stop hook in `.claude/settings.json` runs build + test.

## Conventions
- `tui/src/brain/` is Neon's module. Its public interface (BrainState, BrainWidget,
  Limb, Spark, ...) is FROZEN: change only the inside of that directory, never the API.
- The app draws wing text after the brain and sets foreground only, never the background.
- Colours come from `tui/src/theme.rs` and go through `theme::map` for the colour tier.
- Never panic at any terminal size, including 0x0.

## Privacy gate (every commit)
No committed file may contain a home-directory path, a real person's name or an
email address (noreply commit trailers excepted). Use relative paths.

## Shipping a feature (standing rule)
- Every new feature in this repo goes: spec in `docs/specs/<feature>.md` (agreed by Opus and Neon) -> build -> cross-review -> all tests pass (`cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` in `tui/`, and `bash tests/tui-launch.test.sh`) -> live check with screenshots for anything on screen.
- Only when every check passes: bump the version by semver (major = breaking, minor = feature, patch = fix) in `tui/Cargo.toml`, add plain-English notes to `CHANGELOG.md`, commit, tag `vX.Y.Z`, push main and the tag to origin, then publish a GitHub Release for the tag with that version's CHANGELOG section as notes (`gh release create vX.Y.Z --verify-tag --title "Big Brain vX.Y.Z" --notes-file ... --latest`).
- If any check fails, do not bump, tag, push or release.
- Big Brain is public: every release is a public version release. No need to ask the owner when every check passes (the owner, 2026-12-13).
- (the owner, 2026-12-13.)

## Sensitive
Never read or print `.env`, keys, certificates or settings files holding secrets.
Deny rules in `.claude/settings.json` enforce this for reads.
