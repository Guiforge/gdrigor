# Roadmap

Fewer false alarms come first. A new rule ships only if most of its alerts are useful.

The numbers below come from a rough prototype script, not from gdrigor, run on the official Godot demos and eight open source Godot 4 projects: 1805 scripts and 1291 scenes. Expect them to move once a rule is written.

## Always

**Fewer false alarms.** Aim for less than 10% wrong alerts for any rule that is on by default. Before each release, two versions are compared on the same public games, and every alert that appears or disappears is read.

## Next, copied code and impossible values

Version 0.7: **`duplicated-block`**, strict, for the same block of code in two scripts. A rough search found 61 pairs of files in 6 of 12 projects.

Two small ones come with it, from a look at 31 public projects:

- **`null-check-on-value`**: `if path == null` is never true when `path` is a `String`, or any other type that cannot be null. Write `path.is_empty()`. All 14 cases read were real mistakes.
- **`invalid-uid`**: a `uid://` typed by hand, such as `uid://drill_effect`, that Godot can never have made. The link breaks when the file moves.

And one from [gdtoolkit](https://github.com/Scony/godot-gdscript-toolkit):

- **`unused-variable`**: a local variable that nothing reads. Godot warns in the editor, but nothing stops the commit. 17 cases outside tests in 10 projects, and the 10 read were all dead.

## Then, settings

Version 0.8. `gdrigor.toml` already has `strict`, `enable`, `disable`, `exclude` and `tests`, refuses names it does not know, and the version of Godot comes from `project.godot`. What is missing, compared with Ruff:

- **Families**: `disable = ["naming"]` instead of nine rules one by one, and the same in `enable`.
- **Ignores by folder**: `"levels/*" = ["function-too-long"]`, without turning the rule off everywhere.
- **Limits**: the longest function, file and list of parameters you accept. Limits are often changed in the 119 public `gdlintrc` files we read.
- **`godot-version`**: only to check against another version than the one in `project.godot`, such as the oldest one an add-on supports.
- **`gdrigor --show-settings`**: which rules run, and why.
- **One page** that lists every setting, with a complete example.
- **Coming from gdlint**: a short table of its rules and their names here.

## Later

- **Godot's own types**: nodes, methods, signals. It lets `missing-signal-method` check every name.
- **Use after `await`**: a node or object that may be gone.
- **`untyped-node-inference`**, off by default: `var x := $Node` is only a `Node`. 81 lines in 35 scripts.
- **Editor support, a GitHub action, a GitLab report**, only if people ask.

## Maybe

Only with a real bug to show for it.

- **Threads and servers**: `thread-not-joined`, `rid-not-freed`, `scene-tree-from-thread`, `unlocked-resize`, `server-thread-setting`. The first two found nothing, in the 7 files that start a thread and the 5 that create a RID.
- **A signal connected to a node without a script.** None found in the projects tried.

## Not planned

| Idea | Why not |
| --- | --- |
| `repeated-expression` | The same calculation three times in a function. Written and tried: a variable is only safe when nothing can change the value, and then 7 alerts were left in 16 projects, 4 of them useful |
| A number alone written several times | Two things that are both `0.8` are mostly a coincidence |
| `input-in-process` | Polling `Input` in `_process` is correct Godot. 71 lines, no bug in the 16 read |
| `property-after-add-child` | Usually harmless, sometimes required. 53 lines, no bug in the 16 read |
| `d.get(key, [])` into a typed array, for `typed-array-from-map` | It crashes when the key is missing. All 8 alerts on 15 projects, in one block of code, had keys that are always there: 0 real crash |
| `process-get-node` | 157 lines, all in the demos, and cheap. `load-in-process` covers the costly searches |
| `process-connect` | No case found. `repeated-lambda-connect` covers the usual mistake |
| `server-read-in-process` | A performance guess that only a profiler can settle |
| `orphan-node` | Needs to follow the node everywhere. No real leak among the 6 candidates |
| `tool-without-guard` | 160 scripts, and most tool scripts are right without it |
| `export-preload-default`, `parent-chain` | Deliberate in the cases read |
| `hardcoded-key`, `prefer-uid`, `deep-node-path` | Taste, and noisy: 151, 419 and 443 lines |
| `class-file-name`, `redundant-type-hint`, `ambiguous-inference` | Taste: 171 of 612 class names differ from their file, mostly on purpose |
| `class-definitions-order`, `max-returns`, `max-public-methods` | Taste: 321, 20 and 27 alerts in 10 projects. In the public `gdlintrc` files, these are the three rules most often turned off |
| `max-line-length`, `trailing-whitespace` | A formatter does it |
| Reading a `gdlintrc` | Most of it sets rules that do not exist here |
| `mixed-typing` | Godot has `UNTYPED_DECLARATION` |
| A formatter, a cache | Other tools format, and a run is already fast |
| More dependencies (`clap`, `serde`, `rayon`, `tree-sitter`...) | One dependency, [gdsyntax](https://github.com/q-rault/gdsyntax), on purpose |
| Reading `gdlint-ignore` | GDQuest's linter reads it, so one comment would silence two tools |
