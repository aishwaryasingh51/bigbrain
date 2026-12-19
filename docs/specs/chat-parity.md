# Chat parity and polish: Spec

**Status:** draft 2026-12-19 (Opus + Neon). Targets release v0.3.0.

## Goal

The Big Brain chat box should do what the Claude Code and agy chat boxes do: paste and drop images, slash commands, `@` file mentions, interrupt and queue, copy. The screens also get a round of polish. Nothing here changes how the two brains are paired.

## Must do

**A. Image paste**
1. Ctrl+V in the chat box reads the clipboard image. macOS: osascript `«class PNGf»`, falling back to TIFF, converted with `sips -s format png`. Linux: `wl-paste` or `xclip` if present.
2. The image is always saved as PNG in a per-session temp folder under the TUI spool, and the folder is NOT deleted on a plain detach (q/^q), because the Claude and agy panes may still read the PNG. It is deleted when the pair is stopped, and spool image folders older than 24 hours are pruned on TUI startup. Claude models reject BMP, TIFF and HEIC, so nothing else is ever sent.
3. The input shows a chip `[Image #N]`. On send, each chip becomes the absolute file path in the message text. Both Claude Code and agy read image paths with their file tools.
4. If the clipboard holds no image, Ctrl+V changes nothing except a one-line notice. Plain text paste (bracketed paste) behaves as today.

**B. Drag and drop**
5. A bracketed paste made only of one or more file paths (shell-escaped spaces, quoted, or `file://` URLs) becomes attachment chips instead of text.
6. HEIC, TIFF and BMP images are converted to PNG. Other files are attached as plain paths. A path that does not exist stays ordinary text.

**C. Slash commands**
7. `/` at the start of the input opens a filtered menu (Up/Down, Enter or Tab picks, Esc closes).
8. Three groups. TUI-local: `/help`, `/cls` (clears the transcript view only), `/quit`. Shared, sent to both halves: `/compact`, `/clear` (clears both halves AND the view), `/model`, and `/usage` (sent as `/quota` to agy). `/clear` and `/compact` are confirmed working on agy 1.5.32, so they go to both halves. Slash commands are sent with `HC_TERMINAL_ID` removed from the `hc` environment so Herdr does not wrap them as a prompt. Half-specific: `/opus <cmd>` or `/neon <cmd>` sends only to that half (Claude: `/effort`, `/cost`, `/context`; agy: `/quota`, `/credits`).
9. Nothing is blindly broadcast. An unknown command shows a notice and sends nothing.

**D. @ mentions**
10. `@` opens a fuzzy file picker over the project: `git ls-files`, else `rg --files`, always excluding `target`, `.git`, `node_modules`, `.worktrees`.
11. `~/` expands to the home folder. The picked path is inserted, quoted if it has spaces.

**E. Interrupt and queue**
12. Esc pressed twice within 1 second while the brains are working, or a click on a Stop button, cancels the active turn in both panes. Claude Code gets Esc through `hc keys`. Both panes are interrupted with `hc interrupt` (esc on Claude Code and on agy 1.5.32, confirmed). It never quits the TUI.
13. A message sent while the brains are working goes into a queue strip above the input and is delivered when both halves are idle. A queued item can be removed (click or key).
14. The existing steer stays as an explicit choice: Alt+Enter means "steer now".

**F. Copy**
15. `c` on a focused transcript message copies it (`pbcopy`, or `wl-copy` on Linux). A short notice confirms.

**G. Polish**
16. Transcript: transport wrappers (`hc`, `pasted_content`, footers) are never shown. Inline markdown gains italic, links, tables and attachment chips.
17. Chat box: each screen's own placeholder shows; the generic "Ask Big Brain…" (`ui/mod.rs:681`) no longer masks it.
18. Brain view (internals only): the spark gist tag does not overlap the wordmark band; the shrunk mesh is cached instead of reallocated each frame; with 4–5 limbs the tip labels are staggered or truncated; compact-header particles stay off the edge rows.
19. Answering compact wings use `style_wing` and keep line 2, so Offline, Attention, QuotaOut and StandIn states show.
20. Agy telemetry (`telemetry/agy.rs`, `is_gemini`) recognises "helium".

## Edge cases

- Clipboard tool missing, command fails or times out: notice, no crash, no chip.
- Huge image: still saved and chipped; no size limit beyond disk.
- Deleting a chip removes its file reference; the file goes when the pair is stopped (or by the 24h prune).
- Chip text typed by hand is plain text, not a chip.
- Esc twice with nothing running does only what Esc does today (blur).
- Queue survives a screen change; it is cleared if a half goes offline, with a notice.
- Paths with spaces, quotes, unicode, or a trailing newline from Terminal drops.
- Never panic at any size, including 0x0. Menus and the queue strip shrink or hide when there is no room.
- `--no-mouse`: every action has a key; `--static` and reduce-motion: no animation in menus.

## Out of scope

- Changing the brain module's public API (BrainState, BrainWidget, Limb, Spark).
- Voice input, multi-pair features, Windows.
- Inline image preview in the terminal.

## Owner split

- **Neon:** brain-view polish (`tui/src/brain/*`, item 18), compact wings in `ui/answering.rs` (19), the agy helium fix (20), image paste and drag-drop path handling (1–6). Image and chip helpers live in `tui/src/attachments.rs`.
- **Opus:** slash router (7–9), `@` picker (10–11), interrupt and queue (12–14), copy (15), transcript, markdown and chat box polish (16–17).
- Each half works in its own git worktree with its own `CARGO_TARGET_DIR`, then merges into main after cross-review. Shared files (`app.rs`, `input.rs`): keep edits small and rebase often.

## How we verify

- In `tui/`: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`; and `bash tests/tui-launch.test.sh`.
- Unit tests per feature: path parsing and unescaping, chip-to-path expansion, slash routing table, `@` filtering and exclusions, queue ordering, double-Esc timing, markdown rendering.
- Live screenshots of every visible change, in hero and compact, with mouse off and `--static`.
- `--dump` at 0x0, 1x1, 20x5 and 140x40 never panics.
- Cross-review by the other half before merge. Only when everything passes: bump the version, update `CHANGELOG.md`, tag, push, release.
