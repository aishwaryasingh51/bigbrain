# Changelog

All notable changes to Big Brain. Versions follow semantic versioning.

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
