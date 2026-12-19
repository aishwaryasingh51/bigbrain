# Changelog

All notable changes to Big Brain. Versions follow semantic versioning.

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
