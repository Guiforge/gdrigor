//! Code that nothing calls, which takes every file to know. These rules count names, not types:
//! a namesake mentioned anywhere is enough to keep them quiet.

use std::cell::LazyCell;

use super::{Rule, engine};
use crate::context::Context;
use crate::project::{Declaration, Kind, Mentions};

pub mod built_name;
mod incomplete_enum_match;
mod never_mentioned;
mod only_used_by_tests;
pub mod unknown_input_action;
pub mod unused_script;

pub const RULES: &[Rule] = &[
    never_mentioned::FUNCTION,
    never_mentioned::CONSTANT,
    never_mentioned::SIGNAL,
    never_mentioned::MEMBER,
    never_mentioned::CLASS,
    never_mentioned::ENUM_MEMBER,
    only_used_by_tests::RULE,
    incomplete_enum_match::RULE,
    unknown_input_action::RULE,
    unused_script::RULE,
];

/// Functions that Godot calls on its own: the virtual methods listed by
/// `godot --headless --dump-extension-api` (4.8), without the `*Extension` classes, plus those of
/// `Object`, which that dump leaves out.
pub const VIRTUAL_METHODS: &str = include_str!("virtual_methods.txt");

/// GUT and `GdUnit4` call these functions of a test script without anyone writing their name.
fn called_by_test_framework(function: &str) -> bool {
    const HOOKS: [&str; 8] = [
        "before",
        "after",
        "before_all",
        "after_all",
        "before_each",
        "after_each",
        "before_test",
        "after_test",
    ];
    // `xtest_` switches a test off.
    function.starts_with("test_") || function.starts_with("xtest_") || HOOKS.contains(&function)
}

/// `enum { A, B, MAX }`: the last one counts the others.
fn is_count(member: &str) -> bool {
    matches!(member, "MAX" | "COUNT" | "SIZE")
        || member.ends_with("_MAX")
        || member.ends_with("_COUNT")
}

/// The written type is this enum: `Place` or `Map.Place`.
fn is_enum_type(written: &str, name: &str) -> bool {
    written.rsplit(['.', ' ']).next() == Some(name)
}

/// The `class_name` of this script, not an inner class.
fn is_script_class(cx: &Context, d: &Declaration) -> bool {
    // Asked for every declaration, and finding `class_name` reads every member of the file.
    if d.kind != Kind::Class {
        return false;
    }
    let name = cx.tree.file().class_name().and_then(|c| c.name());
    name.is_some_and(|n| usize::from(n.text_range().start()) == d.offset)
}

/// The declarations of this file that the game does not use, with their mentions: not in its code,
/// strings or scenes, and not by Godot or the editor.
/// `wanted` picks the kinds before any costly work.
fn unused_by_game<'a>(
    cx: &Context<'a>,
    wanted: impl Fn(Kind) -> bool,
) -> impl Iterator<Item = (&'a Declaration, Mentions)> {
    let project = cx.project;
    let script = project.script(cx.file);
    let is_test =
        LazyCell::new(move || cx.is_test() || script.is_some_and(|s| engine::is_suite(project, s)));
    // What it extends, inner classes included: `MultiplayerPeerExtension` asks for `_close`.
    let bases = LazyCell::new(move || -> Vec<&str> {
        let Some(script) = script else {
            return Vec::new();
        };
        let inner = script.used_as_value.iter().map(String::as_str);
        inner.chain(engine::lineage(project, script).1).collect()
    });
    cx.declarations().iter().filter_map(move |d| {
        if !wanted(d.kind) {
            return None;
        }
        let mentions = project.mentions(&d.name);
        // Nearly every declaration stops here, so what follows can be slower.
        if d.exported || mentions.by_game() {
            return None;
        }
        let used = match d.kind {
            Kind::Function => {
                VIRTUAL_METHODS.lines().any(|v| v == d.name)
                    || d.name.starts_with('_')
                        && bases.iter().any(|base| engine::has_member(base, &d.name))
                    || *is_test && called_by_test_framework(&d.name)
                    || built_name::may_call(project, &d.name)
            }
            // GUT finds the inner classes of a test by their `Test` prefix.
            Kind::Class => {
                let named = d.name.starts_with("Test") || d.name.starts_with("XTest");
                *is_test && named && !is_script_class(cx, d)
            }
            // shortcut: `for k in Place:` is not seen, read bare names if a project relies on it.
            Kind::EnumMember => {
                is_count(&d.name)
                    || d.parent.as_ref().is_some_and(|enumeration| {
                        let mut scripts = project.scripts.iter();
                        scripts.any(|s| s.enumerated.contains(enumeration))
                    })
            }
            // `RichTextEffect` reads the name of its tag there.
            Kind::Variable => d.name == "bbcode" && cx.writes("RichTextEffect"),
            _ => false,
        };
        (!used).then_some((d, mentions))
    })
}
