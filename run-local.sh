#!/bin/sh
set -eu
cd "$(dirname "$0")/blood"
exec blood run gearapp.main "$@"
