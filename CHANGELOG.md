# Changelog

## 0.12.0

- New rule `packed-array-in-constant`: a `const` such as `Dictionary[String, PackedStringArray] = {"x": ["a"]}`, which Godot 4.8 reads with a wrong size, or crashes on.
- `gdsyntax` 0.3.1.

## 0.11.0

- `string-signal-connect`, `ignored-result` and `dictionary-as-object` read the type of a name from the declaration in scope, not from the first namesake of the file.
- `extends "base.gd"`, a relative path, is followed to find the function a method overrides: fewer false alarms of `too-many-arguments`, `call-by-literal-name`, `parameter-read-by-keys` and the rules of serialization.
- The untyped rules stay quiet on more signatures the engine imposes (`_surface_get_arrays`, `_get_diff`, `_set_format`...) and on more engine methods that return a `Dictionary` or an `Array` (`Time.get_date_dict_from_unix_time`, `get_collision_result`...).
- `cargo install` no longer fails when a newer Rust finds something to warn about in the code of gdrigor.
- `--add-ignores` writes a comment for each line, however many there are, so a new fault is reported. Only an alert about a whole script, such as `unused-script`, still gets `ignore-file=`. Those already written keep working.
- `--help` says what each option does, and the exit codes. An error no longer repeats it.
- The summary counts all the alerts, lists the most frequent rules first and says what to do next. "silenced" is now "hidden by ignore comments".
- `--add-ignores` and `--fix` say which files they changed, and how many alerts each.
- For an alert no comment can silence, such as one in `project.godot`, `--add-ignores` gives the `[ignore-in]` line to write.
- Run in a folder without `project.godot`, gdrigor names the project just above or below it.
- `--format=json`, `--disable=x` and `--add-ignores=x` are accepted, and `--explain` without a name says it needs one.
- The `.gdrigor-tmp` file an interrupted `--fix` or `--add-ignores` may leave is named, with what to do.
- An output that cannot be written, such as on a full disk, ends with an error and exit code 2, not 0.
- `--help` and `--version` are accepted after the folder.
- The README says which archive to download, and gives a GitHub workflow.

## 0.10.0

- New rule `await-in-callback`: an `await` in the lambda of `filter`, `any`, `all`, `reduce`, `sort_custom` or `bsearch_custom`, which do not wait for it.

## 0.9.0

- New rule `godot3-connect`: `connect("pressed", self, "_on_pressed")` is Godot 3, and connects nothing in Godot 4.
- New rule `thread-not-joined`: a `Thread` in a local variable that is started and never waited for.
- New rule `unawaited-task`: `WorkerThreadPool.add_task(...)` whose number is thrown away, so the task is never freed.
- `unused-variable` no longer says to keep the call of `var t := Timer.new()`, which would leave a node that nothing frees.

## 0.8.0

Settings, without editing rules one by one. A `gdrigor.toml` written for 0.7 works as before, unless it holds one of the mistakes listed at the end.

- `enable`, `disable` and `--disable` take families: `disable = ["naming"]`. A rule wins over its family. `enable` of a family turns on its strict rules; the optional ones are still asked for by name.
- `[ignore-in]` silences rules in some folders: `"levels/*" = ["function-too-long"]`.
- `[limits]` sets how much `function-too-long`, `file-too-long`, `too-complex`, `deep-nesting` and `too-many-arguments` accept.
- `godot-version = "4.3"` checks for an older version than the one of `project.godot`.
- `gdrigor --show-settings` prints which rules run and why, the limits and the version of Godot.
- One page for every setting, with the rules of `gdlint` and their names here: [SETTINGS.md](SETTINGS.md).
- The version of Godot is read in `project.godot` only, no longer in another `.cfg` file.

Settings that did nothing, or not what they said, are now errors:

- a general key, such as `godot-version` or `user-root`, written after `[banned-words]`;
- a key or a section written twice;
- a `names` or `palette` path that is absolute or has `..`;
- `spacings` without a `palette` that declares it;
- an empty `user-root` or `check-function`, and a `min-font-size` of zero or less.

## 0.7.0

Values that cannot be missing, links typed by hand, and copied code.

- New rule `null-check-on-value`: `path == null` is always false when `path` is a `String`, or any other type that cannot be null.
- New rule `invalid-uid`: a `uid://` that Godot cannot read, such as `uid://drill_effect`, in scripts, scenes, resources, `project.godot` and `.uid` files. One alert for each id, where it is defined.
- New rule `unused-variable`: a local variable that nothing reads, as Godot's `UNUSED_VARIABLE` warning sees it.
- New strict rule `duplicated-block`: the same run of statements written twice, at least 3 statements, 70 tokens and 7 lines long.
- `--add-ignores` says which alerts no comment can silence.
- The column of an alert on the first line of a file with a byte order mark is no longer one too far.

## 0.6.0

Rules about data that comes from elsewhere, and a few silent mistakes.

- `objects-from-file` also reports `JSON.to_native(x, true)` and `allow_object_decoding = true`.
- New optional rule `expression-from-data`: `Expression.parse` on a text that is not written in the project.
- New rule `archive-path-traversal`: a file from a zip written without refusing `..`.
- `typed-array-from-map` also reports the `[...]` of a ternary stored in a typed array.
- New rule `strip-characters`: `lstrip("res://")` removes letters, not a prefix.
- New rule `or-literal`: `x == 1 or 2` is always true.
- New rule `tr-formatted`: `tr("Score: %d" % 3)` is never translated.
- New rule `is-class-script-name`: `x.is_class("MyClass")` is always false for a class of a script.
- New rule `find-as-condition`: `if s.find(x):` is true when `x` is absent.
- New strict rule `negated-operator`: `not x in y` reads better as `x not in y`, and `--fix` writes it. `not x is T` is reported from Godot 4.3, where `is not` exists.
- `only-used-by-tests` no longer makes a very large project take a minute: 2364 scripts went from 19 s to 1.4 s.

## 0.5.0

No new rule.

- `repeated-string`, still optional, also reports a word that one file tests three times. When a constant of that file already holds it, the message names the constant. `d.has("label")` does not count in a file that reads `d.label`.

## 0.4.0

No new rule: this version is about being right and being solid.

**Changed defaults.** Only the rules about code that misbehaves, crashes, does nothing or misleads run now. Typing, naming, style and size rules are *strict*. To keep them, add this line to `gdrigor.toml`, next to `project.godot`:

```toml
strict = true
```

Or pass `--strict` once, or list the ones you want in `enable`. Ignore comments for the rules that no longer run stay silent. `RULES.md` marks each strict rule. `dictionary-as-object`, `dictionary-return`, `tween-without-kill` and `parameter-read-by-keys` are optional: list them in `enable` even with `strict = true`.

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
- `dictionary-return` is now off by default: none of the alerts read on real projects was useful.
- `dictionary-as-object` is now optional too: of ten wrong alerts read on real projects, eight were its own. It also follows a second variable on the way to `JSON.stringify`.
- A `test` or `tests` folder at any depth is a folder of tests by default.
- A function named in a `.csv` or `.json` table, and the virtual methods of the `*Extension` classes, are used. A function only called by a dead one of the same name says so.
- `repeated-lambda-connect`, `missing-res-path`, `unconditional-redraw`, `await-in-process` and `shared-resource-mutation` skip early returns, ignored files, animations and the theme of the project.
- Test suites of GUT and GdUnit4, their base suites and their switched off tests are not reported as unused.
- `unused-function` skips overrides in scripts whose base class is unknown, and no longer asks to remove a handler that a scene calls under another name.
- `unused-script` stays quiet when the project has a scene or resource that cannot be read.
- `string-signal-connect` reports only `self` and receivers whose written type has the signal.
- `dictionary-as-object` skips data given to `rpc` or `format`.
- `untyped-array` and `untyped-dictionary` accept a written `Variant`, JavaScript callbacks and engine results.
- `repeated-lambda-connect`, `tuple-return`, `commented-out-code`, `missing-res-path`, `ignored-result`, `objects-from-file`, `only-used-by-tests` and `misplaced-doc-comment` skip or explain more cases read on real projects.

More solid:

- The Linux programs of the releases are several times faster. They now need glibc 2.35 or later (Ubuntu 22.04, Debian 12): on older or musl systems, build with `cargo install`.
- `--fix` no longer turns `var a := k in d.keys()` into a line Godot refuses to load when `d` has no type.
- `--add-ignores` leaves a file with an ignore comment that silences nothing: run `gdrigor --fix` first, it removes such comments.
- Deeply nested code can no longer overflow the stack, which was smaller on Windows.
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
