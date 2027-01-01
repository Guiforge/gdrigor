//! Damages small projects at random, then checks that nothing panics or hangs, and that `--fix`
//! and `--add-ignores` never break a file. A case depends only on its number:
//!
//! `FUZZ_CASES=100000 FUZZ_FROM=0 cargo test --release fuzz -- --nocapture`

#![expect(
    clippy::print_stderr,
    clippy::print_stdout,
    reason = "says which case failed, and where to go on"
)]

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use std::{env, fs, thread};

use crate::rules::{self, Rule};
use crate::settings::Settings;
use crate::testing::SETTINGS;
use crate::{Sources, add_ignores, fix, run};

/// Cases of a plain `cargo test`: a couple of seconds.
const CASES: u64 = 150;
/// A case that takes longer hangs.
const PATIENCE: Duration = Duration::from_secs(20);

const RULES_MD: &str = include_str!("../RULES.md");

/// What `--fix` rewrites, where it is easy to get wrong.
const FIXABLE: &str = "extends Node\n\nvar d := {}\n\nfunc f(l: Array, n: int, a: bool, b: bool) -> bool:\n\
    \tfor i in range(0, n):\n\t\tn = n + 1\n\tif l.size() == 0:\n\t\tprint(\"é\", k in d.keys())\n\
    \tvar x = true if a == b else false\n\tvar y = (\n\t\tnot l.size() > 0\n\t\tand (a.b).size() >= 1\n\t)\n\
    \tg(func(): return l.size() != 0, x if y else false)\n\
    \t# gdrigor: ignore=size-zero,in-keys (r)\n\tprint(l); print(0 < l.size())\n\
    \tif n > 0:\n\t\treturn false\n\telse:\n\t\treturn true\n";

const SCENE: &str = "[gd_scene load_steps=3 format=3 uid=\"uid://s\"]\n\n\
    [ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\n\
    [ext_resource type=\"PackedScene\" uid=\"uid://s\" path=\"res://a.tscn\" id=\"2\"]\n\
    [sub_resource type=\"GDScript\" id=\"3\"]\nscript/source = \"extends Node\nfunc _on_x():\n\tpass\n\"\n\n\
    [node name=\"R\" type=\"Node\"]\nscript = ExtResource(\"1\")\n\n\
    [node name=\"A\" parent=\".\" instance=ExtResource(\"2\")]\nunique_name_in_owner = true\n\n\
    [node name=\"B\" parent=\"A\"]\nscript = SubResource(\"3\")\nmetadata/x = {\n\"é\": [1, 2]\n}\n\n\
    [connection signal=\"ready\" from=\".\" to=\"A/B\" method=\"_on_ready\"]\n\
    [connection signal=\"ready\" from=\"A\" to=\".\" method=\"_on_x\"]\n";

const PROJECT: &str = "[application]\nrun/main_scene=\"res://a.tscn\"\n\n[autoload]\n\
    A=\"*res://a.gd\"\n\n[input]\njump={\n\"events\": []\n}\n";

#[rustfmt::skip]
const JUNK: &[&[u8]] = &[
    b"\0", b"\xff", "é".as_bytes(), "🎲".as_bytes(), "\u{feff}".as_bytes(), "\u{2028}".as_bytes(),
    b"\r", b"\r\n", b"\n", b"\t", b"    ", b" ", b"\x0c", b"\"", b"'", b"\"\"\"", b"(", b")",
    b"[", b"]", b"{", b"}", b":", b";", b",", b".", b"..", b"\\", b"\\\n", b"#", b"##", b"@", b"$",
    b"%", b"&", b"^", b"=", b"==", b"->", b"not ", b"-", b"func ", b"if ", b"else:\n",
    b"elif a:\n", b"for ", b"in ", b"var ", b"class C:\n", b"match x:\n", b"await ", b"return ",
    b"\t\treturn true\n", b".size() == 0", b".keys()", b"range(0, ",
];

/// Added where they keep the code valid, often enough.
const COMMENTS: &[&str] = &[
    "# é 🎲",
    "## doc",
    "# gdrigor: ignore=size-zero (r)",
    "# gdrigor: ignore=in-keys,unused-argument (r)",
    "# gdrigor: ignore-file=needless-bool (r)",
    "# gdrigor: ignore=unknown",
    "# fmt: off",
    "# gdlint: ignore=x",
    "#region a",
    "@warning_ignore(\"unused_variable\")",
];

/// xorshift64*: the same numbers on every system.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        // Never zero, and close seeds must not give close numbers.
        Self((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let value = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33;
        usize::try_from(value).unwrap() % n.max(1)
    }

    fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.below(list.len())]
    }
}

/// The `GDScript` examples of `RULES.md`.
fn samples() -> Vec<&'static str> {
    let mut samples: Vec<_> = RULES_MD
        .split("```gdscript\n")
        .skip(1)
        .filter_map(|block| block.split("```").next())
        .collect();
    assert!(samples.len() > 100);
    // As often as a fifth of the examples.
    samples.extend(std::iter::repeat_n(FIXABLE, samples.len() / 5));
    samples
}

fn lines(text: &[u8]) -> Vec<Vec<u8>> {
    text.split_inclusive(|b| *b == b'\n')
        .map(<[u8]>::to_vec)
        .collect()
}

/// A change that often keeps the code valid.
fn nudge(random: &mut Random, text: &mut Vec<u8>, samples: &[&str]) {
    let mut lines = lines(text);
    let at = random.below(lines.len());
    let Some(line) = lines.get(at).cloned() else {
        return;
    };
    let indent: Vec<u8> = line
        .iter()
        .copied()
        .take_while(|b| *b == b'\t' || *b == b' ')
        .collect();
    let end = line.len() - usize::from(line.ends_with(b"\n"));
    match random.below(9) {
        0 => {
            let comment = format!(" {}", random.pick(COMMENTS));
            lines[at].splice(end..end, comment.into_bytes());
        }
        1 => {
            let comment = [&indent, random.pick(COMMENTS).as_bytes(), b"\n"].concat();
            lines.insert(at, comment);
        }
        // A line of another sample, at the same depth.
        2 => {
            let other = random.pick(samples);
            let other: Vec<_> = other.lines().collect();
            let code = random.pick(&other).trim_start();
            lines.insert(at, [&indent, code.as_bytes(), b"\n"].concat());
        }
        3 => lines.push([b"\n", random.pick(samples).as_bytes()].concat()),
        // A break after an opening bracket, or around an operator inside brackets.
        4 => {
            if let Some(open) = line.iter().position(|b| b"([{".contains(b)) {
                lines[at].insert(open + 1, b'\n');
            }
        }
        // Parentheses around the rest of the line.
        5 => {
            if let Some(space) = line.iter().position(|b| *b == b'=') {
                let from = (space + 2).min(end);
                lines[at].insert(end, b')');
                lines[at].insert(from, b'(');
            }
        }
        6 => {
            lines.remove(at);
        }
        7 => {
            lines.insert(at, line);
        }
        // Two statements on one line.
        _ => {
            if at + 1 < lines.len() {
                let next = lines.remove(at + 1);
                let code = next.trim_ascii_start();
                lines[at].truncate(end);
                lines[at].extend_from_slice(b"; ");
                lines[at].extend_from_slice(code);
            }
        }
    }
    *text = lines.concat();
}

/// A change that most likely breaks something.
fn damage(random: &mut Random, text: &mut Vec<u8>) {
    let len = text.len();
    let at = random.below(len + 1);
    let to = (at + 1 + random.below(40)).min(len);
    match random.below(10) {
        0 => text.truncate(at),
        1 => {
            text.drain(at..to.max(at));
        }
        2 => {
            let copy = text[at..to.max(at)].to_vec();
            text.splice(at..at, copy);
        }
        3 => {
            let mut lines = lines(text);
            let (a, b) = (random.below(lines.len()), random.below(lines.len()));
            if !lines.is_empty() {
                lines.swap(a, b);
            }
            *text = lines.concat();
        }
        4 => {
            let junk = random.pick(JUNK);
            text.splice(at..at, junk.iter().copied());
        }
        // A lost bracket or quote.
        5 => {
            if let Some(found) = text[at..].iter().position(|b| b"()[]{}\"':".contains(b)) {
                text.remove(at + found);
            }
        }
        6 => {
            let mut lines = lines(text);
            let line = random.below(lines.len());
            if let Some(line) = lines.get_mut(line) {
                let code = line.trim_ascii_start().to_vec();
                let blank: &[u8] = random.pick(&[&b"\t"[..], b" ", b"    ", b""]);
                *line = [blank.repeat(random.below(9)), code].concat();
            }
            *text = lines.concat();
        }
        7 => *text = lines(text).join(&b'\r'),
        // Deep nesting.
        8 => {
            let open: &[u8] = random.pick(&[
                &b"("[..],
                b"[",
                b"{",
                b"not ",
                b"-",
                b"a.",
                b"a if b else ",
                b"func(): ",
                b"\t",
            ]);
            // Beyond what gdsyntax follows.
            let many = 1 << random.below(10);
            text.splice(at..at, open.repeat(many));
        }
        _ => {
            if let Some(byte) = text.get_mut(at) {
                *byte = u8::try_from(random.below(256)).unwrap();
            }
        }
    }
    text.truncate(100_000);
}

fn file(random: &mut Random, start: &str, samples: &[&str]) -> Vec<u8> {
    let mut text = start.as_bytes().to_vec();
    if random.below(5) == 0 {
        text = String::from_utf8_lossy(&text)
            .replace('\n', "\r\n")
            .into_bytes();
    }
    if random.below(10) == 0 {
        text.splice(0..0, "\u{feff}".bytes());
    }
    for _ in 0..random.below(8) {
        let before = text.clone();
        nudge(random, &mut text, samples);
        // A valid file stays valid, for `--fix` to have something to do.
        if is_valid(&before) && !is_valid(&text) {
            text = before;
        }
    }
    // Half of the files stay that way.
    if random.below(2) == 0 {
        for _ in 0..=random.below(4) {
            damage(random, &mut text);
        }
    }
    text
}

fn is_valid(bytes: &[u8]) -> bool {
    !gdsyntax::parse_bytes(bytes).has_errors()
}

type Files = [(&'static str, Vec<u8>); 4];

fn case(number: u64, samples: &[&str]) -> Files {
    let random = &mut Random::new(number);
    let first = random.pick(samples);
    let second = random.pick(samples);
    let first = file(random, first, samples);
    // Mostly valid, or `--fix` would refuse the whole project.
    let second = if random.below(8) == 0 {
        file(random, second, samples)
    } else {
        second.as_bytes().to_vec()
    };
    let mut scene = SCENE.as_bytes().to_vec();
    let mut project = PROJECT.as_bytes().to_vec();
    for text in [&mut scene, &mut project] {
        for _ in 0..random.below(4) {
            damage(random, text);
        }
    }
    let mut settings = SETTINGS.as_bytes().to_vec();
    damage(random, &mut settings);
    let _ = Settings::read(&String::from_utf8_lossy(&settings));
    [
        ("a.gd", first),
        ("b.gd", second),
        ("a.tscn", scene),
        ("project.godot", project),
    ]
}

fn write(root: &Path, files: &Files) {
    for (name, text) in files {
        fs::write(root.join(name), text).unwrap();
    }
}

fn read(root: &Path) -> Vec<Vec<u8>> {
    ["a.gd", "b.gd"]
        .iter()
        .map(|name| fs::read(root.join(name)).unwrap())
        .collect()
}

/// One `--fix` or `--add-ignores` run. Returns how many fixes, and the refusals.
fn rewrite(root: &Path, active: &[&'static Rule], is_fix: bool) -> (usize, Vec<String>) {
    let settings = Settings::read(SETTINGS).unwrap();
    let mut sources = Sources::read(root, settings);
    let mut report = run(root, &sources, active);
    if is_fix {
        fix::fix(root, &mut sources, active, &mut report)
    } else {
        let refusals = add_ignores::add_ignores(root, &mut sources, active, &mut report);
        (0, refusals)
    }
}

fn check(root: &Path, files: &Files, active: &[&'static Rule]) {
    let before = [files[0].1.clone(), files[1].1.clone()];
    let readable = before.iter().all(|text| is_valid(text));
    for is_fix in [true, false] {
        write(root, files);
        let (_, refusals) = rewrite(root, active, is_fix);
        let after = read(root);
        if !readable {
            assert_eq!(after, before, "wrote in a project it cannot read");
            continue;
        }
        for (old, new) in before.iter().zip(&after) {
            assert!(
                is_valid(new),
                "broke a file: {:?}",
                String::from_utf8_lossy(new)
            );
            assert!(is_fix || old == new || new.len() > old.len());
        }
        for refusal in &refusals {
            // A link or a lock cannot happen here: anything else is a bug.
            assert!(!refusal.contains("gdrigor bug"), "{refusal}");
            assert!(!refusal.contains("would change the code"), "{refusal}");
        }
        let (again, _) = rewrite(root, active, is_fix);
        assert_eq!(read(root), after, "a second run changes the file");
        assert_eq!(again, 0);
    }
}

#[test]
fn damaged_projects() {
    let number =
        |name: &str, default| env::var(name).map_or(default, |v| v.parse().expect("a number"));
    let (from, cases) = (number("FUZZ_FROM", 0), number("FUZZ_CASES", CASES));
    // `FUZZ_SECONDS` stops a long pass early, and the last line says where to go on.
    let seconds = Duration::from_secs(number("FUZZ_SECONDS", u64::MAX / 2));
    let root = env::temp_dir().join(format!("gdrigor-fuzz-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let samples = samples();
    let active: Vec<_> = rules::all().collect();
    let started = std::time::Instant::now();

    let (alive, watched) = mpsc::channel::<u64>();
    let folder: PathBuf = root.clone();
    thread::spawn(move || {
        let mut number = from;
        loop {
            match watched.recv_timeout(PATIENCE) {
                Ok(next) => number = next,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    eprintln!("case {number} hangs, its files are in {}", folder.display());
                    std::process::abort();
                }
            }
        }
    });

    let mut done = from;
    while done < from + cases && started.elapsed() < seconds {
        alive.send(done).unwrap();
        let files = case(done, &samples);
        let result = std::panic::catch_unwind(|| check(&root, &files, &active));
        if let Err(panic) = result {
            // The files as they were before the run.
            write(&root, &files);
            eprintln!("case {done} fails, its files are in {}", root.display());
            std::panic::resume_unwind(panic);
        }
        done += 1;
    }
    println!("{} cases, next is {done}", done - from);
    fs::remove_dir_all(&root).unwrap();
}

/// A stack overflow would kill the program: too deep must be a read error, or nothing at all.
#[test]
fn extreme_depth() {
    crate::with_deep_stack(check_extreme_depth);
}

fn check_extreme_depth() {
    // Far beyond any stack; `FUZZ_LEVELS=100000` for a longer try.
    let levels = env::var("FUZZ_LEVELS").map_or(1_000, |v| v.parse().expect("a number"));
    let active: Vec<_> = rules::all().collect();
    let repeat = |unit: &str| unit.repeat(levels);
    // Each line one tab deeper than the one before.
    let indented = |line: &str| {
        (1..2_000)
            .map(|depth| format!("{}{line}\n", "\t".repeat(depth)))
            .collect::<String>()
    };
    let mut scripts: Vec<String> = [
        "(",
        "[",
        "{",
        "not ",
        "-",
        "~",
        "await ",
        "func(): ",
        "a if b else ",
        "a + ",
        "a.",
        "a(",
        "a = ",
        "Array[",
        "$a/",
        "if a: ",
        "else: ",
        "x as ",
    ]
    .iter()
    .map(|unit| format!("func f():\n\tvar v = {}\n", repeat(unit)))
    .collect();
    scripts.extend(
        [
            "a.b",
            "a()",
            "[0]",
            " + a",
            " and a",
            " if b else a",
            " as int",
        ]
        .iter()
        .map(|unit| format!("func f():\n\tvar v = a{}\n", repeat(unit))),
    );
    scripts.push(format!(
        "func f(a):\n\tif a:\n\t\tpass\n{}",
        repeat("\telif a:\n\t\tpass\n")
    ));
    scripts.push(format!("func f(a):\n{}", indented("if a:")));
    scripts.push(format!("func f(a):\n{}", indented("match a:")));
    scripts.push(
        indented("class A:")
            .replace("\n\t", "\n")
            .trim_start()
            .to_string(),
    );
    scripts.push(format!("var v = {}1{}\n", repeat("["), repeat("]")));

    let scene = format!(
        "[gd_scene format=3]\n[node name=\"R\" type=\"Node\"]\nmetadata/x = {}\n",
        repeat("[")
    );
    let root = env::temp_dir().join(format!("gdrigor-deep-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    for script in &scripts {
        let files = [
            ("a.gd", script.clone().into_bytes()),
            ("b.gd", Vec::new()),
            ("a.tscn", scene.clone().into_bytes()),
            ("project.godot", PROJECT.as_bytes().to_vec()),
        ];
        check(&root, &files, &active);
    }
    fs::remove_dir_all(&root).unwrap();
}
