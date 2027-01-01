# Settings

None are needed. To change something, write a `gdrigor.toml` next to `project.godot`. A misspelled key, rule or family, a wrong or empty value, a wrong version, a key or a section written twice stops the run with exit code 2 and says the line. A `names` or `palette` script that does not exist, and `spacings` that the palette does not declare, also stop it, without a line.

`gdrigor --show-settings` prints which rules run and why, the limits and the version of Godot. Run it from the project folder, or give the folder.

[A complete example](#a-complete-example) · [Keys](#keys) · [Which rules run](#which-rules-run) · [Families](#families) · [Ignore by folder](#ignore-by-folder) · [Limits](#limits) · [Coming from gdlint](#coming-from-gdlint)

## A complete example

Every setting, with values to replace by yours. The scripts named in `names` and `palette` must exist.

```toml
strict = true                       # also the rules about style, typing and size
enable = ["global-random"]          # optional rules, strict rules or families
disable = ["naming"]                # rules or families
exclude = ["addons", "vendor"]      # read, never judged
tests = ["test_*", "tests/*"]       # files that are tests or tools
godot-version = "4.4"               # instead of the version of project.godot

check-function = "check"            # what your tests call to check a result
names = ["items.gd"]                # the only place to write a name of the game
palette = "theme_colors.gd"         # the script of the colors and spacings
spacings = "SPACINGS"               # its list of allowed spacings
user-root = "SaveData.root()"       # what to write instead of user://
min-font-size = 14

[ignore-in]
"levels/*" = ["function-too-long", "quality"]

[limits]
function-too-long = 100
file-too-long = 1500
too-complex = 20
deep-nesting = 5
too-many-arguments = 8

[banned-words]
bug = "problem"
```

The file is a small part of TOML: one `key = value` on each line, strings in double quotes without `\`, lists that may span lines, and `#` comments. Keys without a section come before the first `[section]`: one written after it is refused, except words that `[banned-words]` may ban, such as `strict`, and the folders `tests` and `names` in `[ignore-in]`. Each key and section is written once.

## Keys

| Key | Meaning |
| --- | --- |
| `strict` | `true` also runs the strict rules, about code that works and could be written better. `--strict` does the same. |
| `enable` | Rules or [families](#families) to run: optional and strict ones. |
| `disable` | Rules or families to turn off. `--disable rule,family` adds to it. |
| `exclude` | Folders read but never judged, `["addons"]` by default. Plain folders, without `*`. |
| `tests` | The files that are tests or tools, `["test_*", "*_test.gd", "test/*", "tests/*", "*/test/*", "*/tests/*"]` by default. A pattern is compared to the file name, or to the whole path from the project folder if it contains a `/`. Rules marked *Not in tests.* skip these files. |
| `godot-version` | A version of Godot 4, such as `"4.3"`, to check for instead of the one in `project.godot`: the oldest one an add-on supports. |
| `check-function` | The function your tests call to check a result, for [the rules about tests](RULES.md#tests). |
| `names` | Scripts whose text constants are the names used by your game, for [copied-name](RULES.md#copied-name). |
| `palette` | The script that holds your UI colors, for [copied-color](RULES.md#copied-color) and [off-scale-spacing](RULES.md#off-scale-spacing). |
| `spacings` | The constant of `palette` that lists the allowed spacings, for [off-scale-spacing](RULES.md#off-scale-spacing). |
| `user-root` | The expression to use instead of `user://`, for [hardcoded-user-path](RULES.md#hardcoded-user-path). |
| `min-font-size` | The smallest font size allowed, in pixels, for [small-font](RULES.md#small-font). |
| `[ignore-in]` | Rules that do not run in some folders, see [below](#ignore-by-folder). |
| `[limits]` | How much the counting rules accept, see [below](#limits). |
| `[banned-words]` | `word = "better word"`, one per line, for [banned-word](RULES.md#banned-word). |

Script paths are written from the folder of `project.godot`, without `res://`. A rule that needs a setting, marked *Needs `key`.* in [RULES.md](RULES.md), reports nothing without it.

## Which rules run

By default, only the rules about code that misbehaves, crashes, does nothing or misleads. *Strict* rules wait for `strict = true`, *optional* rules (*Off by default.* in [RULES.md](RULES.md)) for `enable`. The first line below that names a rule decides:

1. `disable` names the rule: off.
2. `enable` names the rule: on.
3. `disable` names its family: off.
4. `enable` names its family: on, except its optional rules. Ask for those by name.
5. The default, then `strict`.

A default rule is only worth naming in `enable` when its family is disabled, and is refused otherwise. So a rule wins over its family, and `disable = ["naming"]` with `enable = ["class-name"]` keeps that one rule. `--disable` counts as `disable`, so a rule that `enable` names still runs under `--disable` of its family.

## Families

The sections of [RULES.md](RULES.md), usable in `enable`, `disable`, `--disable` and `[ignore-in]`.

| Family | Section of RULES.md |
| --- | --- |
| `naming` | [Naming](RULES.md#naming) |
| `structure` | [Structure](RULES.md#structure) |
| `general` | [Common mistakes](RULES.md#common-mistakes) |
| `conventions` | [Conventions](RULES.md#conventions) |
| `godot` | [Godot](RULES.md#godot) |
| `typing` | [Typing](RULES.md#typing) |
| `quality` | [Quality](RULES.md#quality) |
| `unused` | [Unused code](RULES.md#unused-code) |
| `test-code` | [Tests](RULES.md#tests) |

## Ignore by folder

```toml
[ignore-in]
"levels/*" = ["function-too-long"]
"ui" = ["naming", "small-font"]
```

A key is a folder, or a pattern written like those of `tests`, with `*`. The files still count for the rest of the project. `--show-settings` says how many files each key covers: 0 is a typo. As with `disable`, an ignore comment for a rule that does not run there is not reported as unused. `invalid-ignore`, `unused-ignore` and `read-error` cannot be silenced.

## Limits

Each key is the name of a rule, each value a whole number above zero: the most the rule accepts. The rule must still run, so most need `strict = true`.

| Rule | Default | Counts |
| --- | --- | --- |
| `function-too-long` | 80 | lines of a function, blank ones aside |
| `file-too-long` | 1000 | lines of a file |
| `too-complex` | 15 | cyclomatic complexity of a function |
| `deep-nesting` | 4 | blocks inside one another |
| `too-many-arguments` | 6 | required parameters |

## Coming from gdlint

The rules of `gdlint`, from [gdtoolkit](https://github.com/Scony/godot-gdscript-toolkit) 4.8, and their names here. A `gdlintrc` is not read, and neither are `# gdlint:` comments. Most of these rules are strict in gdrigor: set `strict = true`.

| gdlint | gdrigor |
| --- | --- |
| function-name, class-name, signal-name, enum-name, loop-variable-name, function-argument-name | same name |
| sub-class-name | `inner-class-name` |
| enum-element-name | `enum-member-name` |
| class-variable-name, class-load-variable-name, function-variable-name, function-preload-variable-name | `variable-name` |
| constant-name, load-constant-name | `constant-name` |
| duplicated-load, unnecessary-pass, unused-argument, unused-variable, comparison-with-itself | same name |
| expression-not-assigned | `standalone-expression` |
| no-else-return, no-elif-return | `no-else-return` |
| function-arguments-number (10) | `too-many-arguments` (6, parameters with a default aside) |
| max-file-lines | `file-too-long` |
| max-line-length, trailing-whitespace, mixed-tabs-and-spaces | not here: a formatter does it |
| class-definitions-order, max-returns, max-public-methods | not here: matters of taste |

The naming patterns cannot be changed.
