<div align="center">

<img src="logo.png" alt="A stern robot inspector with a monocle" width="160">

<h1>gdrigor</h1>

**A strict, fast linter for GDScript.** It reads your whole Godot project, not one file at a time.

[![CI](https://github.com/Guiforge/gdrigor/actions/workflows/ci.yml/badge.svg)](https://github.com/Guiforge/gdrigor/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/Guiforge/gdrigor?color=d9622b)](https://github.com/Guiforge/gdrigor/releases) ![Godot 4](https://img.shields.io/badge/Godot-4-478cbf?logo=godotengine&logoColor=white) ![License: MIT or Apache 2.0](https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-2f5d8a)

[Install](#install) · [Rules](RULES.md) · [Settings](#settings) · [Contribute](CONTRIBUTING.md)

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

| | For example |
| --- | --- |
| **Dead code** | scripts, functions and signals that nothing uses, scenes included |
| **Godot traps** | a file used before checking that it opened, a node removed but never freed |
| **Loose types** | `Array` and `Dictionary` without types, dictionaries used as objects |
| **Slips** | `x == x`, a format string with a missing value, a list changed while looping over it |
| **Clutter** | `size() == 0`, nested `if`s, code left in comments |
| **Empty tests** | tests that never run, or that check nothing |

[All 112 rules](RULES.md), each with a bad and a good example.

## Install

**As a commit hook**, with [prek](https://github.com/j178/prek) or [pre-commit](https://pre-commit.com). Put this in `.pre-commit-config.yaml`, at the root of your repository:

```yaml
repos:
  - repo: https://github.com/Guiforge/gdrigor
    rev: v0.1.0
    hooks:
      - id: gdrigor
        args: [game]  # the folder of project.godot, if it is not the root
```

Then run `prek install` or `pre-commit install`. The first run compiles gdrigor, which takes a minute or so.

**As a program**, from the [releases](https://github.com/Guiforge/gdrigor/releases) (Linux, Windows, macOS), or with [Rust](https://rustup.rs) 1.96 or later:

```sh
cargo install --locked --git https://github.com/Guiforge/gdrigor --tag v0.1.0
gdrigor path/to/project
```

## Fix the easy ones

```sh
gdrigor --fix
```

It corrects what has only one safe answer, such as `size() == 0`, `a = a + 1` or a useless ignore, and reports the rest. [RULES.md](RULES.md) marks the rules it fixes. Commit first, and read the diff.

To know why an alert is there, `gdrigor --explain size-zero` prints its rule.

## Use it on GitHub

`gdrigor --format github` shows each alert on the line of the pull request it is about. Run it from the root of the repository. `--format json` is there for your own tools.

## Adopt it on an old project

Expect a long list of alerts. Silence today's, commit, and only new mistakes show up:

```sh
gdrigor --add-ignores
```

It only writes comments. Remove them little by little, one rule or one file at a time. You can also write your own, always with a reason:

```gdscript
var empty := items.size() == 0 # gdrigor: ignore=size-zero (shown in the tutorial)
```

`ignore-file=` does the same for a whole file. An ignore that no longer hides anything is reported.

## Settings

None are needed. To change something, write a `gdrigor.toml` next to `project.godot`:

```toml
disable = ["nested-ternary"]
enable = ["global-random"]  # one of the nine rules that are off by default
exclude = ["addons"]        # read, but never judged
```

Ten rules wait for a setting of their own, such as your palette or your banned words: see [RULES.md](RULES.md#conventions).

## Good to know

- **Fast.** My game, 523 scripts and 192,000 lines, takes about 0.3 s on a laptop (Ryzen 7 7840U). There is no cache: every run reads everything.
- **Careful.** There is no type inference: rules read what is written. When a name could mean two things, they stay quiet.
- **Not always right.** Before the first release, I had AI reviewers judge 184 random alerts on eleven public projects it had never seen: about 80% useful, 15% a matter of taste, 5% wrong. An earlier round on other projects was worse, with 21% wrong, so yours may differ. [Report a false alarm](https://github.com/Guiforge/gdrigor/issues/new?template=false_alarm.yml): each one becomes a test.
- **Only a linter.** To format your code, use [GDScript-formatter](https://github.com/GDQuest/GDScript-formatter). To check types, trust Godot.
- **Exit codes.** 0: all is well. 1: it found something. 2: it could not do its job.

## Roadmap

1. Fewer false alarms, before anything else.
2. Then knowing Godot's own types: nodes, methods, signals.
3. Then nodes or objects that may be gone after an `await`.
4. Later, and only if people ask: editor support.

Not planned: a formatter, a cache.

## How it is built

Small on purpose: Rust, and one direct dependency.

```text
src/
├── main.rs          command line, files, threads, output
├── project.rs       what every script declares and uses
├── index.rs         one walk over each script, shared by all rules
├── context.rs       what a rule receives
├── settings.rs      gdrigor.toml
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
- [gdstrict](https://github.com/mrf/gdstrict) and [godot-gdscript-linter](https://github.com/graydwarf/godot-gdscript-linter), two other linters for GDScript, worth a look too.
- [Biome](https://github.com/biomejs/biome) and [Oxc](https://github.com/oxc-project/oxc), references for fast linters in Rust.
