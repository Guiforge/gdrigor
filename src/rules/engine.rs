//! The classes of Godot 4.8 with their parent, signals and virtual methods, as listed by
//! `godot --headless --dump-extension-api`: one class per line, `-` for no parent.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::project::{Base, Project, Script};

const CLASSES: &str = include_str!("engine_classes.txt");

/// Those of `Object`, which the dump leaves out.
const OBJECT_VIRTUALS: [&str; 13] = [
    "_get",
    "_get_property_list",
    "_init",
    "_iter_get",
    "_iter_init",
    "_iter_next",
    "_notification",
    "_property_can_revert",
    "_property_get_revert",
    "_set",
    "_static_init",
    "_to_string",
    "_validate_property",
];

/// Godot calls a function of this name on its own: a virtual method of one of its classes, the
/// `*Extension` ones aside.
pub fn is_virtual(function: &str) -> bool {
    static VIRTUALS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        let listed = CLASSES.lines().flat_map(|line| {
            let mut words = line.split_whitespace();
            let is_extension = words.next().is_some_and(|c| c.contains("Extension"));
            // The parent comes first, and signals never start with `_`.
            words.skip(1).filter(move |_| !is_extension)
        });
        let virtuals = listed.filter(|member| member.starts_with('_'));
        virtuals.chain(OBJECT_VIRTUALS).collect()
    });
    VIRTUALS.contains(function)
}

/// The parent and the members of a class of the engine.
fn class(name: &str) -> Option<(&'static str, std::str::SplitWhitespace<'static>)> {
    CLASSES.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some(name)).then(|| Some((words.next()?, words)))?
    })
}

/// Whether a class of the engine is `ancestor` or extends it, `None` when the engine has no such
/// class.
pub fn is_a(mut name: &str, ancestor: &str) -> Option<bool> {
    let (mut parent, _) = class(name)?;
    loop {
        if name == ancestor {
            return Some(true);
        }
        let Some((next, _)) = class(parent) else {
            return Some(parent == ancestor);
        };
        (name, parent) = (parent, next);
    }
}

/// A signal, or a virtual method, which starts with `_`.
pub fn has_member(mut name: &str, member: &str) -> bool {
    while let Some((parent, mut members)) = class(name) {
        if members.any(|m| m == member) {
            return true;
        }
        name = parent;
    }
    false
}

/// The script and those it extends, as far as the project has them, then what the last one extends
/// if it is not a script of the project.
pub fn lineage<'a>(project: &'a Project, script: &'a Script) -> (Vec<&'a Script>, Option<&'a str>) {
    let mut chain = vec![script];
    let mut last = script;
    // Two scripts that extend each other do not load, but must not hang.
    for _ in 0..project.scripts.len() {
        match project.base_of(&last.path, last.extends.as_deref()) {
            Base::Script(parent) => last = parent,
            _ => return (chain, last.extends.as_deref()),
        }
        chain.push(last);
    }
    (chain, None)
}

/// A class that neither the project nor the engine has: a `GDExtension`, or a missing add-on.
pub fn has_unknown_base(project: &Project, script: &Script) -> bool {
    lineage(project, script)
        .1
        .is_some_and(|name| class(name).is_none())
}

/// A test suite of GUT or `GdUnit4`: the tool finds it and calls its functions.
pub fn is_suite(project: &Project, script: &Script) -> bool {
    let (chain, _) = lineage(project, script);
    chain
        .iter()
        .filter_map(|s| s.extends.as_deref())
        .any(|base| {
            ["GdUnitTestSuite", "GutTest"].contains(&base) || base.ends_with("addons/gut/test.gd")
        })
}
