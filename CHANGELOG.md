# Changelog

All notable changes to Big Brain. Versions follow semantic versioning.

## [Unreleased]

### Changed
- **Opus 5.6.** The TUI labels Opus 5.6, and `bigbrain-sync` commits credit it.
- **Sonnet 5.6.** Neon's quota fallback now defaults to `claude-sonnet-5-6-medium`, and the agy Claude limbs in the rules use `claude-sonnet-5-6-*`. The TUI labels Sonnet 5.6 and still recognises 5.5. If your agy does not list the new model (`agy models`), set `BIGBRAIN_FALLBACK_MODEL=claude-sonnet-5-5-medium`.
- **Working rules for Opus 5.6.** `BIGBRAIN.md` now asks both halves to brief limbs by outcome, test in proportion, stay on the task, have a fresh limb review visible work (two rounds at most), and check another agent's objections instead of just obeying them.

### Fixed
- **Launcher locks on Linux.** Stale launcher locks are now detected and cleaned up on Linux, not only on macOS.

## [0.4.0] - 2026-12-19

### Added
- **Continuous stacked transcript.** All turns stack chronologically in one scrollable stream with smooth mouse-wheel and `PgUp`/`PgDn` scrolling, auto-follow pinned to the bottom (with a `↓ new answer` pill when scrolled up), full wrapped multi-line user prompts, per-turn disagreement cards (`Tab` or click), and per-turn row caching (`TurnRowCache`) for smooth scrolling in long sessions.
- **Copy visible answer.** Press `c` to copy the visible answer to the clipboard.

### Changed
- **Input and shortcuts.** Typing always goes to the chat box; clicks and stray keys never accidentally quit or freeze the screen, and demo `1`/`2`/`3`/`Space` keys are disabled in live chat.
- **Reliable newlines and steering.** `Shift+Enter` (via the kitty keyboard protocol), trailing `\` + Enter, and `Ctrl+J` insert newlines; `Ctrl+S` steers the brains immediately; failed sends restore the draft; the input cap is raised to 20,000 characters.
- **`Ctrl+C` and `Esc` behavior.** `Ctrl+C` clears the draft, stops work, or detaches on double-press. `Esc Esc` keeps focus in the chat box, and closing a menu no longer triggers a stop.
- **Stop pauses the queue.** Clicking Stop or interrupting work pauses the queued strip instead of firing the next queued item automatically.
- **`Tab` priority.** `Tab` picks open menu items before toggling splits.

### Fixed
- **Scrolling without replay.** Scrolling through the transcript no longer replays transition fades.
- **Visual layout and overlap.** Docked strips and approval bars no longer overlap hero axons or helper labels. Narrow stacked helper fallbacks show `+N` / `+N more`.
- **Attachment chips.** Real `[Image #N]` chips render as distinct tinted pills.
- **Menus and pickers.** The `/` slash menu is full-width and bordered with an overflow count and navigation hint. The `@` file picker shows indexing and empty states.
- **Approval and peek UI.** Approve/Deny/Peek pills are color-coded with cleaner narrow approval wings. Peek tabs show live status dots.
- **Footers and help.** Narrow footers drop whole `·`-separated segments without mid-word clipping. The Help card fits 24 rows and matches live keys.
- **Telemetry filtering.** Internal harness and subagent messages are filtered from appearing as user prompts on both Claude and agy.
- **Paste filenames.** Pasted image filenames use unique `create_new` creation across restarts.

## [0.3.2] - 2026-12-19

### Fixed
- You can scroll up again from a turn that has no answer yet. The mouse wheel and PgUp now step to the earlier turn, and a dim hint shows "PgUp or scroll for earlier" (or "PgDn for later").
- Keeping the mouse wheel going at the top or bottom of a turn now moves to the next turn instead of stalling.
- Answers attach to the question they belong to (or the oldest unanswered one), so an earlier question is no longer left showing "No answer yet".

## [0.3.1] - 2026-12-19

### Fixed
- The main screen no longer flickers in large patches. Each frame is now drawn in one go (terminals that support synchronized output show it only when complete), the soft glow behind each helper no longer pulses as a big block, and the background glow stays steady.
- Every running helper now shows its model, job and timer, not just the newest one. Labels are shortened to fit, kept on screen, and staggered so they don't overlap.

## [0.3.0] - 2026-12-19

### Added
- **Paste images.** Press Ctrl+V in the chat box to paste an image from the clipboard. It is saved as a PNG and shows as an `[Image #1]` chip. When you send, both brains get the file's path, so they can read the picture.
- **Drag and drop files.** Drop one or more files or images onto the chat box and they become chips. HEIC, TIFF and BMP images are converted to PNG first.
- **Slash command menu.** Type `/` at the start of the message to see a filtered list (Up/Down to move, Enter or Tab to pick, Esc to close).
  - Local to the TUI: `/help`, `/cls` (clears the transcript on screen only), `/quit`.
  - Sent to both brains: `/compact`, `/clear` (clears both brains and the screen), `/model`, `/usage`.
  - Sent to one brain: `/opus <command>` or `/neon <command>`.
  - Unknown commands show a notice and send nothing.
- **`@` file picker.** Type `@` to search the project's files and insert the one you pick. Paths with spaces are quoted. `~/` works too.
- **Stop and queue.** Press Esc twice quickly, or click Stop, to cancel the current turn in both brains. The TUI keeps running.
- **Message queue.** Messages sent while the brains are busy wait in a strip above the input and go out when both are idle. Click or press a key to remove one. Alt+Enter sends a message straight away and steers the brains now.
- **Copy a message.** Press `c` on a focused message to copy it to the clipboard, with a short confirmation.
- **Markdown.** Answers now show italics, links, and tables.

### Changed
- Each screen shows its own hint in the chat box, instead of the same generic "Ask Big Brain" text.
- Your messages no longer show the internal `<hc from=...>` wrapper text.
- The brain view is smoother: labels no longer overlap the title, the compact view redraws less, tip labels fit when there are several limbs, and particles stay off the edge.
- In the compact view, the brains' wings show their status line again (offline, needs attention, quota out, stand-in).
- Gemini's Helium model is recognised, so its activity shows correctly.

## [0.2.1] - 2026-12-13

### Fixed
- The close confirmation in the pair picker now has a space of padding inside its border, so the text and the Close / Cancel buttons no longer sit against the edge. The buttons' click areas moved with them.

## [0.2.0] - 2026-12-13

### Added
- **Pair picker.** `bigbrain tui` now handles several Big Brains at once. When one or more are running it shows a picker: each pair's folder, workspace and tab, whether it's working or idle (and for how long), and whether it's a background TUI pair or a plain pane pair. Pick one to open it, or choose "Start a new Big Brain". Works with mouse and keyboard.
- **Close from the picker.** Close a pair you no longer need, with a confirmation that names its folder and warns if it's still working. Half-closed pairs show as "broken" so you can clean them up.
- **Script flags.** `bigbrain tui --new` always starts a fresh pair; `bigbrain tui --attach <id>` opens a specific one. Without a terminal, one running pair is reopened automatically and two or more give a clear message instead of waiting.

### Changed
- New background tabs are named after their folder (`bb · <folder>`) instead of all being called `bigbrain-pair`.
- The start-up lock is now held only while a pair is being created or closed, so leaving the picker open never blocks another launch.
- The picker pre-selects the pair in your current workspace and folder.

### Fixed
- `bigbrain tui` no longer refuses to start when more than one pair is running.
- After a pair is created, its tab is found by id, so the launcher can't pick up the wrong tab when several exist.

## [0.1.0]
- First release.
