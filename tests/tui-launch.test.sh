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
  "ls ") echo '{"spaces":[]}' ;;
  *) echo '{}' ;;
esac
STUB
  cat > "$T/bin/tui" <<'STUB'
#!/usr/bin/env bash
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
  unset STUB_NO_CREATE STUB_CREATE_DELAY TUI_RC
}
pair() { # opus neon [session]
  jq -n --arg id "$1" --arg p "$2" --arg s "${3:-}" '{address:$id,state:"live",status:{app:"claude-code"},labels:({"neon.partner":$p} + (if $s=="" then {} else {"bigbrain.session":$s} end))}' > "$T/terms/$1.json"
  jq -n --arg id "$2" --arg p "$1" '{address:$id,state:"live",status:{app:"antigravity"},labels:{"neon.partner":$p}}' > "$T/terms/$2.json"
}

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
check "2 pairs: fail closed" '[ $rc -ne 0 ] && grep -q "2 live" <<<"$out" && ! grep -q "^tui" "$T/calls" && ! grep -q "tab.new" "$T/calls"'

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
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bigbrain-pair","terminals":[{"terminal":"t50"}]}]}]}' ;;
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
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bigbrain-pair","terminals":[{"terminal":"t50"}]}]}]}' ;;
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
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bigbrain-pair","terminals":[{"terminal":"t50"}]}]}]}' ;;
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
  "ls ") echo '{"spaces":[{"tabs":[{"name":"bigbrain-pair","terminals":[{"terminal":"t77"}]}]}]}' ;;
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

echo "passed $pass, failed $fail"; [ $fail -eq 0 ]
