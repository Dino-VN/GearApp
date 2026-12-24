#!/bin/sh
set -eu
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/gearapp-target}"
if [ "${GEARAPP_FAST_RELEASE:-0}" = "1" ]; then
  exec cargo run --profile release-fast "$@"
fi
exec cargo run "$@"
