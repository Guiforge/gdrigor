//! The classes of Godot 4.8 with their parent, signals and virtual methods, as listed by
//! `godot --headless --dump-extension-api`: one class per line, `-` for no parent.

use crate::project::{Base, Project, Script};

const CLASSES: &str = include_str!("engine_classes.txt");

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
