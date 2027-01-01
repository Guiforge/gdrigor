//! `--show-settings`: which rules run and why, the limits and the version of Godot.

use std::fmt::Write;
use std::fs;
use std::path::Path;

use crate::rules;
use crate::settings::{FILE_NAME, LIMITS, Settings, covers};
use crate::{explain, project};

/// The rules that report nothing below a Godot 4 minor version, see `Project::is_before_4`.
pub const OLDEST_GODOT: [(&str, u32); 2] = [("missing-uid", 4), ("untyped-dictionary", 4)];

pub fn show(folder: &Path, settings: &Settings, files: &[String]) -> String {
    let file = folder.join(FILE_NAME);
    let found = if file.is_file() { "" } else { "none, no " };
    let mut text = format!("settings: {found}{}\n", file.display());
    let written = || {
        let bytes = fs::read(folder.join("project.godot")).ok()?;
        project::godot_minor(&String::from_utf8_lossy(&bytes))
    };
    let version = match (settings.godot_minor, written()) {
        (Some(minor), _) => format!("4.{minor} ({FILE_NAME})"),
        (None, Some(minor)) => format!("4.{minor} (project.godot)"),
        (None, None) => "the newest (project.godot names no version)".to_string(),
    };
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "godot: {version}\n\nlimits:");
    for (rule, _) in LIMITS {
        let set = settings.limits.iter().any(|(name, _)| name == rule);
        let from = if set { FILE_NAME } else { "default" };
        let _ = writeln!(text, "  {rule:<20}{:>6}  {from}", settings.limit(rule));
    }
    if !settings.ignore_in.is_empty() {
        text.push_str("\nignore-in:\n");
        for (pattern, names) in &settings.ignore_in {
            // A mistyped folder shows as no file.
            let count = files.iter().filter(|f| covers(pattern, f)).count();
            let names = names.join(", ");
            let _ = writeln!(text, "  {pattern}: {names} ({count} files)");
        }
    }
    let width = rules::names().map(str::len).max().unwrap_or_default();
    for (family, rules) in rules::FAMILIES {
        let _ = writeln!(text, "\n{family}:");
        let mut names: Vec<_> = rules.iter().map(|r| r.name).collect();
        names.sort_unstable();
        for name in names {
            let (mut on, mut why) = settings.state(name);
            let godot = OLDEST_GODOT.iter().find(|(rule, _)| *rule == name);
            let older = |minor| {
                settings
                    .godot_minor
                    .or_else(written)
                    .is_some_and(|m| m < minor)
            };
            if on && let Some(&(_, minor)) = godot.filter(|(_, minor)| older(*minor)) {
                (on, why) = (false, format!("needs Godot 4.{minor}"));
            } else if on
                && let Some(key) = needed(name).into_iter().find(|key| !is_set(settings, key))
            {
                (on, why) = (false, format!("needs `{key}`"));
            }
            let state = if on { "on " } else { "off" };
            let _ = writeln!(text, "  {state}  {name:<width$}  {why}");
        }
    }
    text
}

/// The settings a rule waits for, as `RULES.md` marks it: ``*Needs `key`.*``.
fn needed(rule: &str) -> Vec<String> {
    let section = explain::section(rule).unwrap_or_default();
    let mark = section.lines().skip(1).find(|line| !line.is_empty());
    let Some((_, rest)) = mark.and_then(|line| line.split_once("*Needs ")) else {
        return Vec::new();
    };
    let keys = rest.split_once(".*").map_or(rest, |(keys, _)| keys);
    keys.split('`')
        .skip(1)
        .step_by(2)
        .map(ToString::to_string)
        .collect()
}

fn is_set(settings: &Settings, key: &str) -> bool {
    match key {
        "names" => !settings.names.is_empty(),
        "[banned-words]" => !settings.banned_words.is_empty(),
        "check-function" => settings.check_function.is_some(),
        "palette" => settings.palette.is_some(),
        "spacings" => settings.spacings.is_some(),
        "user-root" => settings.user_root.is_some(),
        "min-font-size" => settings.min_font_size.is_some(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(toml: &str) -> String {
        let files = ["levels/a.gd", "levels/b.tscn", "c.gd"].map(String::from);
        show(Path::new("nowhere"), &Settings::read(toml).unwrap(), &files)
    }

    /// The words of the line about a rule.
    fn line(text: &str, rule: &str) -> String {
        let mut lines = text.lines().map(|l| l.split_whitespace());
        let found = lines.find(|words| {
            let mut words = words.clone();
            matches!(words.next(), Some("on" | "off")) && words.next() == Some(rule)
        });
        found.unwrap().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn says_why() {
        let text = shown(
            "godot-version = \"4.2\"\ndisable = [\"structure\", \"self-assignment\"]\n\
             enable = [\"naming\", \"global-random\"]\n[limits]\ntoo-complex = 20\n\
             [ignore-in]\n\"levels/*\" = [\"size-zero\"]\n\"levls\" = [\"size-zero\"]\n",
        );
        for expected in [
            "off comparison-with-itself disable: family structure",
            "off self-assignment disable",
            "on function-name enable: family naming",
            "on global-random enable",
            "off unseeded-rng optional",
            "off size-zero strict only",
            "on or-literal default",
            "off copied-name needs `names`",
        ] {
            let rule = expected.split(' ').nth(1).unwrap();
            assert_eq!(line(&text, rule), expected);
        }
        for part in [
            "settings: none, no nowhere",
            "godot: 4.2 (gdrigor.toml)",
            "too-complex             20  gdrigor.toml",
            "function-too-long       80  default",
            "levels/*: size-zero (2 files)",
            "levls: size-zero (0 files)",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert_eq!(
            text.matches("\n  on ").count() + text.matches("\n  off ").count(),
            rules::names().count()
        );
    }

    #[test]
    fn says_what_godot_is_too_old_for() {
        let off = |version: &str| {
            let text = shown(&format!("strict = true\ngodot-version = \"{version}\""));
            text.matches("  needs Godot 4.4\n").count()
        };
        assert_eq!((off("4.3"), off("4.4")), (2, 0));
        let text = shown("strict = true\ngodot-version = \"4.3\"");
        for rule in ["missing-uid", "untyped-dictionary"] {
            assert_eq!(line(&text, rule), format!("off {rule} needs Godot 4.4"));
        }
    }

    /// Ten rules wait for a setting, and each one stops waiting once it is written.
    #[test]
    fn waits_for_missing_settings() {
        let waiting = |toml: &str| shown(toml).matches("  needs `").count();
        assert_eq!(waiting("strict = true"), 10);
        assert_eq!(
            waiting(
                "strict = true\nnames = [\"a.gd\"]\npalette = \"a.gd\"\nspacings = \"S\"\n\
                 user-root = \"R\"\nmin-font-size = 14\ncheck-function = \"check\"\n\
                 [banned-words]\nbug = \"problem\""
            ),
            0
        );
    }
}
