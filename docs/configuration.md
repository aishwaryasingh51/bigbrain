# Configuration

All optional environment variables; defaults are the current behaviour.

| Variable | Default | Purpose |
|---|---|---|
| `BIGBRAIN_NEON_MODEL` | `gemini-pro-orchestrator-neon` | agy model id `bigbrain-fallback` switches Neon back to when Gemini quota recovers |
| `BIGBRAIN_FALLBACK_MODEL` | `claude-sonnet-5-6-medium` | agy model id Neon switches to when Gemini quota is out |
| `BIGBRAIN_NEON_AGY_MODEL` | `Orchestrator (Neon)` | agy model name for Neon's session (`neon-look`) |
| `BIGBRAIN_NEON_PLANNER` | `Gemini 4 Neon (Medium)` | orchestrator planner model (`neon-look`) |
| `BIGBRAIN_NEON_EXECUTOR` | `Gemini 4 Hydrogen (Medium)` | orchestrator executor model (`neon-look`) |
| `BIGBRAIN_NEON_FALLBACK_POLL` | `30` | seconds between quota checks |
| `BIGBRAIN_NEON_FALLBACK_SLOWPOLL` | `600` | seconds between checks when idle/after a switch |
| `NEON_HEADER` | `top` | `top` prints the Neon header above agy; `footer` uses agy's statusLine |
| `BIGBRAIN_NEON_BG` | unset | internal flag set by `bigbrain-neon` (lines 93-94) on its detached background re-run so session start never waits; do not set it yourself |
| `BIGBRAIN_SYNC_REPO` | unset | **opt-in sync.** If unset, `bigbrain-sync` exits silently and does nothing. When set to a git repo, it commits the synced paths there, then runs `git pull --rebase --autostash` and `git push` in that repo |
| `BIGBRAIN_SYNC_PATHS` | stow-style layout | space-separated paths (relative to the sync repo) to commit |
| `BIGBRAIN_SYNC_HOSTNAME` | unset | set to `1` to put the machine hostname in sync commit messages (omitted by default) |
