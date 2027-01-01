# Roadmap

Fewer false alarms come first. A new rule ships only if most of its alerts are useful.

The numbers below come from a rough prototype script, not from gdrigor, run on the official Godot demos and eight open source Godot 4 projects: 1805 scripts and 1291 scenes. Expect them to move once a rule is written.

## Next

In this order:

1. **Fewer false alarms** in the rules we have. Aim for less than 10% wrong alerts for any rule that is on by default.
2. **`missing-signal-method`**: a scene connects a signal to a method that the script does not have. Only `_on_...` names at first, which cannot be methods of the engine. Of 2125 connections checked, 19 pointed to nothing (14 of them in addons), and all 19 were real.
3. **`missing-res-path`, same answer on every system**: a path with the wrong case goes unnoticed on Windows and macOS, then fails in the exported game. Check `project.godot` too: 1 real case there.
4. **`missing-node-path`**: a `$Path` or `%Name` that no scene using the script contains. Quiet when guarded by `has_node`, and for instances it cannot read. Of about 5900 paths, 4 real bugs and 1 false alarm.

## Then, a release with no new rule

Version 0.4 only makes gdrigor more reliable:

- **Broken and odd files**: feed it thousands of damaged scripts and scenes. It must never crash, hang or write a file it did not understand.
- **Real projects**: run every release on the same set of public games, and read every alert that appears or disappears.
- **`--fix`**: run small scripts in Godot before and after, and compare what they print.
- **Every system**: start the published programs on Windows, macOS and Linux, not only the tests.
- **False alarms**: a new blind count, on projects never used before. Any rule above 10% is fixed, or turned off by default.
- **Bugs first**: no open bug report or false alarm left when it ships.

## After that, things written twice

Version 0.5, each one measured on real projects first:

- **`repeated-string` inside one file**: today it needs three files. Three tests on the same word in one script deserve a constant too. Text shown to the player does not count.
- **`repeated-expression`**: the same calculation with a number, such as `WIDTH - 28.0`, three times in a function. Not numbers alone: two things that are both `0.8` are mostly a coincidence, and sharing a constant would tie them together.

## Later

- **Godot's own types**: nodes, methods, signals. It lets `missing-signal-method` check every name.
- **Use after `await`**: a node or object that may be gone.
- **`untyped-node-inference`**, off by default: `var x := $Node` is only a `Node`. 81 lines in 35 scripts.
- **Editor support**, only if people ask.

## Maybe

Only with a real bug to show for it.

- **Threads and servers**: `thread-not-joined`, `rid-not-freed`, `scene-tree-from-thread`, `unlocked-resize`, `server-thread-setting`. The first two found nothing, in the 7 files that start a thread and the 5 that create a RID.
- **A second place in a message**, such as the scene behind an alert on a script.

## Not planned

| Idea | Why not |
| --- | --- |
| `input-in-process` | Polling `Input` in `_process` is correct Godot. 71 lines, no bug in the 16 read |
| `property-after-add-child` | Usually harmless, sometimes required. 53 lines, no bug in the 16 read |
| `process-get-node` | 157 lines, all in the demos, and cheap. `load-in-process` covers the costly searches |
| `process-connect` | No case found. `repeated-lambda-connect` covers the usual mistake |
| `server-read-in-process` | A performance guess that only a profiler can settle |
| `orphan-node` | Needs to follow the node everywhere. No real leak among the 6 candidates |
| `tool-without-guard` | 160 scripts, and most tool scripts are right without it |
| `export-preload-default`, `parent-chain` | Deliberate in the cases read |
| `hardcoded-key`, `prefer-uid`, `deep-node-path` | Taste, and noisy: 151, 419 and 443 lines |
| `class-file-name`, `redundant-type-hint`, `ambiguous-inference` | Taste: 171 of 612 class names differ from their file, mostly on purpose |
| `mixed-typing` | Godot has `UNTYPED_DECLARATION` |
| A formatter, a cache | Other tools format, and a run is already fast |
| More dependencies (`clap`, `serde`, `rayon`, `tree-sitter`...) | One dependency, [gdsyntax](https://github.com/q-rault/gdsyntax), on purpose |
| Reading `gdlint-ignore` | GDQuest's linter reads it, so one comment would silence two tools |
