# How we write gdrigor

For humans and AI agents alike. Short on purpose: read all of it once.

## Principles

1. **Right, then simple, then fast.** A false alarm costs more trust than a missed bug. When a rule is in doubt, it stays quiet.
2. **The least code that works.** No trait with one implementation, no option nobody asked for, no "for later". Two short copies beat a clever generic.
3. **One dependency.** [`gdsyntax`](https://crates.io/crates/gdsyntax) parses GDScript. Anything else needs a very good reason.
4. **Everything in English**: names, comments, messages, docs.

## The shape of the program

| File | Job |
| --- | --- |
| `main.rs` | command line, reading files, threads, output |
| `settings.rs` | `gdrigor.toml`, described in `SETTINGS.md` |
| `show_settings.rs` | `--show-settings` |
| `index.rs` | one walk over a syntax tree, so that no rule has to walk it again |
| `project.rs` | what every script declares and mentions |
| `scene.rs` | what the rules need from each scene, and node paths across scenes |
| `context.rs` | what a rule receives, and helpers shared by rules |
| `suppression.rs` | `# gdrigor: ignore=` comments |
| `add_ignores.rs` | `--add-ignores` |
| `fix.rs` | `--fix` |
| `explain.rs` | `--explain`, from `RULES.md` |
| `output.rs` | `--format`: text, GitHub annotations, JSON |
| `testing.rs` | helpers for the tests of rules |
| `rules/<family>/` | the rules |

Each thread parses its files and keeps the trees, because a tree cannot change thread. The plain data about each script goes to the main thread and comes back as one shared `Project`. Then each thread runs the rules on its own trees.

## Writing a rule

One rule, one file, named after the rule: `size-zero` lives in `rules/general/size_zero.rs`. Rules that share the same walk share a file, like `quality/functions.rs`. The `RULES` of the family's `mod.rs` lists it, and `report(findings, node, message)` records a problem.

- **Name it after the problem**, in kebab-case: `unused-signal`, not `check-signals`.
- **The message says what is wrong, then what to do**, in one line: `` nested `if`: join the conditions with `and` ``. Backticks around code. No capital, no final dot.
- **The file starts with a `//!` line** that says why the pattern hurts.
- **Test both sides**: one test named `reports`, one named `stays_quiet`. Every false alarm you fix becomes a line in `stays_quiet`. A long sample goes in a `.gd` file next to the rule, with `# reported` on each line to report, for `testing::assert_marked`.
- **Register it** in the `mod.rs` of its family: a `mod` line, and a line in `RULES`. Without them, the file is not even compiled.
- **Fix it only if nothing can change**: `report_fix` instead of `report`. The code must behave the same, whatever the types turn out to be. In doubt, no fix. Add a case to the tests of `fix.rs`, and *Fixed by `--fix`* to `RULES.md`.
- **Document it in `RULES.md`**: a line in the summary, and a section with a `# Bad` and a `# Good` example. A test plays these examples, so they cannot lie. Update the number of rules in `README.md`.
- **Run it on a real project and read every result.** If fewer than half are useful, tighten the rule or drop it.
- A matter of taste goes in `OPT_IN`. A rule that needs to know the project reads `Settings`, and stays quiet without it.

## Rust

- No `unwrap`, `expect`, `panic!`, or indexing outside tests. Clippy refuses them. Return early with `let ... else` or `?`.
- Lints are `warn` in `Cargo.toml`, so that a newer Rust cannot break `cargo install`; `-D warnings` refuses them.
- `#[expect(lint, reason = "...")]`, never `#[allow]`. Delete dead code, do not silence it.
- As private as possible: private, else `pub(super)`, else `pub`.
- Borrow rather than clone. Allocate only when something must outlive the tree.
- Short functions, plain names, no abbreviation except `cx` for the `Context`.
- Imports at the top of the file. Inside a function, only the variants of one enum, for a `match`.

## Comments

Say **why**, never what. An invariant, a Godot quirk, a surprising choice: yes. A paraphrase of the next line: no. When a rule skips a case, show the GDScript that explains it: `` // `c.name` does not keep the node alive. ``

A known limit is written `// shortcut: <the limit>, <when to do better>`.

## Speed

- Ask the index first. `cx.calls(&["connect"])` and `cx.writes("RegEx")` cost nothing when the file never uses the word; `cx.nodes::<T>(kind)` visits every node of a kind.
- Measure before and after, with `--release`, on a big project, several runs. Keep the change only if the numbers say so.
- Do not trade clear code for a gain nobody can feel.

## Before you push

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

CI runs the same on Linux, Windows and macOS.

Commit titles are short and imperative: `Fix false alarm of size-zero on custom classes`. A change users can see gets a line in `CHANGELOG.md`, written for them.

After touching a fix, `cargo test godot_prints -- --ignored` runs `src/fix_godot.gd` in the `godot` of the PATH, before and after `--fix`, and compares what it prints.

`cargo test` damages a few hundred small projects. For a long pass: `FUZZ_CASES=100000 FUZZ_FROM=0 cargo test --release fuzz -- --nocapture`.

## Before a release

After a new Godot 4, `tests/engine_data.sh` rewrites what the rules know of the engine (`GODOT=` picks the program). Read the diff.

`tests/corpus.sh OLD NEW` runs the last release and the new program on the same public games, without and with `--strict`, and shows the alerts that appear and disappear. Read every one of them. It also fails if a second `--fix` changes something.

By hand, if you have them installed, to find what no test would notice: `cargo mutants` (changes the code, the tests should fail) and `cargo llvm-cov` (lines no test runs).

The tag `vX.Y.Z` is refused unless `Cargo.toml`, `CHANGELOG.md` and `README.md` all say that version. GitHub stops the monthly run after 60 days without a commit: start it again from the Actions tab.
