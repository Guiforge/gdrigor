#!/usr/bin/env bash
# Starts a built program before it is published: tests/smoke.sh PROGRAM VERSION
set -euo pipefail
program=$1
version=$2

# `tr`: the program built for Windows may end its lines with a return.
said=$("$program" --version | tr -d '\r')
[ "$said" = "gdrigor $version" ] || { echo "--version says '$said', not 'gdrigor $version'"; exit 1; }

game=$(mktemp -d)
trap 'rm -rf "$game"' EXIT
touch "$game/project.godot"
# Many files, to notice a program that is far slower than it should be, as the static Linux
# programs of 0.3.0 were with several threads. The run prints its time.
{
  printf 'extends Node\n'
  for i in $(seq 0 39); do
    printf '\n\nfunc step_%s(n: int) -> void:\n\tvar next := n - 1\n\tif next > %s:\n\t\tstep_%s(next * 2 + %s)\n' \
      "$i" "$i" $(((i + 1) % 40)) "$i"
  done
} > "$game/clean.gd"
# From inside the folder: a Windows command line is short.
# By hundreds: macOS lets a program open 256 files at once.
(cd "$game" && printf 'clean_%s.gd\n' {1..2000} | xargs -n 100 sh -c 'tee "$@" < clean.gd > /dev/null' sh)
echo 'strict = true' > "$game/gdrigor.toml"
printf 'extends Node\n\n\nfunc _ready() -> void:\n\tprint(get_children().size() == 0)\n' > "$game/faulty.gd"

SECONDS=0
code=0
# Bare scripts have no `.uid` and no scene.
found=$("$program" "$game" --format json --disable missing-uid,unused-script) || code=$?
took=$SECONDS
echo "$found"
[ "$code" = 1 ] || { echo "exit code $code, not 1"; exit 1; }
[ "$(grep -o '"rule"' <<< "$found" | wc -l)" -eq 1 ] && grep -q '"size-zero"' <<< "$found" ||
  { echo "expected one size-zero alert"; exit 1; }
[ "$took" -le 10 ] || { echo "$took s for 2000 files: far too slow"; exit 1; }
