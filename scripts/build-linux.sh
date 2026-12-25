#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
exec blood build gearapp.main -o gearapp
