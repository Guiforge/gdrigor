# Changelog

## 0.4.0

- The Linux programs of the releases are several times faster. They now need glibc 2.35 or later (Ubuntu 22.04, Debian 12): on older or musl systems, build with `cargo install`.
- `--fix` no longer turns `var a := k in d.keys()` into a line Godot refuses to load when `d` has no type.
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
