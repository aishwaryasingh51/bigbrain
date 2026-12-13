# Pair picker: Spec

**Status:** agreed 2026-12-13 (Opus + Neon). Targets release v0.2.0.

## Goal

`bigbrain tui` must never guess between several Opus+Neon pairs. Today `bin/bigbrain-tui-launch` stops with "refusing to guess", even at a terminal. Instead, at a terminal the user sees a small picker. They choose a pair to attach to, start a new one, or close one. Nothing is guessed.

## Behaviour

**Choosing what to do**
- 0 live pairs and 0 broken orphans (interactive or not): start a fresh pair at once, as today.
- 0 live pairs but 1+ broken orphans, TTY: show the picker (only "Start a new Big Brain" plus the broken rows), so the orphans can be closed. Not a TTY: create at once.
- 1 or more live pairs, stdin and stdout both a TTY, no flag: show the picker (a ratatui screen in `bigbrain-tui`). It lists each pair, then a final "Start a new Big Brain" row. Even one pair gets the picker, so the user can choose "new".
- Exactly 1 live pair, not a TTY, no flag: reattach automatically, as today.
- 2 or more live pairs, not a TTY, no flag: refuse. Print the list and a hint naming `--new`, `--attach <opus-id>` and `BIGBRAIN_OPUS_TERM`. Exit 1. Never wait for input.
- Flags, passed through by `bigbrain tui`: `--new` always creates a pair. `--attach <opus-id>` attaches to that pair, and is an error (exit 1) if the id is not a live, reciprocal pair. `--new` together with `--attach` is an error.
- Precedence: `--attach` > `BIGBRAIN_OPUS_TERM` (the launcher now reads it as an attach target, with the same validation as `--attach`). `--new` wins over an ambient `BIGBRAIN_OPUS_TERM`.
- On the 0-pair auto-create path, the launcher re-checks pairs inside `tui-launch.lock` before creating, so concurrent launches still make exactly one pair.

**Rows**
Each row shows:
- Folder: the pair's cwd, with the home folder shortened to `~`.
- Herdr space and tab name.
- Kind: `tui` if Opus has the label `bigbrain.kind=tui`, otherwise `panes`. `create_pair` sets that label on the Opus terminal. `bigbrain.session` is NOT a kind signal, because the launcher also writes it onto plain `panes` pairs on first attach.
- Live state: working, blocked, idle or done. Idle and done show an age, such as "idle 2h".
- Opus and Neon ids, small and dim.

A half-dead orphan is listed as "broken". It is either (a) an Opus (`bigbrain=1` or `neon.partner` set, not agy) whose partner is gone or does not point back, or (b) a live Neon (agy) whose `neon.partner` points at an Opus that is gone. A broken row can only be closed, never attached.

**Pre-selection:** the first pair whose Herdr space name AND cwd both equal the launching terminal's (the launcher passes them as `--space` and `--cwd`, resolved the same way as the row values). Otherwise the most recently active pair. The "new" row is never pre-selected while a live pair exists (when it is the only live choice, it is pre-selected). Broken rows are never pre-selected.

**Keys:** Up/Down or j/k move. Enter attaches (or starts new on the new row). `n` new. `x` or Delete close. `q` or Esc quit (the launcher exits 0 and does nothing).
**Mouse** (follows `BIGBRAIN_MOUSE`, same as the main TUI): a click selects a row. A double-click, or a click on the selected row, activates it. Each row has a close button. Clicking a row's close button opens the confirm dialog directly, even if the row is not selected, and never attaches. States refresh about every 2 seconds.

**Close**
- A confirm dialog names the folder. It adds a warning line if the pair is working, or if the kind is `panes` (a tab the user may be looking at).
- On confirm the picker exits with a close choice. It does not kill anything itself.
- The launcher runs its own teardown through `bigbrain-tui-launch --close <opus-id>`. This reuses today's teardown and its re-verification, so there is one source of truth for safety checks. For a broken Neon whose Opus is gone, `--close <opus-id>` scans for Neons whose `neon.partner` equals that id, so teardown also cleans up lone Neons. Then the launcher shows the picker again with fresh data. If that was the last pair, it does NOT create a new one: the picker stays up showing only "Start a new Big Brain" (pre-selected, `q` quits) plus any remaining broken rows.

**Lock**
`tui-launch.lock` is held only around `create_pair` and around the close teardown. It is never held while the picker is on screen.

**Tab naming**
- New tabs are named `bb · <folder basename>`. If that name already exists in the space, add a short unique suffix (for example `bb · api · 3f9`).
- The post-create lookup must use the tab id (and its terminal) that `tab.new` returned. Fall back to the name only if it is unique. It must never grab another tab of the same name.
- The existing "lone Opus this run created" safety check keys on the returned id, not on the old fixed name `bigbrain-pair`. Update it with the new naming.

## Contract (launcher <-> picker)

**Pairs file.** The launcher writes the pairs to a temp file (`mktemp`, removed on exit by trap) and runs:

`bigbrain-tui pick --pairs <file> --pick-out <file> --space <herdr space name> --cwd <path>`

`--space` and `--cwd` describe the launching terminal, for pre-selection. The picker never writes the choice to stdout, because ratatui owns the TTY.

**Pairs JSON:** an array, newest activity first:

| field | type | meaning |
|---|---|---|
| `opus` | string | Opus terminal id |
| `neon` | string or null | Neon terminal id, null if broken and gone |
| `kind` | `"tui"` or `"panes"` | see Rows |
| `space`, `tab` | string | Herdr space and tab names from `herdr-app ls` (`.spaces[].name`, `.spaces[].tabs[].name`), matched on `.terminals[].terminal` ("" if not found) |
| `cwd` | string | `.foreground.cwd // .cwd` from `hc get`; absolute, not shortened (the picker shortens it) |
| `state` | `"working"`, `"blocked"`, `"idle"`, `"done"` or `"unknown"` | `.status.state` from `hc get`; unknown if `hc get` fails |
| `idle_secs` | number or null | now minus `.status_ms/1000`, null if unknown |
| `session` | string or null | the `bigbrain.session` label |
| `broken` | bool | true for an orphan (either direction) |

Unknown extra fields are ignored. Unknown `state` values show as "unknown".

**Choice JSON** (one object in the pick-out file):
`{"action":"attach","opus":"..."}`, `{"action":"new"}`, `{"action":"close","opus":"..."}` or `{"action":"quit"}`.
A missing, empty or invalid pick-out file is treated as quit. The launcher validates any `opus` with `valid_id` and checks it was in the list it sent.

**Exit codes (picker):** 0 = a choice was written (including quit). 2 = bad arguments or unreadable pairs file. 3 = the terminal could not be set up. For any non-zero code the launcher treats it as quit, prints the reason, and exits with that code.

**Live refresh.** The picker re-runs discovery with `bigbrain-tui-launch --list-json` (path from `BIGBRAIN_TUI_LAUNCH`, default: next to the picker or on PATH). It prints the same JSON to stdout and takes no lock. Discovery lives in one place, the launcher. If a refresh fails or prints bad JSON, the picker keeps the last good list and shows a dim "refresh failed" note.

**Launcher modes** (all need Herdr, as today):
`--list-json`, `--close <opus-id>`, `--new`, `--attach <opus-id>`. `--list-json` and `--close` are internal and not in user docs.

## Edge cases

- The pair the user picked dies before attach: the launcher re-checks right after the picker returns. If it is no longer live, say so and show the picker again.
- Two terminals open the picker at once: both work. Only create and close take the lock. A close of an already-closed pair is a no-op with a message.
- Terminal smaller than 60x12: show "terminal too small", still allow `q`.
- Broken rows: Enter does nothing but flash a hint ("broken: press x to close").
- The launching terminal itself is never listed and never closable (existing rule).
- Cwd or space cannot be read: show "?" and do not use that pair for pre-selection.
- Ctrl-C acts as quit. The terminal is always restored, also on panic.
- `NO_COLOR`, `--ascii` and non-mouse terminals still work. Keys are the full interface.
- Very long folder names are cut in the middle with an ellipsis.

## Tests (must pass before release)

**Rust** (`tui/`): unit tests for picker state: pre-selection rules, navigation and wrap, broken rows cannot attach, the confirm flow (cancel and confirm), and the choice JSON that is written. A render test: rows are readable at 80x24, with a 2-pair case. A parse test: malformed pairs input leads to quit. Also: after the last pair is closed, only the "new" row remains and is pre-selected, and `q` quits; pre-selection compares `--space` and `--cwd` to the row values; a click on a row's close button opens the confirm dialog without selecting or attaching; `--pick` argument parsing needs `--pairs`, `--pick-out`, `--space`, `--cwd`.

**Shell** (`tests/tui-launch.test.sh`, with stubs):
- 0 pairs creates a pair.
- 1 or more pairs plus a TTY runs a picker stub and honours each choice (attach, new, close, quit).
- Not a TTY: 1 live pair reattaches automatically. 2+ pairs refuse with the hint and do not hang.
- 0 live pairs plus 1+ broken orphans: TTY shows the picker, non-TTY creates at once.
- Closing the last pair returns to the picker (stub sees only "new"); no pair is created.
- `kind`: a pair made by `create_pair` has `bigbrain.kind=tui` and lists as `tui`. A plain `panes` pair that got a `bigbrain.session` on first attach still lists as `panes`.
- Orphans: an Opus with a gone or non-reciprocal partner lists as broken. A live Neon whose Opus is gone lists as broken. `--close <opus-id>` for a gone Opus kills and removes the lone Neon pointing at it.
- Precedence: `--attach` beats `BIGBRAIN_OPUS_TERM`. `BIGBRAIN_OPUS_TERM` alone attaches. `--new` beats an ambient `BIGBRAIN_OPUS_TERM`.
- Two launches at once with 0 pairs make exactly one pair (re-check inside the lock).
- The picker is invoked with `--space` and `--cwd` matching the launching terminal.
- `--new`, `--attach <id>`, `--attach` with a bad id errors, `--new` with `--attach` errors.
- The lock is not held while the picker runs.
- The close path calls teardown, then shows the picker again.
- Tab naming and id-based lookup, including a same-name tab that must not be grabbed.
- `--list-json` output matches the schema, including `cwd`, `state`, `idle_secs`, and space and tab names from the stubbed `hc get` and `herdr-app ls` JSON.
- Existing tests keep passing. The old "two pairs fail closed" test changes to the non-TTY refusal.

**Commands:**
- `(cd tui && cargo build && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check)`
- `bash tests/tui-launch.test.sh`

**Live check:** with two real pairs running, `bigbrain tui` shows both. Attach works, new works, close works with the confirm. Keep screenshots as evidence.

## Release

Only if every test above passes:
1. Bump `tui/Cargo.toml` from 0.1.0 to 0.2.0, and update `tui/Cargo.lock`.
2. Create `CHANGELOG.md` at the repo root, Keep a Changelog style, with plain-language notes for 0.2.0.
3. Commit, tag `v0.2.0`, push `main` and the tag to origin.

Undo: `git revert` the release commit. Delete the tag if needed.

## Out of scope

- Pairs on other machines.
- Renaming existing tabs.
- Changing pair creation beyond tab naming.
