//! A declaration that nothing mentions, neither the game nor its tests.

use super::unused_by_game;
use crate::context::Context;
use crate::project::Kind;
use crate::rules::{Finding, Rule};

pub const FUNCTION: Rule = Rule {
    name: "unused-function",
    skip_tests: false,
    check: |cx, findings| check(cx, findings, Kind::Function, "function never called"),
};

pub const CONSTANT: Rule = Rule {
    name: "unused-constant",
    skip_tests: false,
    check: |cx, findings| check(cx, findings, Kind::Constant, "constant never read"),
};

pub const SIGNAL: Rule = Rule {
    name: "unused-signal",
    skip_tests: false,
    check: |cx, findings| {
        check(
            cx,
            findings,
            Kind::Signal,
            "signal never emitted or connected",
        );
    },
};

pub const MEMBER: Rule = Rule {
    name: "unused-member",
    skip_tests: false,
    check: |cx, findings| check(cx, findings, Kind::Variable, "variable never used"),
};

pub const CLASS: Rule = Rule {
    name: "unused-class",
    skip_tests: false,
    check: |cx, findings| check(cx, findings, Kind::Class, "class never used"),
};

pub const ENUM_MEMBER: Rule = Rule {
    name: "unused-enum-member",
    skip_tests: false,
    check: |cx, findings| check(cx, findings, Kind::EnumMember, "enum value never used"),
};

fn check(cx: &Context, findings: &mut Vec<Finding>, kind: Kind, problem: &str) {
    for (d, mentions) in unused_by_game(cx, |k| k == kind) {
        if mentions.tests + mentions.test_strings == 0 {
            findings.push(Finding {
                offset: d.offset,
                message: format!("{problem}: remove `{}`", d.name),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let source = "class_name Lonely\nsignal s\nconst C := 1\nvar v := 2\nenum Place { HERE, THERE }\n\n\
                      func f():\n\tf()\n\treturn Place.THERE\n\nclass Inner:\n\tstatic func g() -> Inner:\n\t\treturn Lonely\n";
        for (rule, lines) in [
            (&FUNCTION, vec![7, 12]),
            (&CONSTANT, vec![3]),
            (&SIGNAL, vec![2]),
            (&MEMBER, vec![4]),
            (&CLASS, vec![1, 11]),
            (&ENUM_MEMBER, vec![5]),
        ] {
            assert_eq!(findings(rule, source), lines, "{}", rule.name);
        }
        // Godot calls `_process` and `_init`, not any name starting with `_`.
        let source = "@export var a: int\n@export_range(0, 1) var b: int\n\n\
                      func _process(_d):\n\tpass\n\nfunc _init():\n\tpass\n\nfunc _lost():\n\tpass\n";
        assert_eq!(findings(&FUNCTION, source), [10]);
        assert_eq!(
            findings(&ENUM_MEMBER, "enum Place { HERE, THERE }\n"),
            [1, 1]
        );
    }

    #[test]
    fn stays_quiet() {
        let source = "class_name Lonely\nsignal s\nconst C := 1\nvar v := 2\nenum { HERE }\n\nfunc f():\n\tpass\n";
        for (path, usage) in [
            ("b.gd", "var x := [Lonely, s, C, v, HERE, f]\n"),
            ("test_b.gd", "var x := [Lonely, s, C, v, HERE, f]\n"),
            ("b.gd", "var x := \"Lonely s C v HERE f\"\n"),
            ("b.tres", "Lonely s C v HERE f\n"),
        ] {
            for rule in [&FUNCTION, &CONSTANT, &SIGNAL, &MEMBER, &CLASS, &ENUM_MEMBER] {
                let found = project_findings(rule, &[("a.gd", source), (path, usage)]);
                let in_a: Vec<_> = found.iter().filter(|(f, _)| f == "a.gd").collect();
                assert!(in_a.is_empty(), "{} {path} {in_a:?}", rule.name);
            }
        }

        // The editor reads exported variables.
        let source = "@export var a: int\n@export_range(0, 1) var b: int\n";
        assert!(findings(&MEMBER, source).is_empty());

        // An enum read as a whole uses all its values.
        let files = [
            ("a.gd", "enum Place { HERE, THERE }\n"),
            ("b.gd", "var x := A.Place.values()\n"),
        ];
        assert_eq!(project_findings(&ENUM_MEMBER, &files), []);

        // An override is used through its base class.
        let base = "class_name Base\nfunc play():\n\tpass\n\nfunc turn():\n\tplay()\n\nfunc _ready():\n\tturn()\n";
        let child = "extends Base\nfunc play():\n\tsuper()\n";
        assert_eq!(
            project_findings(&FUNCTION, &[("base.gd", base), ("child.gd", child)]),
            []
        );

        let loaded_by_path = [
            ("view/title.gd", "class_name Title\n"),
            ("a.gd", "const T := preload(\"res://view/title.gd\")\n"),
        ];
        assert_eq!(project_findings(&CLASS, &loaded_by_path), []);

        // The word `camera` is written nowhere else in the code.
        let autoload = [
            ("camera.gd", "class_name FieldCamera\n"),
            ("project.godot", "Camera=\"*res://camera.gd\"\n"),
        ];
        assert_eq!(project_findings(&CLASS, &autoload), []);

        let gut = [("test_a.gd", "class TestMove:\n\textends GutTest\n")];
        assert_eq!(project_findings(&CLASS, &gut), []);
    }
}
