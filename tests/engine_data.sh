#!/usr/bin/env bash
# Rewrites the data taken from Godot, with the `godot` of the PATH or `$GODOT`, and `jq`.
set -euo pipefail
rules=$(cd "$(dirname "$0")/../src/rules" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$work" && "${GODOT:-godot}" --headless --dump-extension-api >/dev/null)
api=$work/extension_api.json

# One class per line: name, parent or `-`, signals, virtual methods sorted.
jq -r '.classes[] | [.name, .inherits // "-", .signals[]?.name, ([.methods[]? | select(.is_virtual) | .name] | sort[])]
  | join(" ")' "$api" >"$rules/engine_classes.txt"
jq -r '.classes[].methods[]? | select(.is_virtual | not)
  | select(.return_value.type == "Dictionary" or .return_value.type == "Array") | .name' "$api" |
  LC_ALL=C sort -u >"$rules/typing/engine_returns.txt"
