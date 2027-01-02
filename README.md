<div align="center">

<img src="logo.png" alt="A stern robot inspector with a monocle" width="160">

<h1>gdrigor</h1>

**A strict, fast linter for GDScript, against AI slop.** It reads your whole Godot project, not one file at a time.

[![CI](https://github.com/Guiforge/gdrigor/actions/workflows/ci.yml/badge.svg)](https://github.com/Guiforge/gdrigor/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/Guiforge/gdrigor?color=d9622b)](https://github.com/Guiforge/gdrigor/releases) ![Godot 4](https://img.shields.io/badge/Godot-4-478cbf?logo=godotengine&logoColor=white) ![License: MIT or Apache 2.0](https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-2f5d8a)

[Against AI slop](#against-ai-slop) · [Install](#install) · [Rules](RULES.md) · [Settings](SETTINGS.md) · [Contribute](CONTRIBUTING.md)

</div>

```console
$ gdrigor
player.gd:4:8: unused-signal: signal never emitted or connected: remove `jumped`
player.gd:11:14: load-in-process: `load` in `_process`, which runs again and again: keep the resource, or `preload` it unless that file loads this one
player.gd:13:5: size-zero: `size()` compared with zero: write `is_empty()`
player.gd:25:6: unused-function: function never called: remove `heal`
```

> [!NOTE]
> A personal project, written with AI. I built it with Claude for my own game, and that is all I promise. If it helps you, take it, fork it, break it.

## What it catches

By default, only what misbehaves, crashes, does nothing or misleads:

| | For example |
| --- | --- |
| **Dead code** | scripts, functions and signals that nothing uses, scenes included |
| **Broken scenes** | a signal connected to a missing method, a `$Path` that no scene has |
| **Godot traps** | a file used before checking that it opened, a node removed but never freed |
| **Slips** | `x == x`, a format string with a missing value, a list changed while looping over it |
| **Empty tests** | tests that never run, or that check nothing |

With `strict = true`, also what works and could be written better: `Array` and `Dictionary` without types, names, long functions, `size() == 0`, code left in comments, the same block of code copied twice.

[All 131 rules](RULES.md), each with a bad and a good example.

## Against AI slop

AI writes GDScript that looks right, runs, and leaves a mess. I know: this linter and my game are written with it. gdrigor does not guess who wrote a line. It looks for what gets left behind, by a machine or by you:

| Left behind | Rules |
| --- | --- |
| Helpers written, then forgotten | [`unused-function`](RULES.md#unused-function), [`unused-script`](RULES.md#unused-script), [`unused-constant`](RULES.md#unused-constant) |
| Names that do not exist | [`missing-node-path`](RULES.md#missing-node-path), [`missing-signal-method`](RULES.md#missing-signal-method), [`missing-res-path`](RULES.md#missing-res-path) |
| Tests that prove nothing | [`test-without-check`](RULES.md#test-without-check), [`always-true-check`](RULES.md#always-true-check), [`test-never-run`](RULES.md#test-never-run) (once [`check-function`](SETTINGS.md#keys) is set) |
| Dictionaries where a type should be | [`untyped-dictionary`](RULES.md#untyped-dictionary) (strict), [`dictionary-as-object`](RULES.md#dictionary-as-object) (optional) |
| Old code kept in comments, functions that never end | [`commented-out-code`](RULES.md#commented-out-code), [`function-too-long`](RULES.md#function-too-long) (strict) |

If an assistant writes your code, use `strict = true`, install the commit hook, and add this to its instructions (`CLAUDE.md`, `AGENTS.md`...):

```text
Run `gdrigor` before you say you are done. Fix the code, not the linter:
no new ignore comment without a real reason, and no change to gdrigor.toml.
```

Godot has the best defense against invented names, and leaves it off. In `project.godot`:

```ini
[debug]

gdscript/warnings/unsafe_method_access=2
gdscript/warnings/unsafe_property_access=2
```

These two make it an error to use a method or a property that the written type does not have. They need typed code: on an old project, expect a lot of errors at first.

gdrigor will not tell you whether the game is fun, or whether the code does what you asked. Read it, and play.

## Install

**As a commit hook**, with [prek](https://github.com/j178/prek) or [pre-commit](https://pre-commit.com). Put this in `.pre-commit-config.yaml`, at the root of your repository:

```yaml
repos:
  - repo: https://github.com/Guiforge/gdrigor
    rev: v0.12.0
    hooks:
      - id: gdrigor
        args: [game]  # the folder of project.godot, if it is not the root
```

Then run `prek install` or `pre-commit install`. The first run compiles gdrigor, which takes a minute or so.

**As a program**, from the [releases](https://github.com/Guiforge/gdrigor/releases). Take the archive of your system, unpack it and put `gdrigor` (`gdrigor.exe`) in a folder of your `PATH`:

| System | The archive ends with |
| --- | --- |
| Windows | `x86_64-pc-windows-msvc.zip` |
| macOS, Apple chip or Intel | `aarch64-apple-darwin.tar.gz`, `x86_64-apple-darwin.tar.gz` |
| Linux, x86 or ARM (glibc 2.35: Ubuntu 22.04, Debian 12 or later) | `x86_64-unknown-linux-gnu.tar.gz`, `aarch64-unknown-linux-gnu.tar.gz` |

The programs are not signed: if macOS refuses one, run `xattr -d com.apple.quarantine gdrigor`.

Or build it with [Rust](https://rustup.rs) 1.96 or later:

```sh
cargo install --locked --git https://github.com/Guiforge/gdrigor --tag v0.12.0
gdrigor path/to/project
```

## Fix the easy ones

```sh
gdrigor --fix
```

It corrects what has only one safe answer, such as a useless ignore or, with `--strict`, `size() == 0` and `a = a + 1`, and reports the rest. [RULES.md](RULES.md) marks the rules it fixes. Commit first, and read the diff.

To know why an alert is there, `gdrigor --explain size-zero` prints its rule.

## Use it on GitHub

`gdrigor --format github` shows each alert on the line of the pull request it is about. Run it from the root of the repository. This is a whole `.github/workflows/gdrigor.yml`:

```yaml
on: [push, pull_request]
jobs:
  gdrigor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: curl -fsSL https://github.com/Guiforge/gdrigor/releases/download/v0.12.0/gdrigor-v0.12.0-x86_64-unknown-linux-gnu.tar.gz | tar xz -C "$RUNNER_TEMP" --strip-components=1
      - run: '"$RUNNER_TEMP/gdrigor" --format github .' # or the folder of project.godot
```

`--format json` is there for your own tools.

## Adopt it on an old project

Start with the default rules, fix what they find, then add `strict = true` to `gdrigor.toml` when you want a style too. `gdrigor --strict` shows what that would report.

Expect a long list of alerts. Silence today's, commit, and only new mistakes show up:

```sh
gdrigor --add-ignores
```

It only writes comments, one for each statement, so a new mistake shows up even next to an old one. Only an alert about a whole script, such as `unused-script`, gets an `ignore-file=`. Remove them little by little, one rule or one file at a time. You can also write your own, always with a reason:

```gdscript
var empty := items.size() == 0 # gdrigor: ignore=size-zero (shown in the tutorial)
```

`ignore-file=` does the same for a whole file. An ignore that no longer hides anything is reported.

## Settings

None are needed. To change something, write a `gdrigor.toml` next to `project.godot`:

```toml
strict = true                  # also typing, naming, style and size, off by default
disable = ["naming"]           # rules or whole families
enable = ["global-random"]     # one of the fourteen optional rules, or a strict one alone

[ignore-in]
"levels/*" = ["function-too-long"]

[limits]
file-too-long = 1500
```

[SETTINGS.md](SETTINGS.md) has them all, and `gdrigor --show-settings` says which rules run, and why.

## Compared with other linters

Facts as of January 2027, read from each project's code and documentation. Something wrong or outdated? [Open an issue](https://github.com/Guiforge/gdrigor/issues/new).

| Tool | Lint rules | Reads | Fixes and formats | In the editor | CI output | Silence in a comment |
| --- | --- | --- | --- | --- | --- | --- |
| **gdrigor** (Rust)<br>new, v0.12.0, Jan 2027 | 131 | the whole project, scenes and `project.godot` included | fixes a few rules, no formatter | no | text, JSON, GitHub | yes, and `--add-ignores` writes them for an old project |
| [**gdtoolkit**](https://github.com/Scony/godot-gdscript-toolkit): `gdlint` (Python)<br>1,655 ★, 4.8.0, Dec 2026 | 30 | one file at a time | formatter (`gdformat`), no lint fixes | third-party plugins | text, GitLab | yes |
| [**GDScript-formatter**](https://github.com/GDQuest/GDScript-formatter) by GDQuest (Rust)<br>514 ★, 0.28.0, Oct 2026 | 17 | one file at a time | formatter, no lint fixes | Godot add-on with lint on save | text | yes |
| [**gdstyle**](https://github.com/atelico/gdstyle) (Rust)<br>95 ★, 0.8.1, Dec 2026 | 58 | one file at a time, scenes too when it renames | many fixes, and a formatter | Godot add-on, lint, fix and format | text, JSON | yes |
| [**godot-gdscript-linter**](https://github.com/graydwarf/godot-gdscript-linter) (GDScript)<br>67 ★, 3.3.0, Jul 2026 | 25 | one file at a time, plus inheritance of sealed classes | neither | Godot dock, click to jump | text, JSON, HTML, GitHub | yes |
| [**gdstrict**](https://github.com/mrf/gdstrict) (Rust)<br>1 ★, v0.1.1, Sep 2026 | 21, plus Godot's warnings | one file at a time; types checked by Godot | formatter, no lint fixes | format on save in VS Code | text | no |
| [**Godot's own warnings**](https://docs.godotengine.org/en/stable/tutorials/scripting/gdscript/warning_system.html) (built in)<br>Godot 4.8, Dec 2026 | 51 warning codes | each script, with real types | neither | built in, as you type | editor and console | yes, `@warning_ignore` |

More rules does not mean better: they check different things, and some are matters of taste.

Pick another when you want a formatter (gdtoolkit, GDScript-formatter, gdstyle), alerts inside the Godot editor (gdstyle, GDScript-formatter, godot-gdscript-linter) or real type checking (Godot, or gdstrict to enforce it in CI). For something older and used by many more people, take gdtoolkit. All of these are MIT licensed, and several work happily next to gdrigor.

## Good to know

- **Fast.** My game, 536 scripts and 200,000 lines, takes under half a second on a laptop (Ryzen 7 7840U). There is no cache: every run reads everything.
- **Careful.** There is no type inference: rules read what is written. When a name could mean two things, they stay quiet.
- **Not always right.** In a blind count, a new AI judge read 165 alerts of the default rules on twenty public projects never used before, at most ten per project, before the last fixes: 62% useful (mostly dead code), 27% a matter of taste, 11.5% wrong. Of 98 strict alerts: 91% a matter of taste, 9% wrong. [Report a false alarm](https://github.com/Guiforge/gdrigor/issues/new?template=false_alarm.yml): each one becomes a test.
- **Only a linter.** To format your code, use [GDScript-formatter](https://github.com/GDQuest/GDScript-formatter). To check types, trust Godot.
- **Exit codes.** 0: all is well. 1: it found something. 2: it could not do its job.

## Roadmap

Fewer false alarms first. The [roadmap](ROADMAP.md) says what comes next, and what will not.

## How it is built

Small on purpose: Rust, and one direct dependency.

```text
src/
├── main.rs          command line, files, threads, output
├── project.rs       what every script declares and uses
├── scene.rs         what the rules need from each scene
├── index.rs         one walk over each script, shared by all rules
├── context.rs       what a rule receives
├── settings.rs      gdrigor.toml
├── show_settings.rs --show-settings
├── suppression.rs   the ignore comments
├── fix.rs           --fix
├── explain.rs       --explain
├── output.rs        --format
└── rules/           the rules, grouped by family, with their tests
    ├── unused/      code that nothing uses
    ├── godot/       traps of the engine
    ├── typing/      loose types
    ├── general/     slips and clutter
    └── ...          naming, structure, quality, conventions, test_code
```

It reads all the scripts first, then runs the rules knowing the whole project. To add a rule, start with [CODE.md](CODE.md).

## Thanks

**It stands on**
- [gdsyntax](https://github.com/q-rault/gdsyntax), which parses GDScript, built on [rowan](https://github.com/rust-analyzer/rowan) from rust-analyzer.

**It learned from**
- [Ruff](https://github.com/astral-sh/ruff), the model: one fast program, a way to adopt it on old code, and alerts for useless ignores.
- [GDScript-formatter](https://github.com/GDQuest/GDScript-formatter) by GDQuest, whose linter inspired the first sixteen rules.
- [gdtoolkit](https://github.com/Scony/godot-gdscript-toolkit) by Scony, older and used by many more people, whose rules and issues show what people need.
- [gdstrict](https://github.com/mrf/gdstrict) and [godot-gdscript-linter](https://github.com/graydwarf/godot-gdscript-linter), two other linters for GDScript, worth a look too.
- [Biome](https://github.com/biomejs/biome) and [Oxc](https://github.com/oxc-project/oxc), references for fast linters in Rust.
