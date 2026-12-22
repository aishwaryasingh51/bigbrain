# Neon (`agy`) Setup for Big Brain

This directory holds the Antigravity CLI (`agy`) plugin, settings snippet, and `GEMINI.md` snippet for **Neon**, the Gemini hemisphere of Big Brain.

## 1. Plugin (`agy/plugins/bigbrain`)

`install.sh` symlinks `agy/plugins/bigbrain` into `~/.gemini/config/plugins/bigbrain` (override with `BIGBRAIN_AGY_PLUGIN_DIR`).

Inside the plugin, `agents/bigbrain.md` is a relative symlink to `config/BIGBRAIN.md`, so `agy --agent bigbrain` and Claude Code always load the exact same brain file.

Verify the plugin with:

```sh
agy plugin validate ~/.gemini/config/plugins/bigbrain
```

## 2. Settings (`agy/settings.snippet.json`)

The snippet is deliberately minimal. Prompt-free commands are limited to the Big Brain plumbing (`bigbrain*`, including `bigbrain-limb`), read-only `hc` subcommands (`hc get`, `hc ls`, `hc read`, `hc wait`) and read-only `git`/inspection commands. `hc run`, `hc exec`, `hc file`, `hc keys`, `hc send`, `hc kill` and `hc rm` are **not** prompt-free: messaging goes through `bigbrain-neon ask`, and visible workers are started and stopped only through `bigbrain-limb`.

`install.sh` asks before touching `~/.gemini/antigravity-cli/settings.json`. It shows the exact diff and asks `[y/N]` (default no; non-interactive runs never patch). A timestamped backup is kept when you say yes.

To merge the snippet by hand without overwriting your existing keys or `.env`:

```sh
AGY_SETTINGS="$HOME/.gemini/antigravity-cli/settings.json"
mkdir -p "$(dirname "$AGY_SETTINGS")"
[ -f "$AGY_SETTINGS" ] || echo '{}' > "$AGY_SETTINGS"
jq -s '
  .[0] as $cur | .[1] as $add |
  $cur * ($add | del(.permissions)) |
  .permissions.allow = (((($cur.permissions.allow // []) + ($add.permissions.allow // []))) | unique)
' "$AGY_SETTINGS" agy/settings.snippet.json > "$AGY_SETTINGS.tmp" && mv "$AGY_SETTINGS.tmp" "$AGY_SETTINGS"
```

### Owner-only extras (review first, not shipped)

These make Neon faster on a machine you fully trust, but each widens what a prompt-injected agent could do (read any file, commit to your repos, widen filesystem access). Add them only if you accept that:

```json
{
  "allowNonWorkspaceAccess": true,
  "permissions": { "allow": ["command(cat)", "command(head)", "command(tail)", "command(grep)", "command(ps)", "command(git add)", "command(git commit)"] }
}
```

### Visible workers (`bigbrain-limb`)

`bigbrain-limb start <name> <model> <brief>` is the only prompt-free way for Neon to open a visible Herdr worker. It validates the name and model, passes the brief as a single argument (no shell evaluation), tells the worker to report back to Neon's terminal, and records the name so `bigbrain-limb stop <name>` can only close workers it started itself.

Note: `agy` matches `permissions.allow` rules only on plain commands (never wrapped in `bash -c '...'` or inline interpreter one-liners).

## 3. Global instructions (`agy/GEMINI.snippet.md`)

Append `agy/GEMINI.snippet.md` to `~/.gemini/config/GEMINI.md` so Antigravity shares Claude Code's `MEMORY.md` directory and recognises Big Brain mode:

```sh
mkdir -p "$HOME/.gemini/config"
cat agy/GEMINI.snippet.md >> "$HOME/.gemini/config/GEMINI.md"
```

If you use the `@[Shared memory index](...)` include line, replace `<home>` and `<project-key>` with your actual home directory and Claude project directory under `~/.claude/projects/`.

## 4. Sandbox bypass note (`hc` socket)

Herdr's control socket lives outside agy's command sandbox on both platforms:

- **macOS:** `~/.local/state/herdr-core/default/default.sock`
- **Linux:** `/run/user/$UID/herdr-core/...`

Because of this (and git needing `~/.config/git/config`), Neon runs `hc`, `bigbrain-neon`, `bigbrain-limb` and `bigbrain-sync` with `BypassSandbox: true`.

## 5. Model & fallback notes

- **Session-only Neon model & palette:** `config/neon-look` launches `agy --agent bigbrain` with `--settings` setting `"model": "Orchestrator (Neon)"` (`Gemini 4 Neon (Medium)` planner + `Gemini 4 Hydrogen (Medium)` executor), `"colorScheme": "terminal"`, and OSC palette overrides. Your default model for plain `agy` sessions in `settings.json` is left untouched.
- **Subagents:** Under `--agent bigbrain` there is no built-in `flash` subagent. Neon defines workers with `define_subagent` and invokes them with `Model: "flash_lite"` (never `"inherit"`, and avoid `"flash"` for fan-out since it runs Hydrogen high), or spawns visible workers via `bigbrain-limb start <name> <model> <brief>` and cleans them up with `bigbrain-limb stop <name>`.
- **Quota fallback:** `bigbrain-fallback` watches Gemini and Claude/GPT quota pools via `agy -p /quota` and switches Neon to `claude-sonnet-5-6-medium` (agy's separate Claude/GPT pool, never `claude-opus-5-6-*`) when Gemini hits 0%, then restores Gemini on recovery.
