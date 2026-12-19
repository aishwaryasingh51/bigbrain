# Continuous stacked transcript: Spec

**Status:** draft 2026-12-19 (Neon + Opus). Targets release v0.4.0 (built after v0.3.2).

## Goal

Replace single-turn paging (`turn 1 of 2`, `PgUp for earlier`) with a Claude-Code-style continuous transcript where all turns stack top-to-bottom in one scrollable stream, wheel and keys scroll smoothly across every turn, user prompts wrap in full, and auto-follow pins to the bottom until the user scrolls up. `tui/src/brain/*` is untouched.

## Must do

1. **Stacked thread:** Render all `turns` chronologically inside one scrollable virtual document (each turn: wrapped user prompt card -> answer body -> optional disagreement card -> 1-row divider/gap). Remove single-turn paging (`view_back`, `step_turn`, `TURN_STEP_GAP_MS`, `"turn X of Y"` border label).
2. **Global scroll & auto-follow:** One `scroll` offset over the combined document (`0..=max_scroll`). `follow` defaults to `true` (pinned to bottom as turns/reveals grow). Scrolling up (`WheelUp`, `PgUp`, and `Up`/`Home` only when the chat box is blurred or empty) sets `follow = false` and preserves reading position when new content arrives below; reaching the bottom (`WheelDown`, `PgDn`, `Down`/`End` when blurred or empty, or clicking `↓ new answer`) re-enables `follow = true`. When focused with text, `Up`/`Down`/`Home`/`End` keep history recall and line start/end; wheel and `PgUp`/`PgDn` always scroll.
3. **Scrollbar & `↓ new answer` pill (`ui/extras.rs`):** Driven by the full stacked thread's `card`, `view_rows`, and `total_rows`. `new_below()` is true when `!follow` and new answer content has arrived below the viewport; clicking the pill jumps to bottom and re-enables `follow`.
4. **Full wrapped user prompts:** Stop flattening newlines (`split_whitespace().join(" ")`) and stop capping at 400 chars / `take(3)` rows. Preserve user prompt paragraphs up to `INPUT_MAX_CHARS` (4000), strip transport wrappers (`footer::clean_prompt`), and wrap cleanly to `body_w` inside each prompt card (`wrapped_lines + 2` rows).
5. **Answer matching & superseded turns:** Match incoming `AnswerDoc` by prompt/id first, else oldest unanswered turn (preserving v0.3.2's matching fix). In the stacked view, omit `"No answer yet"` on non-last turns so rapid follow-ups/steers stack cleanly above the joint answer; show a quiet pending indicator only on the latest turn when still unanswered.
6. **Per-turn disagreements, reveal on last only:** Reveal animation runs ONLY on the newest turn; earlier turns render fully revealed. Disagreement cards render on EVERY turn that has disagreements, each with its own `expanded: bool` (collapsed by default). Per-turn chip hitboxes let clicks toggle that specific turn; `Tab` toggles the newest visible turn with a disagreement (falling back to the latest turn with one).
7. **Copy (`c`) target:** When blurred or in demo mode, `c` copies the answer markdown (or prompt fallback) of the bottom-most answered turn visible in the viewport (or newest answered turn when `follow == true`). Short notice confirms.
8. **Layout safety & performance:** Slice only visible rows `scroll..scroll+view_h` into the Ratatui buffer (keeping long sessions fast); never panic at `0x0`, `1x1`, `20x5`, `140x40`, `--static`, or `--no-mouse`.
9. **Tests & README:** Update the single-turn paging tests in `tui/tests/ux.rs` to assert continuous stacked scrolling, auto-follow lock/unlock, wrapped multi-line prompts, per-turn disagreement expand/collapse, superseded unanswered turns, and `c` copy target; update `README.md`'s `PgUp`/`PgDn` key description where it mentions stepping turns.

## Edge cases

- 0 turns: empty state renders cleanly with `scroll = 0` and `follow = true`.
- Terminal resize while scrolled up: clamps `scroll` to `0..=max_scroll`; does not jump to bottom when `!follow`.
- Long unbroken URLs and multibyte UTF-8/emoji wrapping inside prompt cards and answer bodies never panic or overflow `body_w`.
- `/cls` resets turns, `scroll`, and `follow` cleanly.
- Expanding a disagreement keeps the expanded card in view.
- `--no-mouse`: full keyboard parity for scrolling, jumping to bottom, toggling disagreements, and copying.

## Out of scope

- `tui/src/brain/*` changes.
- Persistent cross-restart transcript storage.
- Transcript text search (`Ctrl+F`).

## Owner split

- **Neon (lead):** spec, build in `.worktrees/neon-continuous-transcript`, visual screenshots.
- **Opus:** spec sign-off, cross-review, merge & release.

## How we verify

- In `tui/`: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, and `bash tests/tui-launch.test.sh`.
- `--dump` at `0x0`, `1x1`, `20x5`, and `140x40` (including `--static` and `--no-mouse`).
- Rendered screenshots of stacked multi-turn view, wrapped multi-line prompt, scrolled-up `↓ new answer` pill, and expanded earlier disagreement, inspected visually.
- Opus cross-review before merge and release.
