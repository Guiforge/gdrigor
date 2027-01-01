<img src="logo.png" alt="" width="128" align="right">

# gdrigor

[![CI](https://github.com/Guiforge/gdrigor/actions/workflows/ci.yml/badge.svg)](https://github.com/Guiforge/gdrigor/actions/workflows/ci.yml)

A strict, fast linter for GDScript (Godot 4), written in Rust. It reads your whole project at once, so it also finds what no single file can show: dead scripts, signals nobody listens to, functions nothing calls.

```text
$ gdrigor
level.gd:1:1: unused-script: nothing refers to this script (path, `class_name`, uid): remove it and its `.uid`
player.gd:8:8: unused-signal: signal never emitted or connected: remove `jumped`
shop.gd:12:20: untyped-dictionary: untyped `Dictionary`: write `Dictionary[K, T]` for a table, a small class for an object
```

> **A personal project, written with AI.** I built it with Claude for my own game. It does the job for me, and that is all I promise. If it helps you, take it, fork it, break it.

## Use it

With [prek](https://github.com/j178/prek) or [pre-commit](https://pre-commit.com), in `.pre-commit-config.yaml`:

```yaml
- repo: https://github.com/Guiforge/gdrigor
  rev: v0.1.0
  hooks:
    - id: gdrigor
      args: [game]  # the folder of project.godot, if it is not the root
```

On its own, with [Rust](https://rustup.rs) 1.96 or later:

```sh
cargo install --locked --git https://github.com/Guiforge/gdrigor --tag v0.1.0
gdrigor path/to/project
```

Or take a program for Linux, Windows or macOS from the [releases](https://github.com/Guiforge/gdrigor/releases).

It exits with 0 when all is well, 1 when it found something, 2 when it could not do its job. To skip a rule for one run: `gdrigor --disable size-zero,in-keys`.

## Start on an old project

There will be hundreds of alerts. Silence them all, commit, and from then on only new mistakes show up:

```sh
gdrigor --add-ignores
```

It writes comments and nothing else. Clean up later, one rule or one file at a time. You can write them by hand too, and the reason is mandatory:

```gdscript
var a := items.size() == 0 # gdrigor: ignore=size-zero (shown in the tutorial)
# gdrigor: ignore-file=untyped-array,untyped-dictionary (third-party format)
```

An ignore that no longer hides anything is reported. A rule ignored for a whole file also lets new mistakes of that kind through.

## Rules

[All 112 rules, with examples](RULES.md). They cover Godot traps, typing, dead code, clarity and tests. Four are a matter of taste and off by default. Ten stay quiet until you give them a setting.

Settings are optional. They go in `gdrigor.toml`, next to `project.godot`. The most useful ones are below, the others are in [RULES.md](RULES.md#conventions).

```toml
disable = ["repeated-string"]
enable = ["global-random"]        # off by default
exclude = ["addons"]              # read, but never judged
tests = ["test_*", "*_test.gd"]   # some rules skip these files

[banned-words]                    # words the player must not see, and what to write instead
bug = "problem"
```

It does not format code, and it does not check types: [GDScript-formatter](https://github.com/GDQuest/GDScript-formatter) and Godot already do that well.

## How it works

1. Each thread parses its share of the scripts and notes what they declare and mention.
2. Those notes are joined into one picture of the project, scenes included.
3. Each thread runs the rules on its own scripts, with that picture at hand.

There is no type inference: rules read what is written. When a name could mean two things, they stay quiet.

## Speed

My game, 523 scripts and 192,000 lines, takes about 0.3 s with every rule, on a laptop (Ryzen 7 7840U, 8 cores). [Gut](https://github.com/bitwes/Gut), 190 scripts, takes less than 0.1 s. There is no cache: every run reads everything.

## Thanks

To [gdsyntax](https://crates.io/crates/gdsyntax), the parser under all this, and to [GDQuest](https://github.com/GDQuest/GDScript-formatter), whose linter gave the first sixteen rules. Also worth a look: [gdstrict](https://github.com/mrf/gdstrict), a formatter and linter that asks Godot itself to check types.

False alarm? Want to help? See [CONTRIBUTING.md](CONTRIBUTING.md). Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer.
