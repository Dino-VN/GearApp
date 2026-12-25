#!/bin/sh
set -eu
cd "$(dirname "$0")"
exec blood run gearapp.main "$@"
