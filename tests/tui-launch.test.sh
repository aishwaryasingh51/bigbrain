#!/usr/bin/env bash
# Tests for bin/bigbrain-tui-launch with stubbed hc / herdr-app / bigbrain-tui (no real agents).
# Run: bash tests/tui-launch.test.sh
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
L="$here/bin/bigbrain-tui-launch"
fail=0; pass=0
ok()  { pass=$((pass+1)); echo "ok   $1"; }
bad() { fail=$((fail+1)); echo "FAIL $1"; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

new_env() {
  T=$(mktemp -d); mkdir -p "$T/bin" "$T/terms" "$T/state"
  : > "$T/calls"
  cat > "$T/bin/hc" <<'STUB'
#!/usr/bin/env bash
D="$STUB_DIR"; echo "hc $*" >> "$D/calls"
case "$1" in
  ls) jq -s '{terminals: map(select(.state=="live") | {address, state})}' "$D"/terms/*.json 2>/dev/null || echo '{"terminals":[]}' ;;
  get) [ -f "$D/terms/$2.json" ] && cat "$D/terms/$2.json" || exit 1 ;;
  label) id=$2; shift 2; for kv in "$@"; do k=${kv%%=*}; v=${kv#*=}
           jq --arg k "$k" --arg v "$v" 'if $v=="" then del(.labels[$k]) else .labels[$k]=$v end' "$D/terms/$id.json" > "$D/x" && mv "$D/x" "$D/terms/$id.json"; done ;;
  kill) jq '.state="dead"' "$D/terms/$2.json" > "$D/x" && mv "$D/x" "$D/terms/$2.json" ;;
  rm) rm -f "$D/terms/$2.json" ;;
esac
STUB
  cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
D="$STUB_DIR"; echo "herdr-app $*" >> "$D/calls"
case "$1 $2" in
  "do tab.new")
    [ -n "${STUB_NO_CREATE:-}" ] && { echo '{"terminal":"t900"}'; exit 0; }
    sleep "${STUB_CREATE_DELAY:-0}"
    n=$(cat "$D/counter" 2>/dev/null || echo 10); echo $((n+2)) > "$D/counter"
    mk() { jq -n --arg id "$1" --arg p "$2" --arg app "$3" '{address:$id,state:"live",status:{app:$app},labels:{"neon.partner":$p,"bigbrain.session":("bb-"+$id)}}' > "$D/terms/$1.json"; }
    mk "t$n" "t$((n+1))" claude-code; mk "t$((n+1))" "t$n" antigravity
    jq 'del(.labels["bigbrain.session"])' "$D/terms/t$((n+1)).json" > "$D/x" && mv "$D/x" "$D/terms/t$((n+1)).json"
    echo "{\"terminal\":\"t$n\"}" ;;
  "ls ") if [ -f "$D/ls.json" ]; then cat "$D/ls.json"; else echo '{"spaces":[]}'; fi ;;
  *) echo '{}' ;;
esac
STUB
  cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
D="$STUB_DIR"
if [ "$1" = pick ]; then
  echo "pick $*" >> "$D/calls"
  shift; while [ $# -gt 0 ]; do case "$1" in --pairs) pf=$2;; --pick-out) of=$2;; esac; shift; done
  n=$(( $(cat "$D/picknum" 2>/dev/null || echo 0) + 1 )); echo $n > "$D/picknum"
  cp "$pf" "$D/pairs.$n"
  [ -d "$D/state/tui-launch.lock" ] && echo "pick-lock-held $n" >> "$D/calls"
  line=$(sed -n "${n}p" "$D/picks" 2>/dev/null)
  if [ -z "$line" ]; then line='{"action":"quit"}'; fi
  echo "$line" > "$of"
  exit "${PICK_RC:-0}"
fi
echo "tui $* OPUS=$BIGBRAIN_OPUS_TERM" >> "$STUB_DIR/calls"; exit "${TUI_RC:-0}"
STUB
  cat > "$T/bin/neon" <<'STUB'
#!/usr/bin/env bash
echo "neon $* as=$HC_TERMINAL_ID" >> "$STUB_DIR/calls"
STUB
  cat > "$T/bin/fallback" <<'STUB'
#!/usr/bin/env bash
echo "fallback $*" >> "$STUB_DIR/calls"
STUB
  chmod +x "$T"/bin/*
  export STUB_DIR="$T" PATH="$T/bin:$PATH" HOME="$T/home" HC_TERMINAL_ID=t1
  mkdir -p "$HOME"
  export BIGBRAIN_TUI_BIN="$T/bin/tui" BIGBRAIN_NEON="$T/bin/neon" BIGBRAIN_FALLBACK_BIN="$T/bin/fallback" BIGBRAIN_BIN="$T/bin/bb"
  export BIGBRAIN_STATE_DIR="$T/state" BIGBRAIN_TUI_LOCK_WAIT=3 BIGBRAIN_TUI_UP_WAIT=3
  jq -n '{address:"t1",state:"live",status:{app:"shell"},labels:{"herdr.space":"sp1"}}' > "$T/terms/t1.json"
  unset STUB_NO_CREATE STUB_CREATE_DELAY TUI_RC PICK_RC BIGBRAIN_OPUS_TERM BIGBRAIN_NEON_TERM
  export BIGBRAIN_TUI_FORCE_TTY=0
  mkdir -p "$T/proj"; cd "$T/proj" || exit 1
}
pair() { # opus neon [session]
  jq -n --arg id "$1" --arg p "$2" --arg s "${3:-}" '{address:$id,state:"live",status:{app:"claude-code"},labels:({"neon.partner":$p} + (if $s=="" then {} else {"bigbrain.session":$s} end))}' > "$T/terms/$1.json"
  jq -n --arg id "$2" --arg p "$1" '{address:$id,state:"live",status:{app:"antigravity"},labels:{"neon.partner":$p}}' > "$T/terms/$2.json"
}

mkterm() { # id app labels-json  (a bare terminal)
  jq -n --arg id "$1" --arg app "$2" --argjson l "${3:-{\}}" '{address:$id,state:"live",status:{app:$app},labels:$l}' > "$T/terms/$1.json"
}
tweak() { jq "$2" "$T/terms/$1.json" > "$T/x" && mv "$T/x" "$T/terms/$1.json"; }
TAB="bb · proj"

# 1. not in Herdr
new_env; unset HC_TERMINAL_ID
out=$("$L" 2>&1); rc=$?
check "not in Herdr: error + hint" '[ $rc -ne 0 ] && grep -q "not inside Herdr" <<<"$out" && ! grep -q "^tui" "$T/calls"'

# 2. reattach with one pair (session read back from the label)
new_env; pair t5 t6 bb-t5
out=$("$L" 2>&1); rc=$?
check "1 pair: reattach, no tab created" '[ $rc -eq 0 ] && ! grep -q "tab.new" "$T/calls" && grep -q "^tui --watch bb-t5 --relay t5 OPUS=t5" "$T/calls"'

# 3. two pairs fail closed
new_env; pair t5 t6 bb-t5; pair t7 t8 bb-t7
out=$("$L" 2>&1); rc=$?
check "2 pairs, no TTY: refuse with hint, no hang" '[ $rc -eq 1 ] && grep -q "2 live" <<<"$out" && grep -q -- "--new" <<<"$out" && grep -q -- "--attach" <<<"$out" && grep -q BIGBRAIN_OPUS_TERM <<<"$out" && ! grep -q "^tui" "$T/calls" && ! grep -q "^pick" "$T/calls" && ! grep -q "tab.new" "$T/calls"'

# 4. create with zero pairs
new_env
out=$("$L" 2>&1); rc=$?
check "0 pairs: creates bg tab, refocuses, runs TUI on the new session" '[ $rc -eq 0 ] && grep -q "tab.new" "$T/calls" && grep -q "\"focus\":false" "$T/calls" && grep -q "\"space\":\"sp1\"" "$T/calls" && grep -q "pane.focus --terminal t1" "$T/calls" && grep -q "^tui --watch bb-t10 --relay t10 OPUS=t10" "$T/calls"'
check "create: Opus launched with BIGBRAIN_TUI=1" 'grep -q "BIGBRAIN_TUI=1" "$T/calls"'

# 5. lock blocks a second concurrent launch (creation is slow, so the 2nd waits, then reattaches)
new_env; export STUB_CREATE_DELAY=1 BIGBRAIN_TUI_LOCK_WAIT=10
"$L" >/dev/null 2>&1 & p1=$!; sleep 0.3; "$L" >/dev/null 2>&1 & p2=$!; wait $p1 $p2
check "concurrent launches make only one pair" '[ "$(grep -c "tab.new" "$T/calls")" = 1 ] && [ "$(grep -c "^tui" "$T/calls")" = 2 ]'
# lock held by a live owner and not stale: times out with a clear message
new_env; mkdir "$T/state/tui-launch.lock"; echo $$ > "$T/state/tui-launch.lock/pid"; date +%s > "$T/state/tui-launch.lock/started"
out=$("$L" 2>&1); rc=$?
check "held lock: refuses after waiting" '[ $rc -ne 0 ] && grep -q "another" <<<"$out" && ! grep -q "tab.new" "$T/calls"'
# stale lock (dead owner) is taken over
new_env; mkdir "$T/state/tui-launch.lock"; echo 999999 > "$T/state/tui-launch.lock/pid"; date +%s > "$T/state/tui-launch.lock/started"
out=$("$L" 2>&1); rc=$?
check "stale lock is cleaned up" '[ $rc -eq 0 ] && grep -q "tab.new" "$T/calls"'

# 6. exit 42 tears down both; exit 0 does not
new_env; pair t5 t6 bb-t5; export TUI_RC=42
"$L" >/dev/null 2>&1; rc=$?
check "exit 42: kills + removes both, off aimed at Opus, watcher stopped" '[ $rc -eq 0 ] && grep -q "^hc kill t5" "$T/calls" && grep -q "^hc rm t5" "$T/calls" && grep -q "^hc kill t6" "$T/calls" && grep -q "^hc rm t6" "$T/calls" && grep -q "neon off as=t5" "$T/calls" && grep -q "fallback stop t5" "$T/calls" && [ ! -f "$T/terms/t5.json" ]'
new_env; pair t5 t6 bb-t5; export TUI_RC=0
"$L" >/dev/null 2>&1; rc=$?
check "exit 0: detach, kills nothing" '[ $rc -eq 0 ] && ! grep -q "^hc kill" "$T/calls" && [ -f "$T/terms/t5.json" ]'
new_env; pair t5 t6 bb-t5; export TUI_RC=3
"$L" >/dev/null 2>&1; rc=$?
check "other exit code is passed through, kills nothing" '[ $rc -eq 3 ] && ! grep -q "^hc kill" "$T/calls"'

# 7. teardown re-verifies before killing
# (a) the pair changes while the TUI runs: Opus's partner label no longer matches -> nothing killed
new_env; pair t5 t6 bb-t5
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
echo "tui $*" >> "$STUB_DIR/calls"
jq '.labels["neon.partner"]="t99"' "$STUB_DIR/terms/t5.json" > "$STUB_DIR/x" && mv "$STUB_DIR/x" "$STUB_DIR/terms/t5.json"
exit 42
STUB
out=$("$L" 2>&1); rc=$?
check "teardown: wrong partner -> kills nothing, says why" '! grep -q "^hc kill" "$T/calls" && grep -q "not closing anything" <<<"$out" && [ -f "$T/terms/t5.json" ]'
# (b) session label changed
new_env; pair t5 t6 bb-t5
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
jq '.labels["bigbrain.session"]="bb-other"' "$STUB_DIR/terms/t5.json" > "$STUB_DIR/x" && mv "$STUB_DIR/x" "$STUB_DIR/terms/t5.json"
exit 42
STUB
out=$("$L" 2>&1)
check "teardown: changed session label -> kills nothing" '! grep -q "^hc kill" "$T/calls" && grep -q "not closing anything" <<<"$out"'
# (c) this terminal's own id is never part of a pair
new_env; pair t1 t6 bb-t1
out=$("$L" 2>&1); rc=$?
check "self id excluded from discovery (own pair not reattached)" 'grep -q "tab.new" "$T/calls" && ! grep -q "^tui --watch bb-t1 " "$T/calls" && ! grep -q "^hc kill" "$T/calls"'

# 7d. Opus already gone at teardown: Neon killed only if it still points at that Opus
new_env; pair t5 t6 bb-t5
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
rm -f "$STUB_DIR/terms/t5.json"; exit 42
STUB
out=$("$L" 2>&1)
check "teardown, Opus gone, Neon still points at it: Neon killed" 'grep -q "^hc kill t6" "$T/calls" && [ ! -f "$T/terms/t6.json" ]'
new_env; pair t5 t6 bb-t5
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
rm -f "$STUB_DIR/terms/t5.json"
jq '.labels["neon.partner"]="t99"' "$STUB_DIR/terms/t6.json" > "$STUB_DIR/x" && mv "$STUB_DIR/x" "$STUB_DIR/terms/t6.json"; exit 42
STUB
out=$("$L" 2>&1)
check "teardown, Opus gone, Neon re-paired: nothing killed" '! grep -q "^hc kill" "$T/calls" && [ -f "$T/terms/t6.json" ]'

# 8. Neon never comes up: the lone Opus this run created is killed
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
echo "herdr-app $*" >> "$STUB_DIR/calls"
case "$1 $2" in
  "do tab.new") jq -n '{address:"t50",state:"live",status:{app:"claude-code"},labels:{}}' > "$STUB_DIR/terms/t50.json"; echo '{"terminal":"t50"}' ;;
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bb · proj","terminals":[{"terminal":"t50"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
out=$("$L" 2>&1); rc=$?
check "Neon never up: lone Opus killed + removed, exit nonzero, TUI not run" '[ $rc -ne 0 ] && grep -q "^hc kill t50" "$T/calls" && grep -q "^hc rm t50" "$T/calls" && ! grep -q "^tui" "$T/calls" && ! grep -q "^hc kill t1\b" "$T/calls"'
# location check: Opus not in the bigbrain-pair tab -> not killed
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
echo "herdr-app $*" >> "$STUB_DIR/calls"
case "$1 $2" in
  "do tab.new") jq -n '{address:"t50",state:"live",status:{app:"claude-code"},labels:{}}' > "$STUB_DIR/terms/t50.json"; echo '{"terminal":"t50"}' ;;
  "ls ") echo '{"spaces":[{"tabs":[{"name":"other","terminals":[{"terminal":"t50"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
out=$("$L" 2>&1); rc=$?
check "Opus outside bigbrain-pair tab: not killed" '[ $rc -ne 0 ] && ! grep -q "^hc kill" "$T/calls"'
# foreign session label: not killed
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
echo "herdr-app $*" >> "$STUB_DIR/calls"
case "$1 $2" in
  "do tab.new") jq -n '{address:"t50",state:"live",status:{app:"claude-code"},labels:{"bigbrain.session":"bb-zzz"}}' > "$STUB_DIR/terms/t50.json"; echo '{"terminal":"t50"}' ;;
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bb · proj","terminals":[{"terminal":"t50"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
out=$("$L" 2>&1); rc=$?
check "Opus with foreign session label: not killed" '[ $rc -ne 0 ] && ! grep -q "^hc kill" "$T/calls"'
# late Neon pointing at the lone Opus is killed too
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
echo "herdr-app $*" >> "$STUB_DIR/calls"
case "$1 $2" in
  "do tab.new") jq -n '{address:"t50",state:"live",status:{app:"claude-code"},labels:{}}' > "$STUB_DIR/terms/t50.json"
     jq -n '{address:"t51",state:"live",status:{app:"antigravity"},labels:{"neon.partner":"t50"}}' > "$STUB_DIR/terms/t51.json"; echo '{"terminal":"t50"}' ;;
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bb · proj","terminals":[{"terminal":"t50"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
out=$("$L" 2>&1); rc=$?
check "late Neon pointing at the lone Opus is killed too" '[ $rc -ne 0 ] && grep -q "^hc kill t51" "$T/calls" && grep -q "^hc kill t50" "$T/calls"'
# if the new terminal id could not be read from tab.new, nothing is killed
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
echo "herdr-app $*" >> "$STUB_DIR/calls"
case "$1 $2" in
  "do tab.new") echo '{}' ;;
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bb · proj","terminals":[{"terminal":"t77"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
out=$("$L" 2>&1); rc=$?
check "unverified id: nothing killed" '[ $rc -ne 0 ] && ! grep -q "^hc kill" "$T/calls"'

# 9. lock edge cases
new_env; export BIGBRAIN_TUI_LOCK_STALE=1; mkdir "$T/state/tui-launch.lock"; touch -t 200001010000 "$T/state/tui-launch.lock"
out=$("$L" 2>&1); rc=$?
check "stale lock with no pid file (old dir) is stolen once" '[ $rc -eq 0 ] && [ "$(grep -c tab.new "$T/calls")" = 1 ] && ! ls "$T/state" | grep -q "stale"'
new_env; export BIGBRAIN_TUI_LOCK_STALE=100; mkdir "$T/state/tui-launch.lock"
out=$("$L" 2>&1); rc=$?
check "fresh lock with no pid file is not stolen" '[ $rc -ne 0 ] && ! grep -q "tab.new" "$T/calls"'
# release_lock keeps a lock whose pid is not ours
new_env; pair t5 t6 bb-t5
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
exit 0
STUB
cat > "$T/bin/neon" <<'STUB'
#!/usr/bin/env bash
STUB
out=$(bash -c 'source <(sed -n "/^have_lock=0/,/^acquire_lock/p" "$1" | sed "\$d"); LOCK="$2"; mkdir "$LOCK"; echo 424242 > "$LOCK/pid"; have_lock=1; release_lock; [ -d "$LOCK" ] && echo kept' _ "$L" "$T/state/foreign.lock" 2>&1)
check "release_lock keeps a foreign lock" '[ "$out" = kept ]'

# stale lock leftovers are swept on acquire
new_env; export BIGBRAIN_TUI_LOCK_STALE=1; mkdir "$T/state/tui-launch.lock.stale.1.2"; touch -t 200001010000 "$T/state/tui-launch.lock.stale.1.2"
out=$("$L" 2>&1)
check "old tui-launch.lock.stale.* dirs are removed" '! ls "$T/state" | grep -q "stale"'

# ================= pair picker (docs/specs/pair-picker.md) =================
picks() { printf '%s\n' "$@" > "$T/picks"; }
now_ms() { echo $(( $(date +%s) * 1000 )); }

# --- list-json schema ---
new_env; pair t5 t6 bb-t5; pair t7 t8 bb-t7
tweak t5 '.foreground={cwd:"/work/a"} | .status.state="idle" | .status_ms='"$(( ($(date +%s) - 7200) * 1000 ))"
tweak t7 '.cwd="/work/b" | .status.state="working" | .status_ms='"$(now_ms)"' | .labels["bigbrain.kind"]="tui"'
cat > "$T/ls.json" <<'J'
{"spaces":[{"name":"Home","tabs":[{"name":"bb · a","terminals":[{"terminal":"t5"},{"terminal":"t6"}]},{"name":"api","terminals":[{"terminal":"t7"},{"terminal":"t8"}]}]}]}
J
js=$("$L" --list-json 2>/dev/null); rc=$?
check "list-json: valid array, 2 rows, newest activity first" '[ $rc -eq 0 ] && [ "$(jq length <<<"$js")" = 2 ] && [ "$(jq -r ".[0].opus" <<<"$js")" = t7 ] && [ "$(jq -r ".[1].opus" <<<"$js")" = t5 ]'
check "list-json: row fields (neon, space, tab, cwd, state, session, broken)" '[ "$(jq -r ".[1] | [.opus,.neon,.space,.tab,.cwd,.state,.session,.broken] | join(\"|\")" <<<"$js")" = "t5|t6|Home|bb · a|/work/a|idle|bb-t5|false" ]'
check "list-json: cwd falls back to .cwd, kind from bigbrain.kind label" '[ "$(jq -r ".[0] | [.cwd,.kind,.state,.tab] | join(\"|\")" <<<"$js")" = "/work/b|tui|working|api" ] && [ "$(jq -r ".[1].kind" <<<"$js")" = panes ]'
check "list-json: idle_secs numeric from status_ms (and small for fresh)" '[ "$(jq -r ".[1].idle_secs" <<<"$js")" -ge 7195 ] && [ "$(jq -r ".[1].idle_secs" <<<"$js")" -le 7300 ] && [ "$(jq -r ".[0].idle_secs" <<<"$js")" -le 60 ]'
check "list-json: takes no lock, excludes this terminal, kills nothing" '! grep -q "^hc kill" "$T/calls" && [ ! -d "$T/state/tui-launch.lock" ]'
new_env; pair t5 t6 bb-t5; pair t1 t3 bb-t1
js=$("$L" --list-json 2>/dev/null)
check "list-json: unknown state/ids -> unknown, null idle_secs, empty cwd; own pair excluded" '[ "$(jq length <<<"$js")" = 1 ] && [ "$(jq -r ".[0] | [.state,(.idle_secs|tostring),.cwd,.space,.tab] | join(\"|\")" <<<"$js")" = "unknown|null|||" ]'
new_env
js=$("$L" --list-json 2>/dev/null)
check "list-json: no pairs -> []" '[ "$js" = "[]" ]'

# --- kind ---
new_env
"$L" >/dev/null 2>&1
js=$("$L" --list-json 2>/dev/null)
check "kind: pair made by create_pair has bigbrain.kind=tui and lists as tui" '[ "$(jq -r ".labels[\"bigbrain.kind\"]" "$T/terms/t10.json")" = tui ] && [ "$(jq -r ".[0].kind" <<<"$js")" = tui ]'
new_env; pair t5 t6 bb-t5
"$L" >/dev/null 2>&1   # reattach writes a session label on a plain pair
new_env; pair t5 t6
"$L" >/dev/null 2>&1
js=$("$L" --list-json 2>/dev/null)
check "kind: plain panes pair that got a bigbrain.session still lists as panes" '[ "$(jq -r ".[0].session" <<<"$js")" = bb-t5 ] && [ "$(jq -r ".[0].kind" <<<"$js")" = panes ]'

# --- orphans ---
new_env; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
js=$("$L" --list-json 2>/dev/null)
check "orphan: Opus whose partner is gone lists broken with neon null" '[ "$(jq -r ".[0] | [.opus,(.neon|tostring),.broken|tostring] | join(\"|\")" <<<"$js")" = "t5|null|true" ]'
new_env; mkterm t5 claude-code '{"neon.partner":"t6"}'; mkterm t6 antigravity '{"neon.partner":"t99"}'
js=$("$L" --list-json 2>/dev/null)
check "orphan: Opus with non-reciprocal partner lists broken" '[ "$(jq -r "[.[] | select(.opus==\"t5\")][0].broken" <<<"$js")" = true ] && [ "$(jq "[.[]|select(.broken|not)]|length" <<<"$js")" = 0 ]'
new_env; mkterm t6 antigravity '{"neon.partner":"t5"}'
js=$("$L" --list-json 2>/dev/null)
check "orphan: live Neon whose Opus is gone lists broken (opus=gone id, neon=its id)" '[ "$(jq -r ".[0] | [.opus,.neon,.broken|tostring] | join(\"|\")" <<<"$js")" = "t5|t6|true" ]'
out=$("$L" --close t5 2>&1); rc=$?
check "close: gone Opus kills + removes the lone Neon pointing at it" '[ $rc -eq 0 ] && grep -q "^hc kill t6" "$T/calls" && grep -q "^hc rm t6" "$T/calls" && [ ! -f "$T/terms/t6.json" ] && [ ! -d "$T/state/tui-launch.lock" ]'
out=$("$L" --close t5 2>&1); rc=$?
check "close: already closed is a clean no-op with a message" '[ $rc -eq 0 ] && grep -q "already closed" <<<"$out"'
new_env; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t1"}'
out=$("$L" --close t5 2>&1); rc=$?
check "close: Opus paired with this terminal is refused, nothing killed" '[ $rc -eq 0 ] && grep -q "paired with this terminal" <<<"$out" && ! grep -q "^hc kill" "$T/calls" && [ -f "$T/terms/t5.json" ]'
new_env; mkterm t5 claude-code "{\"bigbrain\":\"1\"}"; tweak t5 ".created_ms = $(( $(date +%s) * 1000 ))"
js=$("$L" --list-json 2>/dev/null)
check "scan: fresh unpaired Opus (created <15s ago) is hidden" '[ "$js" = "[]" ]'
tweak t5 ".created_ms = $(( ($(date +%s) - 60) * 1000 ))"
js=$("$L" --list-json 2>/dev/null)
check "scan: unpaired Opus created 60s ago lists as broken" '[ "$(jq -r ".[0].broken" <<<"$js")" = true ]'
new_env; mkterm t7 antigravity '{"neon.partner":"t8"}'; mkterm t8 claude-code '{}'
out=$("$L" --close t5 2>&1)
check "close: a Neon pointing elsewhere is left alone" '! grep -q "^hc kill" "$T/calls" && [ -f "$T/terms/t7.json" ]'
new_env; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
out=$("$L" --close t5 2>&1); rc=$?
check "close: broken Opus orphan (labels set) killed and removed" '[ $rc -eq 0 ] && grep -q "^hc kill t5" "$T/calls" && [ ! -f "$T/terms/t5.json" ]'
new_env; mkterm t5 claude-code '{}'
out=$("$L" --close t5 2>&1)
check "close: terminal without Big Brain labels is never killed" '! grep -q "^hc kill" "$T/calls" && [ -f "$T/terms/t5.json" ]'
new_env; pair t5 t6 bb-t5
out=$("$L" --close t5 2>&1); rc=$?
check "close: reciprocal pair torn down via teardown (neon off, fallback stop)" '[ $rc -eq 0 ] && grep -q "^hc kill t5" "$T/calls" && grep -q "^hc kill t6" "$T/calls" && grep -q "neon off as=t5" "$T/calls" && grep -q "fallback stop t5" "$T/calls" && [ ! -f "$T/terms/t6.json" ]'
new_env; pair t5 t6 bb-t5
out=$("$L" --close t1 2>&1); out2=$("$L" --close 'bad id;' 2>&1); rc=$?
check "close: own terminal and bad ids are never closed" '! grep -q "^hc kill" "$T/calls" && [ $rc -eq 1 ]'

# --- flags and precedence ---
new_env; pair t5 t6 bb-t5; pair t7 t8 bb-t7
out=$("$L" --attach t7 2>&1); rc=$?
check "--attach <id> attaches to that pair" '[ $rc -eq 0 ] && grep -q "^tui --watch bb-t7 --relay t7 OPUS=t7" "$T/calls" && ! grep -q "tab.new" "$T/calls"'
new_env; pair t5 t6 bb-t5; pair t7 t8 bb-t7
out=$(BIGBRAIN_OPUS_TERM=t7 "$L" 2>&1); rc=$?
check "BIGBRAIN_OPUS_TERM alone attaches (even with 2 pairs)" '[ $rc -eq 0 ] && grep -q "^tui --watch bb-t7 --relay t7 OPUS=t7" "$T/calls"'
new_env; pair t5 t6 bb-t5; pair t7 t8 bb-t7
out=$(BIGBRAIN_OPUS_TERM=t7 "$L" --attach t5 2>&1); rc=$?
check "--attach beats BIGBRAIN_OPUS_TERM" '[ $rc -eq 0 ] && grep -q "^tui --watch bb-t5 --relay t5 OPUS=t5" "$T/calls"'
new_env; pair t5 t6 bb-t5
out=$(BIGBRAIN_OPUS_TERM=t5 "$L" --new 2>&1); rc=$?
check "--new beats an ambient BIGBRAIN_OPUS_TERM" '[ $rc -eq 0 ] && grep -q "tab.new" "$T/calls" && grep -q "^tui --watch bb-t10 --relay t10 OPUS=t10" "$T/calls"'
new_env; pair t5 t6 bb-t5
out=$("$L" --new 2>&1); rc=$?
check "--new always creates, even with a live pair and no TTY" '[ $rc -eq 0 ] && [ "$(grep -c tab.new "$T/calls")" = 1 ]'
new_env; pair t5 t6 bb-t5
out=$("$L" --attach t99 2>&1); rc=$?
check "--attach with a gone id errors" '[ $rc -eq 1 ] && ! grep -q "^tui" "$T/calls"'
out=$("$L" --attach t6 2>&1); rc=$?
check "--attach with a Neon id (not an Opus) errors" '[ $rc -eq 1 ] && ! grep -q "^tui" "$T/calls"'
out=$("$L" --attach 'bad id;' 2>&1); rc=$?
check "--attach with a bad id errors" '[ $rc -eq 1 ] && ! grep -q "^tui" "$T/calls"'
out=$("$L" --attach 2>&1); rc=$?
check "--attach with no id errors" '[ $rc -eq 1 ]'
out=$(BIGBRAIN_OPUS_TERM=t99 "$L" 2>&1); rc=$?
check "BIGBRAIN_OPUS_TERM with a dead id errors (same validation)" '[ $rc -eq 1 ] && ! grep -q "tab.new" "$T/calls"'
out=$("$L" --new --attach t5 2>&1); rc=$?
check "--new with --attach errors, creates nothing" '[ $rc -eq 1 ] && ! grep -q "tab.new" "$T/calls" && ! grep -q "^tui" "$T/calls"'
mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
out=$("$L" --attach t5 2>&1); rc=$?
check "--attach to a broken orphan errors" '[ $rc -eq 1 ] && ! grep -q "^tui" "$T/calls"'

# --- picker ---
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; echo "{\"spaces\":[{\"id\":\"sp1\",\"name\":\"Home\",\"tabs\":[{\"name\":\"x\",\"terminals\":[{\"terminal\":\"t1\"}]}]}]}" > "$T/ls.json"
picks '{"action":"attach","opus":"t5"}'
out=$("$L" 2>&1); rc=$?
check "TTY + 1 pair: picker runs, attach choice attaches" '[ $rc -eq 0 ] && [ "$(grep -c "^pick" "$T/calls")" = 1 ] && grep -q "^tui --watch bb-t5 --relay t5 OPUS=t5" "$T/calls" && [ "$(jq -r ".[0].opus" "$T/pairs.1")" = t5 ]'
check "picker invoked with --space and --cwd of the launching terminal" 'grep -q -- "^pick pick --pairs .* --pick-out .* --space Home --cwd $T/proj\$" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
cat > "$T/ls.json" <<'J'
{"spaces":[{"name":"Mine","tabs":[{"name":"x","terminals":[{"terminal":"t1"}]}]}]}
J
"$L" >/dev/null 2>&1
check "--space is the space name resolved from herdr-app ls" 'grep -q -- "--space Mine --cwd" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; pair t7 t8 bb-t7
picks '{"action":"new"}'
out=$("$L" 2>&1); rc=$?
check "TTY + 2 pairs: picker shows both; new choice creates a pair" '[ $rc -eq 0 ] && [ "$(jq length "$T/pairs.1")" = 2 ] && grep -q "tab.new" "$T/calls" && grep -q "^tui --watch bb-t10 --relay t10" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
picks '{"action":"quit"}'
out=$("$L" 2>&1); rc=$?
check "picker quit: exit 0, nothing created, nothing killed, TUI not run" '[ $rc -eq 0 ] && ! grep -q "tab.new" "$T/calls" && ! grep -q "^hc kill" "$T/calls" && ! grep -q "^tui" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
: > "$T/picks"; PICK_RC=0 "$L" >/dev/null 2>&1; rc1=$?
check "picker with empty choice file = quit" '[ $rc1 -eq 0 ] && ! grep -q "^tui" "$T/calls"'
picks 'not json'; rm -f "$T/picknum"; "$L" >/dev/null 2>&1; rc1=$?
check "picker with invalid choice file = quit" '[ $rc1 -eq 0 ] && ! grep -q "^tui" "$T/calls" && ! grep -q tab.new "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
export PICK_RC=3; out=$("$L" 2>&1); rc=$?
check "picker exit code 3 is passed through, nothing happens" '[ $rc -eq 3 ] && ! grep -q "tab.new" "$T/calls" && ! grep -q "^tui" "$T/calls" && grep -q "picker" <<<"$out"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
picks '{"action":"attach","opus":"t99"}' '{"action":"quit"}'
out=$("$L" 2>&1); rc=$?
check "choice not in the sent list is rejected, picker shown again" '[ $rc -eq 0 ] && [ "$(grep -c "^pick pick" "$T/calls")" = 2 ] && ! grep -q "^tui" "$T/calls"'
picks '{"action":"attach","opus":"x y"}' '{"action":"quit"}'; rm -f "$T/picknum" "$T/calls"
"$L" >/dev/null 2>&1
check "choice with an invalid id is rejected" '! grep -q "^tui" "$T/calls" && ! grep -q "^hc kill" "$T/calls"'
# close, then back to the picker
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; pair t7 t8 bb-t7
picks '{"action":"close","opus":"t5"}' '{"action":"quit"}'
out=$("$L" 2>&1); rc=$?
check "close choice: teardown runs, picker shown again with fresh data, then quit" '[ $rc -eq 0 ] && grep -q "^hc kill t5" "$T/calls" && grep -q "^hc kill t6" "$T/calls" && ! grep -q "^hc kill t7" "$T/calls" && [ "$(grep -c "^pick pick" "$T/calls")" = 2 ] && [ "$(jq length "$T/pairs.2")" = 1 ] && [ "$(jq -r ".[0].opus" "$T/pairs.2")" = t7 ]'
check "lock is not held while the picker runs (also after a close)" '! grep -q pick-lock-held "$T/calls" && [ ! -d "$T/state/tui-launch.lock" ]'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
picks '{"action":"close","opus":"t5"}' '{"action":"quit"}'
out=$("$L" 2>&1); rc=$?
check "closing the last pair returns to the picker with an empty list; nothing is created" '[ $rc -eq 0 ] && [ "$(jq length "$T/pairs.2")" = 0 ] && ! grep -q "tab.new" "$T/calls" && ! grep -q "^tui" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
picks '{"action":"close","opus":"t5"}' '{"action":"new"}'
out=$("$L" 2>&1); rc=$?
check "after closing the last pair, choosing new creates one" '[ $rc -eq 0 ] && [ "$(grep -c tab.new "$T/calls")" = 1 ] && grep -q "^tui --watch bb-t10" "$T/calls"'
# picked pair dies before attach
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; pair t7 t8 bb-t7
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
D="$STUB_DIR"
if [ "$1" = pick ]; then
  echo "pick $*" >> "$D/calls"; shift; while [ $# -gt 0 ]; do case "$1" in --pick-out) of=$2;; esac; shift; done
  n=$(( $(cat "$D/picknum" 2>/dev/null || echo 0) + 1 )); echo $n > "$D/picknum"
  if [ $n = 1 ]; then rm -f "$D/terms/t5.json" "$D/terms/t6.json"; echo '{"action":"attach","opus":"t5"}' > "$of"
  else echo '{"action":"attach","opus":"t7"}' > "$of"; fi
  exit 0
fi
echo "tui $*" >> "$D/calls"
STUB
out=$("$L" 2>&1); rc=$?
check "picked pair died before attach: says so, shows picker again, then attaches the other" '[ $rc -eq 0 ] && grep -q "no longer a live pair" <<<"$out" && [ "$(grep -c "^pick pick" "$T/calls")" = 2 ] && grep -q "^tui --watch bb-t7 --relay t7" "$T/calls"'
# broken rows
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
picks '{"action":"quit"}'
out=$("$L" 2>&1); rc=$?
check "0 live + 1 broken, TTY: picker shown (broken row), nothing created" '[ $rc -eq 0 ] && [ "$(grep -c "^pick pick" "$T/calls")" = 1 ] && [ "$(jq -r ".[0].broken" "$T/pairs.1")" = true ] && ! grep -q tab.new "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
picks '{"action":"attach","opus":"t5"}' '{"action":"quit"}'
out=$("$L" 2>&1); rc=$?
check "broken row can't be attached (picker shown again)" '! grep -q "^tui" "$T/calls" && [ "$(grep -c "^pick pick" "$T/calls")" = 2 ]'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
picks '{"action":"close","opus":"t5"}' '{"action":"quit"}'
out=$("$L" 2>&1)
check "broken row can be closed from the picker" 'grep -q "^hc kill t5" "$T/calls" && [ "$(jq length "$T/pairs.2")" = 0 ] && ! grep -q tab.new "$T/calls"'
new_env; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99"}'
out=$("$L" 2>&1); rc=$?
check "0 live + broken, no TTY: creates at once, no picker" '[ $rc -eq 0 ] && grep -q tab.new "$T/calls" && ! grep -q "^pick" "$T/calls" && ! grep -q "^hc kill t5" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1
out=$("$L" 2>&1); rc=$?
check "0 pairs + 0 broken, TTY: creates at once, no picker" '[ $rc -eq 0 ] && grep -q tab.new "$T/calls" && ! grep -q "^pick" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; pair t7 t8 bb-t7
rm -f "$T/bin/tui"; cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
echo "pick $*" >> "$STUB_DIR/calls"; exit 0
STUB
chmod +x "$T/bin/tui"
out=$("$L" 2>&1); rc=$?
check "picker stub that writes nothing = quit" '[ $rc -eq 0 ] && ! grep -q tab.new "$T/calls"'
# temp files cleaned by trap
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; mkdir "$T/tmp"
picks '{"action":"quit"}'
TMPDIR="$T/tmp" "$L" >/dev/null 2>&1
check "pairs / pick-out temp files are removed on exit" '[ -z "$(ls "$T/tmp")" ]'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; mkdir "$T/tmp"; export TUI_RC=0
picks '{"action":"attach","opus":"t5"}'
TMPDIR="$T/tmp" "$L" >/dev/null 2>&1
check "temp files removed after an attach too" '[ -z "$(ls "$T/tmp")" ]'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; export TUI_RC=42
picks '{"action":"attach","opus":"t5"}'
"$L" >/dev/null 2>&1
check "attach via picker + exit 42 still tears the pair down" 'grep -q "^hc kill t5" "$T/calls" && grep -q "^hc kill t6" "$T/calls"'

# --- real TTY detection when not forced: stdin is not a tty here ---
new_env; unset BIGBRAIN_TUI_FORCE_TTY; pair t5 t6 bb-t5; pair t7 t8 bb-t7
out=$("$L" 2>&1 </dev/null); rc=$?
check "no TTY (stdin/stdout redirected), 2 pairs: refuses" '[ $rc -eq 1 ] && ! grep -q "^pick" "$T/calls"'

# --- tab naming and id-based lookup ---
new_env
"$L" >/dev/null 2>&1
check "tab is named 'bb · <folder basename>'" 'grep -q "\"name\":\"bb · proj\"" "$T/calls"'
new_env
cat > "$T/ls.json" <<'J'
{"spaces":[{"name":"sp1","tabs":[{"name":"bb · proj","terminals":[{"terminal":"t77"}]}]}]}
J
"$L" >/dev/null 2>&1
check "name collision in the space adds a short suffix; new pair used, not the same-name tab" 'grep -Eq "\"name\":\"bb · proj · [0-9a-f]{3}\"" "$T/calls" && grep -q "^tui --watch bb-t10 --relay t10" "$T/calls" && ! grep -q "t77" <(grep "^tui" "$T/calls")'
new_env
cat > "$T/ls.json" <<'J'
{"spaces":[{"name":"other","tabs":[{"name":"bb · proj","terminals":[{"terminal":"t77"}]}]}]}
J
"$L" >/dev/null 2>&1
check "same name in a different space is not a collision" 'grep -q "\"name\":\"bb · proj\"" "$T/calls"'
# tab.new returns only a tab id: look it up by id, not by the shared name
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
D="$STUB_DIR"; echo "herdr-app $*" >> "$D/calls"
case "$1 $2" in
  "do tab.new")
    mk() { jq -n --arg id "$1" --arg p "$2" --arg app "$3" '{address:$id,state:"live",status:{app:$app},labels:{"neon.partner":$p,"bigbrain.session":("bb-"+$id)}}' > "$D/terms/$1.json"; }
    mk t60 t61 claude-code; mk t61 t60 antigravity; echo '{"tab":{"id":"tab9"}}' ;;
  "ls ") echo '{"spaces":[{"name":"sp1","tabs":[{"id":"tab1","name":"bb · proj","terminals":[{"terminal":"t77"}]},{"id":"tab9","name":"bb · proj","terminals":[{"terminal":"t60"},{"terminal":"t61"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
chmod +x "$T/bin/herdr-app"
"$L" >/dev/null 2>&1
check "tab.new returns a tab id: terminal found by id, a same-name tab is not grabbed" 'grep -q "^tui --watch bb-t60 --relay t60 OPUS=t60" "$T/calls" && ! grep -q "t77" <(grep "^tui" "$T/calls")'
new_env
cat > "$T/bin/herdr-app" <<'STUB'
#!/usr/bin/env bash
echo "herdr-app $*" >> "$STUB_DIR/calls"
case "$1 $2" in
  "do tab.new") echo '{}' ;;
  "ls ") echo '{"spaces":[{"name":"sp1","tabs":[{"name":"bb · proj","terminals":[{"terminal":"t77"}]},{"name":"bb · proj","terminals":[{"terminal":"t78"}]}]}]}' ;;
  *) echo '{}' ;;
esac
STUB
out=$("$L" 2>&1); rc=$?
check "no id from tab.new and the name is not unique: fails, grabs nothing" '[ $rc -ne 0 ] && ! grep -q "^hc kill" "$T/calls" && ! grep -q "^tui" "$T/calls"'

# --- concurrency: two launches with 0 pairs make exactly one ---
new_env; export STUB_CREATE_DELAY=1 BIGBRAIN_TUI_LOCK_WAIT=10
"$L" >/dev/null 2>&1 & p1=$!; "$L" >/dev/null 2>&1 & p2=$!; wait $p1 $p2
check "two simultaneous launches with 0 pairs: exactly one pair (re-check inside the lock)" '[ "$(grep -c tab.new "$T/calls")" = 1 ]'

# --- review fixes ---
# my_space: label holds the space id, terminal not in any tab: map id -> name; unknown id -> ""
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; tweak t1 '.labels["herdr.space"]="sp7cec"'
echo '{"spaces":[{"id":"sp7cec","name":"Work","tabs":[]}]}' > "$T/ls.json"
"$L" >/dev/null 2>&1
check "my_space: herdr.space label (an id) is mapped to the space name" 'grep -q -- "--space Work --cwd" "$T/calls"'
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5; tweak t1 '.labels["herdr.space"]="sp9zzz"'
"$L" >/dev/null 2>&1
check "my_space: unresolvable id is never passed raw (empty)" '! grep -q "sp9zzz" <(grep "^pick" "$T/calls") && grep -q -- "--space  --cwd" "$T/calls"'
# tab_exists: label is the space id, name differs
new_env; tweak t1 '.labels["herdr.space"]="sp7cec"'
echo '{"spaces":[{"id":"sp7cec","name":"Work","tabs":[{"name":"bb · proj","terminals":[{"terminal":"t77"}]}]}]}' > "$T/ls.json"
"$L" >/dev/null 2>&1
check "collision suffix works when herdr.space matches the space .id while .name differs" 'grep -Eq "\"name\":\"bb · proj · [0-9a-f]{3}\"" "$T/calls"'
# teardown hygiene
new_env; pair t5 t6 bb-t5; tweak t5 '.labels["bigbrain.kind"]="tui" | .labels.bigbrain="1"'
mkdir -p "$HOME/.local/state/bigbrain"; : > "$HOME/.local/state/bigbrain/settings.bb-t5.json"
"$L" --close t5 >/dev/null 2>&1
check "teardown clears bigbrain.kind label" 'grep -q "^hc label t5 .*bigbrain.kind=" "$T/calls" && [ ! -f "$HOME/.local/state/bigbrain/settings.bb-t5.json" ]'
new_env; mkterm t5 claude-code '{"bigbrain":"1","neon.partner":"t99","bigbrain.session":"bb-t5"}'
mkdir -p "$HOME/.local/state/bigbrain"; : > "$HOME/.local/state/bigbrain/settings.bb-t5.json"
"$L" --close t5 >/dev/null 2>&1
check "broken Opus close: fallback stop, labels cleared, settings file removed" 'grep -q "^fallback stop t5" "$T/calls" && grep -q "^hc label t5 .*bigbrain.kind=" "$T/calls" && grep -q "^hc kill t5" "$T/calls" && [ ! -f "$HOME/.local/state/bigbrain/settings.bb-t5.json" ]'
new_env; pair t5 t6 bb-t5; export TUI_RC=42
mkdir "$T/state/tui-launch.lock"; echo 999999 > "$T/state/tui-launch.lock/pid"
BIGBRAIN_TUI_LOCK_WAIT=3 "$L" --attach t5 >/dev/null 2>&1
check "exit 42 teardown runs under a (best-effort) lock and leaves none behind" 'grep -q "^hc kill t5" "$T/calls" && [ ! -d "$T/state/tui-launch.lock" ]'
# edge guards
new_env; pair t5 t6 bb-t5
for combo in "--list-json --new" "--list-json --attach t5" "--close t5 --new" "--close t5 --attach t5" "--list-json --close t5"; do
  out=$("$L" $combo 2>&1); rc=$?
  check "rejects: $combo" '[ $rc -eq 1 ] && ! grep -q "^hc kill" "$T/calls" && ! grep -q tab.new "$T/calls" && ! grep -q "^\[" <<<"$out"'
done
# remote ids skipped
new_env; pair t5 t6 bb-t5; mkterm t9 claude-code '{"bigbrain":"1","neon.partner":"t99"}'; tweak t9 '.address="other/t9"'
js=$("$L" --list-json 2>/dev/null)
check "scan skips remote-machine ids containing /" '[ "$(jq length <<<"$js")" = 1 ] && [ "$(jq -r ".[0].opus" <<<"$js")" = t5 ]'
# picker: opus appeared after the list was sent
new_env; export BIGBRAIN_TUI_FORCE_TTY=1; pair t5 t6 bb-t5
cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
D="$STUB_DIR"
if [ "$1" = pick ]; then
  echo "pick $*" >> "$D/calls"; shift; while [ $# -gt 0 ]; do case "$1" in --pick-out) of=$2;; esac; shift; done
  n=$(( $(cat "$D/picknum" 2>/dev/null || echo 0) + 1 )); echo $n > "$D/picknum"
  if [ $n = 1 ]; then
    for p in "t7 t8"; do set -- $p
      jq -n '{address:"t7",state:"live",status:{app:"claude-code"},labels:{"neon.partner":"t8"}}' > "$D/terms/t7.json"
      jq -n '{address:"t8",state:"live",status:{app:"antigravity"},labels:{"neon.partner":"t7"}}' > "$D/terms/t8.json"
    done
    echo '{"action":"attach","opus":"t7"}' > "$of"
  else echo '{"action":"quit"}' > "$of"; fi
  exit 0
fi
echo "tui $*" >> "$D/calls"
STUB
"$L" >/dev/null 2>&1
check "picker choice that appeared since the list was sent is accepted after one refresh" 'grep -q "^tui --watch bb-t7 --relay t7" "$T/calls" && [ "$(grep -c "^pick pick" "$T/calls")" = 1 ]'

echo "passed $pass, failed $fail"; [ $fail -eq 0 ]
