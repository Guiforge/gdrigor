# Changelog

## 0.4.0

No new rule: this version is about being right and being solid.

Fewer wrong alerts:

- Files that say a tool wrote them and that nobody should edit them get no alert at all.
- `misplaced-doc-comment` skips banners like `## vars ######`.
- `tween-without-kill` is now off by default: whether two tweens overlap often depends on timing, which the code does not show. Add it to `enable` to keep it.
- `parameter-read-by-keys` is now off by default too: it still takes too much real data, such as JSON, for an object.
- `parameter-read-by-keys` and `untyped-dictionary` skip a method name that several scripts declare and that is called on an object.
- `tuple-return` and `dictionary-return` skip `to_pretty`.
- `dictionary-as-object` follows data into `JSON.stringify` through `append` and `=`, and skips a dictionary whose keys a `for` reads.
- `private-access` skips calls like `_connect`, named after a method of `Object`.
- `call-by-literal-name` skips a hook that no script of the game has, guarded by `has_method`.
- `call-by-literal-name` skips the text given to a method or a signal, and calls on classes of the engine.
- `parameter-read-by-keys` skips functions that a list runs, such as with `filter`, and the keys of `get_property_list`.
- `duplicated-load` skips a file listed several times in one table.
- `only-used-by-tests` skips `mock`, `mocks` and `fixtures` folders.
- `missing-res-path` skips an add-on that `.gitignore` leaves out.

More solid:

- The Linux programs of the releases are several times faster. They now need glibc 2.35 or later (Ubuntu 22.04, Debian 12): on older or musl systems, build with `cargo install`.
- `--fix` no longer turns `var a := k in d.keys()` into a line Godot refuses to load when `d` has no type.
- `--add-ignores` leaves a file with an ignore comment that silences nothing: run `gdrigor --fix` first, it removes such comments.
- `--add-ignores` no longer takes minutes on a very long file with thousands of alerts.
- Tested on several hundred thousand damaged projects: no crash, no broken file.
- Each published program is started on its system before the release goes out.

## 0.3.0

- New rule `missing-signal-method`: a scene connects a signal to an `_on_...` method that the script does not have.
- New rule `missing-node-path`: a `$Path` or `%Name` that no scene using the script has.
- `missing-res-path` reports a path with the wrong case on every system, and checks the autoloads, main scene, icon and splash image of `project.godot`.

## 0.2.0

- `--fix` corrects `size-zero`, `non-augmented-assignment`, `range-zero-start`, `needless-bool`, `in-keys` and `unused-ignore`, when the code cannot behave differently and no comment is lost.
- `--explain RULE` prints what a rule is about.
- `--format github` for annotations on pull requests, `--format json` for your tools.
- `--add-ignores` no longer writes through a link, which could lead to an excluded folder.

## 0.1.0

First release.

- 112 rules: naming, structure, Godot traps, typing, dead code, clarity, tests, project conventions.
- `# gdrigor: ignore=` comments with a mandatory reason, and `--add-ignores` to adopt the linter on an old project.
- Settings in `gdrigor.toml`.
- Hook for prek and pre-commit.
