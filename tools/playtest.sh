#!/bin/sh
# Run the sibling Jade checkout against this editor’s saved levels, without copying files.
set -eu
fail() { printf '%s\n' "$1" >&2; exit 2; }
usage='Usage: sh tools/playtest.sh MAP_NAME [--check]'
[ "$#" -ge 1 ] && [ "$#" -le 2 ] || fail "$usage"
case "$1" in ''|*[!A-Za-z0-9_-]*) fail "$usage";; esac
if [ "$#" -eq 2 ]; then [ "$2" = --check ] || fail "$usage"; fi
cd -P "$(dirname "$0")/.."
[ -f "assets/maps/$1.json" ] || fail "Save $1 in Jade-ed first."
manifest=${JADE_DIR:-../jade}/Cargo.toml
[ -f "$manifest" ] || fail 'Set JADE_DIR to the absolute path of your trusted Jade checkout.'
[ -f "${JADE_DIR:-../jade}/src/cli.rs" ] || fail 'Update Jade: this checkout predates --check and --map.'
export BEVY_ASSET_ROOT="$PWD"
# In the editor catalogue test.json is the legacy draft, not Platform 07.
export JADE_EDITOR_CATALOG=1
run() { cargo run --locked --manifest-path "$manifest" -- "$@"; }
run --check "$1"
if [ "$#" -eq 1 ]; then run --map "$1"; fi
