# ccstatusline (status line for the Opus pane)

Not vendored here. Big Brain's Opus pane uses a custom bash status line script (`statusline-command.sh`).

This is **NOT** the unrelated npm package of the same name. (Supply-chain tip: users adopting any third-party npm status line should always pin an exact version rather than running `npx -y ...@latest` on every turn.) A native Claude Code mod ("plugin") port of that custom script also exists (distro icon + path, git, plan, model, effort, context and usage rows under the prompt, plus a shimmering "BigBrain" label while a turn is running). It is generated TypeScript/TSX with large vendored type definitions, so it is left out; the Big Brain-specific contract it relies on is small and is listed below.

## How Big Brain interacts with it

Big Brain does not require a status line, but the integration points are file flags that
the bin/ scripts maintain under `~/.local/state/bigbrain-neon/`:

- `bigbrain.<HC_TERMINAL_ID>`: exists while this Herdr terminal is a Big Brain session
  (written by `bigbrain-neon on|pair`, removed by `bigbrain-neon off` and when `bigbrain`
  exits). A status line should test this file to show the Big Brain label. 
- `busy.<session_id>` (optional): exists while a Claude turn runs. Written/removed by the
  `bigbrain-busy on|off` hooks in `config/settings.json`, which `bigbrain` passes via
  `--settings`. Format: one line, the Unix epoch seconds when the turn started (`date +%s`);
  the file is deleted when the turn ends (Stop, StopFailure and Notification hooks), so treat a file
  older than 10 minutes as stale/idle. `<session_id>` is Claude Code's session id (the
  `session_id` field in the status line / hook JSON). Nothing in this repo reads it: the bundled
  `opus-look` mod does not. It is an optional signal for custom status lines (for example the
  legacy `statusline-command.sh`) that want to shimmer only while a turn is active.

No Big Brain specific config file is needed beyond those hooks. If you use a custom bash script, point Claude Code at it in your own settings (`statusLine.command`) and add the
two file tests above; if you port it to a mod, replace any hard-coded state paths with
`~/.local/state/bigbrain-neon/`.
