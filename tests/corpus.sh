#!/usr/bin/env bash
# Shows the alerts that appear and disappear between two gdrigor programs on public projects,
# without and with `--strict`, then checks that a second `--fix` of NEW changes nothing:
#   tests/corpus.sh OLD NEW [FOLDER]
# FOLDER keeps the projects from one run to the next. They are strangers' code: they are only
# read, never run, never opened in Godot, and `--fix` only ever writes in a copy.
set -euo pipefail
export LC_ALL=C GIT_LFS_SKIP_SMUDGE=1

old=$(realpath "$1")
new=$(realpath "$2")
corpus=${3:-${XDG_CACHE_HOME:-$HOME/.cache}/gdrigor-corpus}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
: > "$work/faults"

# An older program may lack an option: its usage, asked for or printed on an error, says so.
accepts() {
  local usage
  usage=$("$1" --help 2>&1 < /dev/null || true)
  grep -q -- "$2" <<< "$usage"
}
modes=(plain)
strict=()
if accepts "$new" --strict; then strict=(--strict); fi
if accepts "$old" --strict && accepts "$new" --strict; then
  modes+=(strict)
else
  echo "--strict is not compared: one of the programs does not have it" >&2
fi
fixes=true
accepts "$new" --fix || { fixes=false; echo "NEW has no --fix: not checked" >&2; }
for mode in "${modes[@]}"; do : > "$work/old-$mode"; : > "$work/new-$mode"; done

# A copy to write in. Without the links, which may lead out of it.
copy() {
  rm -rf "$2"
  mkdir "$2"
  tar -C "$1" --exclude=./.git -cf - . | tar -C "$2" -xf -
  find "$2" -type l -delete
}

# run PROGRAM LABEL ARGUMENTS: the alerts go to $work/out.
run() {
  local program=$1 label=$2 code=0
  shift 2
  "$program" "$@" < /dev/null > "$work/out" 2> /dev/null || code=$?
  # 1: alerts. 2: a file it cannot read, which the output says. Anything else is a crash.
  [ "$code" -le 2 ] || echo "$label: exit code $code" >> "$work/faults"
}

sums() { (cd "$work/fix" && find . -type f -exec cksum {} + | sort); }

fixed=0
while read -r name commit; do
  folder=$corpus/${name//\//_}
  if [ "$(git --git-dir="$folder/.git" rev-parse HEAD 2>/dev/null)" != "$commit" ]; then
    echo "fetching $name" >&2
    git init -q "$folder"
    git -C "$folder" fetch -q --depth 1 "https://github.com/$name" "$commit" < /dev/null
    git -C "$folder" -c core.hooksPath=/dev/null checkout -qf "$commit"
  fi
  cd "$folder"
  projects=$(find . -name project.godot -not -path './.git/*' | sort)
  if [ -z "$projects" ]; then
    if [ -z "$(find . -name '*.gd' -not -path './.git/*' -print -quit)" ]; then
      echo "$name: no .gd file, nothing to compare" >&2
      continue
    fi
    echo "$name: no project.godot, compared as one project in a copy that has one" >&2
    copy "$folder" "$work/whole"
    cd "$work/whole"
    touch project.godot
    projects=./project.godot
  fi
  while read -r project; do
    for mode in "${modes[@]}"; do
      flag=()
      [ "$mode" = plain ] || flag=(--strict)
      for side in old new; do
        # `${flag[@]+...}`: the bash of macOS refuses to expand an empty list.
        run "${!side}" "$name $project: $side program, $mode" "$(dirname "$project")" ${flag[@]+"${flag[@]}"}
        sed "s|^|$name |" "$work/out" >> "$work/$side-$mode"
      done
    done
    if "$fixes"; then
      copy "$(dirname "$project")" "$work/fix"
      sums > "$work/before"
      run "$new" "$name $project: first --fix" "$work/fix" --fix ${strict[@]+"${strict[@]}"}
      sums > "$work/once"
      run "$new" "$name $project: second --fix" "$work/fix" --fix ${strict[@]+"${strict[@]}"}
      sums | cmp -s - "$work/once" ||
        echo "$name $project: a second --fix changes files" >> "$work/faults"
      fixed=$((fixed + $(comm -13 "$work/before" "$work/once" | wc -l)))
    fi
  done <<< "$projects"
done <<'PROJECTS'
bitbrain/beehave fe589153fa780a3f88989578ceb5f539afffb7c2
bitbrain/pandora 89cf4156d63f6d9766f892decbaa6dcbcd67246f
bitwes/Gut cf45f668709d988346e766afee916d4169a9283b
derkork/godot-statecharts 76d226a3efac66a72aea825382b320c94808f409
dialogic-godot/dialogic d0f40633f25481b3dcd1871a76de850b26c10a1b
expressobits/inventory-system 4718764b8f890d380cf0a553578fbdf38cfada05
gdquest-demos/godot-open-rpg d59f2f71bc046ac53239a4e590861269e7100a36
godotengine/godot-benchmarks ff8e67af1eac6054f011ee7137163b64bd0bf7fb
godotengine/godot-demo-projects 64e8cd6dd1495acf1dfa1461d632b9b18abeab0e
godotengine/tps-demo a82f15448e9b015440d3bbdf5e10801b260c4e9f
KoBeWi/Metroidvania-System 8c5903ddf96717a94d1b4f227d1b968ad4f3fcb1
lampe-games/godot-open-rts a628ad3bb6a9a903587a181a7ee3300dbf735e81
MechanicalFlower/Marble e01aae29d39c7ed08739195d67c020fbba302c95
MikeSchulze/gdUnit4 264f025235efb8e77024795fb555132c32291890
nathanhoad/godot_dialogue_manager 18a0b913b8b747a1ce4c3326c14435c1336af184
OpenVicProject/OpenVic 9ccbd6988cd14eb6a05192d114b5b2449d8472ed
peter-kish/gloot 6b09b87ac07a8536779ef1ab0fafc7e99830f948
rakugoteam/Rakugo-Dialogue-System 8cb205634c3c825350127f033d87ac6ccef7dea8
ramaureirac/godot-tactical-rpg cfe785e5b6f88fe8b24559616dfb9a3f8b433f6e
ramokz/phantom-camera 83f3b1a780460bb484e0732dfede9a1f9f6f1e9f
russmatney/dino 3d6b9ca6e31f563e1129f8178dedb4a4c6082f2a
TheDuckCow/godot-road-generator 7cbefde04e57a84499c5d8ba636c9cb4fd7d22c0
PROJECTS

for mode in "${modes[@]}"; do
  echo "== $mode"
  for side in old new; do sort "$work/$side-$mode" -o "$work/$side-$mode"; done
  comm -23 "$work/old-$mode" "$work/new-$mode" | sed 's/^/- /' > "$work/diff"
  comm -13 "$work/old-$mode" "$work/new-$mode" | sed 's/^/+ /' >> "$work/diff"
  cat "$work/diff"
  echo "$(wc -l < "$work/old-$mode") alerts before, $(wc -l < "$work/new-$mode") after"
  # How many gone (-) and new (+) for each rule.
  awk -F': ' '{ print substr($0, 1, 1), $2 }' "$work/diff" | sort | uniq -c
done
! "$fixes" || echo "$fixed files rewritten by --fix, in copies"
cat "$work/faults"
[ ! -s "$work/faults" ]
