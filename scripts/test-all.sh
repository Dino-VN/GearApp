#!/usr/bin/env bash
# Runs every test suite, three at a time, or JOBS of them. BLOOD: another command than `blood`.
set -uo pipefail
cd "$(dirname "$0")/.."
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
export OUT
run() {
  local log
  log="$OUT/$(basename "$1").txt"
  if "${BLOOD:-blood}" test "$1" --engine "$2" >"$log" 2>&1; then echo "ok      $1  $(grep -aE 'passed=' "$log" | tail -1)"; else echo "FAILED  $1"; tail -40 "$log"; return 1; fi
}
export -f run
# These two need no C library and take long to compile.
suite() { case "$1" in tests/keyboard_tests.blood|src/devices/mouse/protocol_tests.blood) echo "$1 vm" ;; *) echo "$1 native" ;; esac; }
FAILED=0
# The first one alone: started together on a new checkout they trip over each other setting up .blood.
run tests/i18n_tests.blood native || FAILED=1
for f in tests/*_tests.blood $(find src -name '*_tests.blood'); do [ "$f" = tests/i18n_tests.blood ] || suite "$f"; done | xargs -P "${JOBS:-3}" -I{} bash -c 'run {}' || FAILED=1
exit "$FAILED"
