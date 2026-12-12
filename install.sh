#!/usr/bin/env bash
# Install Big Brain by symlinking this repo into place. Idempotent; works on macOS and Linux.
#   bin/*                   -> ~/.local/bin/
#   config/                 -> ~/.config/bigbrain
#   claude/skills/bigbrain  -> ~/.claude/skills/bigbrain
#   agy/plugins/bigbrain    -> ~/.gemini/config/plugins/bigbrain
# Anything already there is moved to ~/.local/state/bigbrain/backup-<timestamp>/ first.
# Override targets with BIGBRAIN_BIN_DIR, BIGBRAIN_CONFIG_DIR, BIGBRAIN_SKILL_DIR, BIGBRAIN_AGY_PLUGIN_DIR.
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
BIN_DIR="${BIGBRAIN_BIN_DIR:-$HOME/.local/bin}"
CONFIG_DIR="${BIGBRAIN_CONFIG_DIR:-$HOME/.config/bigbrain}"
SKILL_DIR="${BIGBRAIN_SKILL_DIR:-$HOME/.claude/skills/bigbrain}"
AGY_PLUGIN_DIR="${BIGBRAIN_AGY_PLUGIN_DIR:-$HOME/.gemini/config/plugins/bigbrain}"
STATE="$HOME/.local/state/bigbrain"
BACKUP="$STATE/backup-$(date +%Y%m%d-%H%M%S)"

backup_path() { # live path -> unique path under $BACKUP mirroring its location
  local live="$1" rel
  case "$live" in "$HOME"/*) rel="${live#"$HOME"/}";; *) rel="${live#/}";; esac
  printf '%s/%s' "$BACKUP" "$rel"
}

link() { # target(live path) source(in repo)
  local live="$1" src="$2" dest
  if [ -L "$live" ]; then
    [ "$(readlink "$live")" = "$src" ] && return 0
    rm "$live" || { echo "error: cannot remove old link $live" >&2; exit 1; }
  elif [ -e "$live" ]; then
    dest="$(backup_path "$live")"
    mkdir -p "$(dirname "$dest")" && mv "$live" "$dest" || { echo "error: could not back up $live to $dest; aborting" >&2; exit 1; }
    echo "backed up $live -> $dest"
  fi
  [ -e "$live" ] && { echo "error: $live still exists; not linking into it" >&2; exit 1; }
  mkdir -p "$(dirname "$live")" || { echo "error: cannot create parent of $live" >&2; exit 1; }
  ln -sfn "$src" "$live" && echo "linked $live -> $src"
}

for f in "$ROOT"/bin/*; do
  [ -f "$f" ] && link "$BIN_DIR/$(basename "$f")" "$f"
done
link "$CONFIG_DIR" "$ROOT/config"
link "$SKILL_DIR" "$ROOT/claude/skills/bigbrain"
link "$AGY_PLUGIN_DIR" "$ROOT/agy/plugins/bigbrain"

# Optional, opt-in: let agy run the Big Brain plumbing without prompting (needs jq and an existing agy settings file).
# Shows the exact diff and asks [y/N]; default no, and non-interactive runs never patch.
AGY="$HOME/.gemini/antigravity-cli/settings.json"
if [ -f "$AGY" ] && command -v jq >/dev/null 2>&1; then
  tmp="$(mktemp "$AGY.XXXXXX")"
  rules='["command(bigbrain-neon)","command(bigbrain-limb)","command(bigbrain-sync)","command(hc get)","command(hc ls)","command(hc read)","command(hc wait)"]'
  if jq --argjson r "$rules" '.permissions.allow = (((.permissions.allow // []) + $r) | unique)' "$AGY" >"$tmp" 2>/dev/null && [ -s "$tmp" ]; then
    if cmp -s "$tmp" "$AGY"; then
      rm -f "$tmp"
    else
      echo "Optional: allow these agy commands without prompting (hc run/exec/send/kill stay gated):"
      diff -u "$AGY" "$tmp" | sed 1,2d
      ans=n
      if [ -t 0 ]; then printf 'Apply this change to %s? [y/N] ' "$AGY"; read -r ans; fi
      case "$ans" in
        y|Y|yes|YES)
          bk="$(backup_path "$AGY")"
          mkdir -p "$(dirname "$bk")" && cp -p "$AGY" "$bk" || { rm -f "$tmp"; echo "error: could not back up $AGY; leaving it untouched" >&2; exit 1; }
          mode="$(stat -c %a "$AGY" 2>/dev/null || stat -f %Lp "$AGY" 2>/dev/null)"
          [ -n "$mode" ] && chmod "$mode" "$tmp"
          mv "$tmp" "$AGY" && echo "updated agy allow rules in $AGY (backup: $bk)" ;;
        *) rm -f "$tmp"; echo "skipped agy settings change (see $ROOT/agy/README.md to apply it by hand)" ;;
      esac
    fi
  else
    rm -f "$tmp"
  fi
fi

case ":$PATH:" in *":$BIN_DIR:"*) ;; *) echo "note: add $BIN_DIR to your PATH" ;; esac
if [ -d "$ROOT/agy" ]; then
  echo "note: agy plugin linked; to finish Neon setup without overwriting your config:"
  echo "  - merge $ROOT/agy/settings.snippet.json into $AGY (see $ROOT/agy/README.md)"
  echo "  - append $ROOT/agy/GEMINI.snippet.md to \$HOME/.gemini/config/GEMINI.md"
fi
for dep in claude agy hc herdr-app jq; do
  command -v "$dep" >/dev/null 2>&1 || echo "note: '$dep' not found on PATH (needed at runtime)"
done
if ! command -v flock >/dev/null 2>&1; then
  if [ "$(uname -s)" = "Darwin" ]; then
    echo "note: 'flock' not found (optional; falling back to mkdir locking — or install via: brew install flock)"
  else
    echo "note: 'flock' not found (optional; falling back to mkdir locking)"
  fi
fi
exit 0
