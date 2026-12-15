#!/bin/sh
set -eu
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/gearapp-target}"
exec cargo run "$@"
