//! `gdrigor.toml`, next to `project.godot`: what the linter cannot guess about a project.

use std::collections::HashSet;

use crate::rules;
use crate::rules::general::too_many_arguments;
use crate::rules::quality::{file_too_long, functions};

pub const FILE_NAME: &str = "gdrigor.toml";

/// Every key outside of the sections.
const KEYS: [&str; 12] = [
    "strict",
    "disable",
    "enable",
    "exclude",
    "tests",
    "godot-version",
    "check-function",
    "names",
    "palette",
    "spacings",
    "user-root",
    "min-font-size",
];

const SECTIONS: [&str; 3] = ["ignore-in", "limits", "banned-words"];

/// The rules that count something, and the most they accept unless `[limits]` says otherwise.
pub const LIMITS: [(&str, usize); 5] = [
    (functions::TOO_LONG.name, functions::MAX_LINES),
    (file_too_long::RULE.name, file_too_long::MAXIMUM),
    (functions::TOO_COMPLEX.name, functions::MAX_COMPLEXITY),
    (functions::DEEP_NESTING.name, functions::MAX_DEPTH),
    (too_many_arguments::RULE.name, too_many_arguments::MAXIMUM),
];

/// A rule that needs a missing setting reports nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Rules turned off.
    pub disable: Vec<String>,
    /// Turns on all of `rules::STRICT`.
    pub strict: bool,
    /// Strict or optional rules turned on, see `rules::STRICT` and `rules::OPT_IN`.
    pub enable: Vec<String>,
    /// Folders read but not judged: what they declare counts, their mistakes do not.
    pub exclude: Vec<String>,
    /// File names of tests and tools, with `*`. With a `/`, whole paths from the project folder.
    pub tests: Vec<String>,
    /// The function that checks something in a test: `check(condition, name)`.
    pub check_function: Option<String>,
    /// Scripts whose string constants are the only place to write a name.
    pub names: Vec<String>,
    /// The script that holds the colors and spacings of the interface.
    pub palette: Option<String>,
    /// The constant of the palette that lists the allowed spacings.
    pub spacings: Option<String>,
    /// What to write instead of `user://`.
    pub user_root: Option<String>,
    /// The smallest font size, in pixels.
    pub min_font_size: Option<i64>,
    /// Path patterns, written like `tests` or as a plain folder, and the rules or families that
    /// do not run there.
    pub ignore_in: Vec<(String, Vec<String>)>,
    /// The limits set in `[limits]`, by rule.
    pub limits: Vec<(String, usize)>,
    /// The minor version of Godot 4 to check for, instead of the one of `project.godot`.
    pub godot_minor: Option<u32>,
    /// A word the player must not see, in lowercase, and the word to write instead.
    pub banned_words: Vec<(String, String)>,
}

impl Default for Settings {
    fn default() -> Self {
        let list = |names: &[&str]| names.iter().map(ToString::to_string).collect();
        Self {
            disable: Vec::new(),
            strict: false,
            enable: Vec::new(),
            exclude: list(&["addons"]),
            tests: list(&[
                "test_*",
                "*_test.gd",
                "test/*",
                "tests/*",
                "*/test/*",
                "*/tests/*",
            ]),
            check_function: None,
            names: Vec::new(),
            palette: None,
            spacings: None,
            user_root: None,
            min_font_size: None,
            banned_words: Vec::new(),
            ignore_in: Vec::new(),
            limits: Vec::new(),
            godot_minor: None,
        }
    }
}

impl Settings {
    #[cfg(test)]
    pub fn read(text: &str) -> Result<Self, String> {
        Self::read_with(text, &[])
    }

    /// A setting that would do nothing is an error: a typo would silently turn a check off.
    /// `disabled`: what `--disable` adds to `disable`.
    pub fn read_with(text: &str, disabled: &[String]) -> Result<Self, String> {
        let mut settings = Self::default();
        let mut section = String::new();
        // Checked at the end, when `disable` is known.
        let mut enable_line = 0;
        // The sections and keys already written: TOML allows each one once.
        let mut sections = HashSet::new();
        let mut keys = HashSet::new();
        for (line, entry) in entries(text)? {
            let fail = |m: &str| Err(format!("{FILE_NAME}, line {line}: {m}"));
            let (key, value) = match entry {
                Entry::Section(name) if SECTIONS.contains(&name.as_str()) => {
                    if !sections.insert(name.clone()) {
                        return fail(&format!("`[{name}]` is already there"));
                    }
                    section = name;
                    continue;
                }
                Entry::Section(name) => return fail(&format!("unknown section `{name}`")),
                Entry::Setting(key, value) => (key, value),
            };
            // A general key written too low would be taken for a folder or a word.
            let misplaced = KEYS.contains(&key.as_str())
                && match section.as_str() {
                    "" => false,
                    // `strict` or `names` are words a game may ban.
                    "banned-words" => key.contains('-'),
                    // Also plausible folders.
                    _ => !["tests", "names"].contains(&key.as_str()),
                };
            if misplaced {
                return fail(&format!("`{key}` goes before the first [section]"));
            }
            let written = if section == "banned-words" {
                key.to_lowercase()
            } else {
                key.clone()
            };
            if !keys.insert((section.clone(), written)) {
                return fail(&format!("`{key}` is already set"));
            }
            if section == "ignore-in" {
                let Value::List(l) = value else {
                    return fail("expected a list of rules or families");
                };
                if key.is_empty() || !is_pattern(&key) {
                    return fail(&format!(
                        "`{key}`: expected a folder or a pattern, like `levels` or `levels/*`"
                    ));
                }
                if let Some(n) = l.iter().find(|n| !is_known(n)) {
                    return fail(&format!("unknown rule or family `{n}`"));
                }
                settings.ignore_in.push((key, l));
                continue;
            }
            if section == "limits" {
                if !LIMITS.iter().any(|&(rule, _)| rule == key) {
                    return fail(&format!("no limit for `{key}`"));
                }
                // `u32`, so that adding a limit to a line number cannot overflow.
                let number = match value {
                    Value::Integer(n) => u32::try_from(n).ok().filter(|&n| n > 0),
                    _ => None,
                };
                let Some(number) = number else {
                    return fail(&format!("`{key}` takes a whole number above zero"));
                };
                settings.limits.push((key, number as usize));
                continue;
            }
            if section == "banned-words" {
                let Value::Text(replacement) = value else {
                    return fail("expected a replacement word in quotes");
                };
                settings
                    .banned_words
                    .push((key.to_lowercase(), replacement));
                continue;
            }
            // So that no key is accepted without being listed, and documented.
            if !KEYS.contains(&key.as_str()) {
                return fail(&format!("unknown setting `{key}`"));
            }
            match (key.as_str(), value) {
                ("disable", Value::List(l)) => {
                    if let Some(n) = l.iter().find(|n| !is_known(n)) {
                        return fail(&format!("unknown rule or family `{n}`"));
                    }
                    settings.disable = l;
                }
                ("strict", Value::Bool(b)) => settings.strict = b,
                ("enable", Value::List(l)) => {
                    if let Some(n) = l.iter().find(|n| !is_known(n)) {
                        return fail(&format!("unknown rule or family `{n}`"));
                    }
                    (settings.enable, enable_line) = (l, line);
                }
                ("exclude", Value::List(l)) => {
                    let is_folder = |f: &str| !f.contains(['*', ':']) && !f.starts_with('.');
                    if let Some(f) = l.iter().find(|f| !is_folder(f)) {
                        return fail(&format!("`{f}`: expected a plain folder, like `addons`"));
                    }
                    settings.exclude = l;
                }
                ("tests", Value::List(l)) => {
                    if let Some(p) = l.iter().find(|p| !is_pattern(p)) {
                        return fail(&format!(
                            "`{p}`: expected a pattern, like `test_*` or `tests/*`"
                        ));
                    }
                    settings.tests = l;
                }
                ("names", Value::List(l)) => settings.names = l,
                ("check-function" | "user-root", Value::Text(t)) if t.trim().is_empty() => {
                    return fail(&format!("`{key}` is empty"));
                }
                ("min-font-size", Value::Integer(..=0)) => {
                    return fail("`min-font-size` takes a number above zero");
                }
                ("check-function", Value::Text(t)) => settings.check_function = Some(t),
                ("palette", Value::Text(t)) => settings.palette = Some(t),
                ("spacings", Value::Text(t)) => settings.spacings = Some(t),
                ("user-root", Value::Text(t)) => settings.user_root = Some(t),
                ("min-font-size", Value::Integer(n)) => settings.min_font_size = Some(n),
                ("godot-version", Value::Text(t)) => {
                    let minor = t
                        .strip_prefix("4.")
                        .filter(|m| m.bytes().all(|b| b.is_ascii_digit()));
                    let Some(minor) = minor.and_then(|m| m.parse().ok()) else {
                        return fail(&format!("`{t}`: expected a version of Godot 4, like `4.4`"));
                    };
                    settings.godot_minor = Some(minor);
                }
                _ => return fail(&format!("wrong type of value for `{key}`")),
            }
        }
        // A rule that is on by default is only worth naming to bring it back out of its family.
        let has_effect = |n: &str| {
            rules::is_family(n)
                || rules::STRICT.contains(&n)
                || rules::OPT_IN.contains(&n)
                || rules::family(n)
                    .is_some_and(|f| settings.disable.iter().chain(disabled).any(|d| d == f))
        };
        if let Some(n) = settings.enable.iter().find(|n| !has_effect(n)) {
            return Err(format!(
                "{FILE_NAME}, line {enable_line}: `{n}` is neither a strict nor an optional rule"
            ));
        }
        settings.disable.extend_from_slice(disabled);
        Ok(settings)
    }

    pub fn is_enabled(&self, rule: &str) -> bool {
        self.state(rule).0
    }

    /// Whether the rule runs, and what decides it. A rule wins over its family, and in both
    /// cases `disable` wins over `enable`.
    pub fn state(&self, rule: &str) -> (bool, String) {
        let has = |list: &[String], name: &str| list.iter().any(|n| n == name);
        let family = rules::family(rule).unwrap_or_default();
        for (name, why) in [
            (rule, String::new()),
            (family, format!(": family {family}")),
        ] {
            if has(&self.disable, name) {
                return (false, format!("disable{why}"));
            }
            // A family does not bring its optional rules: each is asked for by name.
            if has(&self.enable, name) && (name == rule || !rules::OPT_IN.contains(&rule)) {
                return (true, format!("enable{why}"));
            }
        }
        let (on, why) = if rules::OPT_IN.contains(&rule) {
            (false, "optional")
        } else if !rules::STRICT.contains(&rule) {
            (true, "default")
        } else if self.strict {
            (true, "strict")
        } else {
            (false, "strict only")
        };
        (on, why.to_string())
    }

    /// The most a rule of `LIMITS` accepts.
    pub fn limit(&self, rule: &str) -> usize {
        let set = self.limits.iter().find(|(name, _)| name == rule);
        let default = || LIMITS.iter().find(|&&(name, _)| name == rule);
        // A rule that counts nothing has no limit.
        set.map(|&(_, n)| n)
            .or_else(|| default().map(|&(_, n)| n))
            .unwrap_or(usize::MAX)
    }

    /// A test or a tool: a file the player never runs.
    pub fn is_test(&self, path: &str) -> bool {
        self.tests.iter().any(|pattern| fits(pattern, path))
    }

    pub fn excluded(&self, path: &str) -> bool {
        self.exclude.iter().any(|folder| is_under(path, folder))
    }

    /// See `ignore_in`.
    pub fn ignores(&self, path: &str, rule: &str) -> bool {
        let family = rules::family(rule).unwrap_or_default();
        self.ignore_in.iter().any(|(pattern, names)| {
            names.iter().any(|n| n == rule || n == family) && covers(pattern, path)
        })
    }
}

/// The name of a rule or of a family of rules.
pub fn is_known(name: &str) -> bool {
    rules::is_family(name) || rules::names().any(|r| r == name)
}

fn is_under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder.trim_matches('/'))
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether a key of `[ignore-in]`, a folder or a pattern, is about this file.
pub fn covers(pattern: &str, path: &str) -> bool {
    is_under(path, pattern) || fits(pattern, path)
}

fn is_pattern(pattern: &str) -> bool {
    !pattern.contains(':') && !pattern.starts_with(['.', '/']) && !pattern.ends_with('/')
}

/// A pattern with a `/` is about the whole path, else about the file name.
fn fits(pattern: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let text = if pattern.contains('/') { path } else { name };
    matches(pattern, text)
}

/// `*` stands for any text, even empty.
fn matches(pattern: &str, name: &str) -> bool {
    let Some((prefix, pattern)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(name) = name.strip_prefix(prefix) else {
        return false;
    };
    (0..=name.len())
        .filter_map(|i| name.get(i..))
        .any(|end| matches(pattern, end))
}

enum Value {
    Text(String),
    Integer(i64),
    Bool(bool),
    List(Vec<String>),
}

enum Entry {
    Section(String),
    Setting(String, Value),
}

#[derive(PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Symbol(char),
}

// shortcut: only the TOML needed here (plain strings, integers, booleans, lists of strings, sections),
// use the `toml` crate when a setting needs more.
fn entries(text: &str) -> Result<Vec<(usize, Entry)>, String> {
    let mut tokens = tokens(text)?.into_iter();
    let mut entries = Vec::new();
    while let Some((line, token)) = tokens.next() {
        let error = || {
            format!(
                "{FILE_NAME}, line {line}: expected `key = \"text\"`, `key = 14`, `key = true`, \
                 `key = [\"a\", \"b\"]` or `[section]`"
            )
        };
        let entry = match token {
            Token::Symbol('\n') => continue,
            Token::Symbol('[') => match (tokens.next(), tokens.next()) {
                (Some((_, Token::Word(name))), Some((_, Token::Symbol(']')))) => {
                    Entry::Section(name)
                }
                _ => return Err(error()),
            },
            Token::Word(key) | Token::Text(key) => {
                if tokens.next().map(|t| t.1) != Some(Token::Symbol('=')) {
                    return Err(error());
                }
                let value = match tokens.next().map(|t| t.1) {
                    Some(Token::Text(t)) => Value::Text(t),
                    Some(Token::Word(w)) if w == "true" || w == "false" => Value::Bool(w == "true"),
                    Some(Token::Word(n)) => Value::Integer(n.parse().map_err(|_| error())?),
                    Some(Token::Symbol('[')) => {
                        let mut list = Vec::new();
                        let mut item_allowed = true;
                        loop {
                            match tokens.next().map(|t| t.1) {
                                Some(Token::Symbol('\n')) => {}
                                Some(Token::Symbol(']')) => break Value::List(list),
                                Some(Token::Text(t)) if item_allowed => {
                                    list.push(t);
                                    item_allowed = false;
                                }
                                Some(Token::Symbol(',')) if !item_allowed => item_allowed = true,
                                _ => return Err(error()),
                            }
                        }
                    }
                    _ => return Err(error()),
                };
                Entry::Setting(key, value)
            }
            Token::Symbol(_) => return Err(error()),
        };
        // One entry per line.
        if tokens.next().is_some_and(|t| t.1 != Token::Symbol('\n')) {
            return Err(error());
        }
        entries.push((line, entry));
    }
    Ok(entries)
}

/// The tokens with their line. Each line ends with a `\n` symbol.
fn tokens(text: &str) -> Result<Vec<(usize, Token)>, String> {
    let mut tokens = Vec::new();
    for (row, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let row = row + 1;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            let token = match c {
                '#' => break,
                c if c.is_whitespace() => continue,
                '[' | ']' | '=' | ',' => Token::Symbol(c),
                '"' => {
                    let mut text = String::new();
                    loop {
                        match chars.next() {
                            Some('"') => break Token::Text(text),
                            Some(c) if c != '\\' => text.push(c),
                            _ => {
                                return Err(format!(
                                    "{FILE_NAME}, line {row}: string not closed, or with a `\\`"
                                ));
                            }
                        }
                    }
                }
                _ => {
                    let mut word = c.to_string();
                    while let Some(c) =
                        chars.next_if(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                    {
                        word.push(c);
                    }
                    Token::Word(word)
                }
            };
            tokens.push((row, token));
        }
        tokens.push((row, Token::Symbol('\n')));
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_rules_wait_to_be_asked() {
        let on = |text: &str| {
            let settings = Settings::read(text).unwrap();
            ["comparison-with-itself", "size-zero", "global-random"].map(|r| settings.is_enabled(r))
        };
        assert_eq!(on(""), [true, false, false]);
        assert_eq!(on("strict = true\n"), [true, true, false]);
        assert_eq!(
            on("strict = false\nenable = [\"size-zero\"]\n"),
            [true, true, false]
        );
        assert_eq!(
            on("strict = true\ndisable = [\"size-zero\"]\n"),
            [true, false, false]
        );
        assert!(Settings::read("strict = 1\n").is_err());
    }

    #[test]
    fn families() {
        let on = |text: &str| {
            let settings = Settings::read(text).unwrap();
            [
                "function-name",
                "class-name",
                "comparison-with-itself",
                "dictionary-return",
            ]
            .map(|r| settings.is_enabled(r))
        };
        // Naming is strict. `dictionary-return` is optional: its family does not bring it.
        assert_eq!(
            on("enable = [\"naming\", \"typing\"]"),
            [true, true, true, false]
        );
        assert_eq!(
            on("enable = [\"typing\", \"dictionary-return\"]"),
            [false, false, true, true]
        );
        assert_eq!(
            on("strict = true\ndisable = [\"naming\", \"structure\"]"),
            [false, false, false, false]
        );
        // A rule wins over its family, both ways.
        assert_eq!(
            on("disable = [\"naming\"]\nenable = [\"function-name\"]"),
            [true, false, true, false]
        );
        assert_eq!(
            on("enable = [\"naming\"]\ndisable = [\"class-name\"]"),
            [true, false, true, false]
        );
        assert_eq!(
            on("disable = [\"structure\"]\nenable = [\"comparison-with-itself\"]"),
            [false, false, true, false]
        );
        assert_eq!(
            on("enable = [\"naming\"]\ndisable = [\"naming\"]"),
            [false, false, true, false]
        );
        for name in rules::all().map(|r| r.name) {
            assert!(rules::family(name).is_some(), "{name}");
        }
    }

    #[test]
    fn reads_every_form() {
        let settings = Settings::read(
            "# Settings\ndisable = [\"size-zero\", # no\n\t\"in-keys\",\n]\nenable = [\"global-random\"]\n\
             strict = true\nexclude = []\r\ncheck-function = \"check\"\nmin-font-size = 14\n\n[banned-words]\n\
             debug = \"details\"\n\"Übersicht\" = \"overview\"\n",
        )
        .unwrap();
        assert_eq!(settings.disable, ["size-zero", "in-keys"]);
        let rules = [
            "size-zero",
            "global-random",
            "collapsible-else-if",
            "unseeded-rng",
        ];
        assert_eq!(
            rules.map(|r| settings.is_enabled(r)),
            [false, true, true, false]
        );
        assert_eq!(settings.check_function.as_deref(), Some("check"));
        assert_eq!(
            (settings.exclude.len(), settings.min_font_size),
            (0, Some(14))
        );
        let words: Vec<_> = settings
            .banned_words
            .iter()
            .map(|(word, _)| word.as_str())
            .collect();
        assert_eq!(words, ["debug", "übersicht"]);
        assert_eq!(Settings::read(""), Ok(Settings::default()));
    }

    #[test]
    fn ignore_in() {
        let text = "[ignore-in]\n\"levels\" = [\"size-zero\"]\n\"*_gen.gd\" = [\"naming\"]\n";
        let settings = Settings::read(text).unwrap();
        for (path, rule, ignored) in [
            ("levels/a.gd", "size-zero", true),
            ("levels/x/a.gd", "size-zero", true),
            ("levels_a.gd", "size-zero", false),
            ("levels/a.gd", "in-keys", false),
            ("x/a_gen.gd", "class-name", true),
            ("x/a.gd", "class-name", false),
        ] {
            assert_eq!(settings.ignores(path, rule), ignored, "{path} {rule}");
        }
    }

    /// `SETTINGS.md` lists what the program accepts, and its example is read without an error.
    #[test]
    fn documented() {
        const DOC: &str = include_str!("../SETTINGS.md");
        // The names in the first column of the tables under a heading.
        let listed = |heading: &str| {
            let section = DOC.split_once(&format!("\n## {heading}\n")).unwrap().1;
            let section = section.split("\n## ").next().unwrap();
            let mut names: Vec<_> = section
                .lines()
                .filter_map(|line| line.strip_prefix("| `")?.split_once('`'))
                .map(|(name, _)| name.trim_matches(['[', ']']))
                .collect();
            names.sort_unstable();
            names
        };
        let sorted = |mut names: Vec<&'static str>| {
            names.sort_unstable();
            names
        };
        assert_eq!(listed("Keys"), sorted([&KEYS[..], &SECTIONS[..]].concat()));
        assert_eq!(
            listed("Limits"),
            sorted(LIMITS.map(|(rule, _)| rule).to_vec())
        );
        let families = rules::FAMILIES.iter().map(|&(family, _)| family);
        assert_eq!(listed("Families"), sorted(families.collect()));

        let example = DOC.split_once("```toml\n").unwrap().1;
        let example = example.split_once("```").unwrap().0;
        Settings::read(example).unwrap();
        let wrote = |start: String| example.lines().any(|line| line.starts_with(&start));
        for key in KEYS {
            assert!(wrote(format!("{key} = ")), "{key}");
        }
        for section in SECTIONS {
            assert!(wrote(format!("[{section}]")), "{section}");
        }
        for (rule, default) in LIMITS {
            assert!(wrote(format!("{rule} = ")), "{rule}");
            assert!(DOC.contains(&format!("| `{rule}` | {default} |")), "{rule}");
        }
    }

    #[test]
    fn keys_after_a_section() {
        for (section, key) in [
            ("ignore-in", "disable = [\"size-zero\"]"),
            ("ignore-in", "enable = [\"size-zero\"]"),
            ("ignore-in", "strict = true"),
            ("ignore-in", "exclude = []"),
            ("ignore-in", "godot-version = \"4.4\""),
            ("banned-words", "godot-version = \"4.4\""),
            ("banned-words", "user-root = \"R\""),
            ("banned-words", "check-function = \"check\""),
            ("banned-words", "min-font-size = \"14\""),
            ("limits", "strict = true"),
        ] {
            let message = Settings::read(&format!("[{section}]\n{key}")).unwrap_err();
            assert!(
                message.contains("line 2:") && message.contains("before the first"),
                "{section} {key}: {message}"
            );
        }
        // Plausible folders, and real words.
        Settings::read("[ignore-in]\ntests = [\"size-zero\"]\nnames = [\"size-zero\"]").unwrap();
        let words = "[banned-words]\nstrict = \"a\"\nnames = \"b\"\ntests = \"c\"\npalette = \"d\"";
        assert_eq!(Settings::read(words).unwrap().banned_words.len(), 4);
    }

    #[test]
    fn says_where_a_mistake_is() {
        for (text, line) in [
            ("\ndisabel = []", 2),
            ("disable = [\"unknown\"]", 1),
            ("\ndisable = [\"namming\"]", 2),
            ("enable = [\"namming\"]", 1),
            ("enable = [\"comparison-with-itself\"]", 1),
            ("disable = \"size-zero\"", 1),
            ("exclude = [\"ven*\"]", 1),
            ("tests = [\"tests/\"]", 1),
            ("disable = ['size-zero']", 1),
            ("exclude = [\"res://vendor\"]", 1),
            ("min-font-size = 14px", 1),
            ("disable = [\"in-keys\" \"size-zero\"]", 1),
            ("palette = \"a.gd", 1),
            ("palette = \"a\" spacings = \"b\"", 1),
            ("palette", 1),
            ("[other]", 1),
            ("strict = true\nstrict = false", 2),
            ("disable = []\n\ndisable = []", 3),
            ("[limits]\ntoo-complex = 2\ntoo-complex = 3", 3),
            ("[ignore-in]\n\"a\" = []\n\"a\" = []", 3),
            ("[banned-words]\nbug = \"a\"\nBug = \"b\"", 3),
            ("[limits]\n[banned-words]\n[limits]", 3),
            ("user-root = \"\"", 1),
            ("check-function = \"\"", 1),
            ("min-font-size = 0", 1),
            ("min-font-size = -3", 1),
            ("[ignore-in]\n\"\" = [\"size-zero\"]", 2),
            ("\ngodot-version = \"4\"", 2),
            ("godot-version = \"3.5\"", 1),
            ("godot-version = \"4.x\"", 1),
            ("godot-version = \"4.+4\"", 1),
            ("godot-version = \"4.4.1\"", 1),
            ("godot-version = 4.4", 1),
            ("[limits]\nfunction-too-long = 0", 2),
            ("[limits]\nfunction-too-long = -1", 2),
            ("[limits]\nfunction-too-long = 1.5", 2),
            ("[limits]\nfunction-too-long = \"80\"", 2),
            ("[limits]\ntoo-long = 80", 2),
            ("[ignore-in]\n\"a/\" = [\"size-zero\"]", 2),
            ("[ignore-in]\n\"a/*\" = [\"size-zer\"]", 2),
            ("[ignore-in]\n\"a/*\" = [\"unused-ignore\"]", 2),
            ("[ignore-in]\n\"a/*\" = \"size-zero\"", 2),
            ("disable = [", 1),
        ] {
            let message = Settings::read(text).unwrap_err();
            assert!(
                message.contains(&format!("line {line}:")),
                "{text}: {message}"
            );
        }
    }

    #[test]
    fn patterns_and_folders() {
        let settings = Settings::default();
        for name in [
            "test_a.gd",
            "x/a_test.gd",
            "test/a.gd",
            "tests/unit/a.gd",
            "x/test/a.gd",
            "game/x/tests/a.gd",
        ] {
            assert!(settings.is_test(name), "{name}");
        }
        for name in [
            "contest/a.gd",
            "x/attest/a.gd",
            "contest_a.gd",
            "a_tests.gd",
        ] {
            assert!(!settings.is_test(name), "{name}");
        }
        assert!(matches("*shot*", "my_shots.gd") && !matches("a*b", "ab_c"));
        assert!(settings.excluded("addons/gut/a.gd"));
        for path in ["addons_a.gd", "x/addons/a.gd"] {
            assert!(!settings.excluded(path), "{path}");
        }
    }
}
