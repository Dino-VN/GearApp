#!/usr/bin/env bash
# Makes the app crash on purpose and checks that it leaves what a report needs. Sends nothing.
# Usage: test-crash.sh <program>
set -uo pipefail
APP="${1:?program}"
HOME="$(mktemp -d)"
export HOME GEARAPP_FORCE_DEMO=1 GEARAPP_TRY_REPORTS=crash
"$APP" --demo </dev/null >/dev/null 2>&1
echo "crash: ended with $?"
LOG="$(find "$HOME" -name last-run.log)"
[ -n "$LOG" ] && grep -a -A 12 "gearapp crash: signal" "$LOG" && exit 0
echo "crash: no log"
exit 1
