# Contributing

Thanks for stopping by. This is a personal project, so answers may take a while, and some ideas will be declined to keep it small. For anything bigger than a fix, open an issue first: it may save you an evening.

## Report a false alarm

This is the most useful thing you can do. Open an issue with the shortest GDScript that triggers it, and say why the code is fine.

## Change the code

You need [Rust](https://rustup.rs) 1.96 or later. Nothing else.

```sh
git clone https://github.com/Guiforge/gdrigor
cd gdrigor
cargo test
cargo run --release -- path/to/a/godot/project
```

Then:

1. Read [CODE.md](CODE.md). It is short, and it explains how the program is built and how a rule is written.
2. Write a test that fails, then the smallest change that makes it pass.
3. Run the three checks at the end of CODE.md. CI runs the same ones.
4. Open a pull request about one thing.

AI help is welcome: this project was written with it. You still answer for what you send, so read it and run it first.

By contributing, you agree that your work is released under the [MIT](LICENSE-MIT) and [Apache 2.0](LICENSE-APACHE) licenses.
