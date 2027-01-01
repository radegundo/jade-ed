#!/bin/sh
set -eu
test "$1" = --check-encounter
test -s "assets/maps/$2.json"
test -s "assets/encounters/$2.json"
