#!/usr/bin/env bash
# Makes the app crash and hang on purpose and checks that it leaves what a report needs. Sends nothing.
# Usage: test-crash.sh <program>
set -uo pipefail
APP="${1:?program}"
export GEARAPP_FORCE_DEMO=1
# How, the words to look for, and after how many seconds to end it.
try() {
  local log
  HOME="$(mktemp -d)"
  export HOME
  GEARAPP_TRY_REPORTS="$1" "$APP" --demo </dev/null >/dev/null 2>&1 &
  local pid=$!
  ( sleep "$3"; kill -9 "$pid" ) >/dev/null 2>&1 &
  wait "$pid"
  echo "$1: ended with $?"
  log="$(find "$HOME" -name last-run.log)"
  [ -n "$log" ] && grep -a -A 12 "$2" "$log" && return 0
  echo "$1: no log"
  return 1
}
# The main loop only turns with a window, which the Linux machines of the CI have not.
HANG=""
if [ "$(uname)" = Darwin ]; then try hang "gearapp hang:" 50 & HANG=$!; fi
FAILED=0
try crash "gearapp crash: signal" 30 || FAILED=1
[ -z "$HANG" ] || wait "$HANG" || FAILED=1
exit "$FAILED"
