//! A declaration that nothing mentions, neither the game nor its tests.

use std::cell::LazyCell;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Expr, Func};

use super::{is_enum_type, is_script_class, unused_by_game, unused_script};
use crate::context::Context;
use crate::project::{Declaration, Kind, Script};
use crate::rules::godot::missing_signal_method;
use crate::rules::{Finding, Rule, engine};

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
    let serves_loaded_code = LazyCell::new(|| unused_script::serves_loaded_code(cx));
    // Once for all: a file may hold thousands of unused values.
    let used_values = LazyCell::new(|| -> Vec<&Declaration> {
        let values = cx
            .declarations()
            .iter()
            .filter(|o| o.kind == Kind::EnumMember);
        values
            .filter(|o| {
                let mentions = cx.project.mentions(&o.name);
                mentions.by_game() || mentions.by_tests()
            })
            .collect()
    });
    let script = cx.project.script(cx.file);
    let unknown_base =
        LazyCell::new(|| script.is_some_and(|s| engine::has_unknown_base(cx.project, s)));
    let is_override = |d: &Declaration| {
        let calls_super = || {
            let functions = cx.nodes::<Func>(SyntaxKind::FUNC);
            let ours = functions.filter(|f| {
                f.name()
                    .is_some_and(|n| usize::from(n.text_range().start()) == d.offset)
            });
            ours.flat_map(|f| f.syntax().descendants())
                .filter_map(CallExpr::cast)
                .any(|c| matches!(c.callee(), Some(Expr::Name(n)) if n.name().is_some_and(|n| n.text() == "super")) || c.callee().is_none())
        };
        *unknown_base && (d.name.starts_with('_') || calls_super())
    };
    for (d, mentions) in unused_by_game(cx, |k| k == kind) {
        // `unused-script` already reports a dead script, whatever its `class_name`.
        let silent = match kind {
            Kind::Function if is_override(d) => true,
            Kind::Function if !d.name.starts_with('_') => *serves_loaded_code,
            Kind::Class => is_script_class(cx, d),
            Kind::Signal => cx.is_warning_ignored("unused_signal", d.offset),
            Kind::EnumMember => is_a_number(cx, d, &used_values),
            _ => false,
        };
        if !mentions.by_tests() && !silent {
            let warning = if renumbers(cx, d) {
                " (this renumbers the values after it)"
            } else {
                ""
            };
            let renamed = kind == Kind::Function
                && d.name.starts_with("_on_")
                && missing_signal_method::misses_here(cx);
            let caller = (kind == Kind::Function)
                .then(|| dead_caller(cx, &d.name))
                .flatten();
            let message = if let Some(caller) = caller {
                format!(
                    "only called by `{caller}.{}`, which nothing calls: remove both",
                    d.name
                )
            } else if renamed {
                format!(
                    "{problem}: `{}` may be the method that `missing-signal-method` misses",
                    d.name
                )
            } else {
                format!("{problem}: remove `{}`{warning}", d.name)
            };
            findings.push(Finding {
                fix: Vec::new(),
                offset: d.offset,
                message,
            });
        }
    }
}

/// The script of a function of the same name that calls `x.name()`: as nothing else names the
/// function, that call is the only one of this one. `None` for the caller itself.
fn dead_caller<'a>(cx: &Context<'a>, name: &str) -> Option<&'a str> {
    let calls = |s: &Script| s.called_on_objects.iter().any(|(called, _)| called == name);
    let declares = |s: &Script| {
        let mut all = s.declarations.iter();
        all.any(|d| d.kind == Kind::Function && d.name == name)
    };
    let scripts = &cx.project.scripts;
    if scripts.iter().any(|s| s.path == cx.file && calls(s)) {
        return None;
    }
    let caller = scripts
        .iter()
        .find(|s| s.path != cx.file && calls(s) && declares(s))?;
    let file = || caller.path.rsplit('/').next().unwrap_or(&caller.path);
    Some(caller.class_name.as_deref().unwrap_or_else(file))
}

/// The value serves without its name: it holds a place before values in use, as in the enum of a
/// menu, or a function takes any value of the enum, such as the index of a button. Or every value
/// is written, as in a file format: the enum documents numbers chosen elsewhere.
fn is_a_number(cx: &Context, d: &Declaration, used_values: &[&Declaration]) -> bool {
    let Some(name) = &d.parent else { return false };
    let holds_a_place = || {
        let mut following = used_values.iter().filter(|o| o.offset > d.offset);
        renumbers(cx, d) && following.any(|o| o.parent == d.parent)
    };
    let mut values = cx.declarations().iter().filter(|o| o.parent == d.parent);
    let is_enum = |t: &Option<String>| t.as_ref().is_some_and(|t| is_enum_type(t, name));
    let mut functions = cx.project.scripts.iter().flat_map(|s| &s.declarations);
    holds_a_place()
        || values.all(|o| o.value.is_some())
        || functions.any(|f| f.parameters.iter().any(is_enum))
}

/// The next value of the enum is this one plus one, and a saved file may hold that number.
fn renumbers(cx: &Context, d: &Declaration) -> bool {
    let mut following = cx
        .declarations()
        .iter()
        .skip_while(|o| o.offset <= d.offset);
    d.kind == Kind::EnumMember
        && following
            .next()
            .is_some_and(|n| n.kind == d.kind && n.parent == d.parent && n.value.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings, run};

    #[test]
    fn reports() {
        let source = "class_name Lonely\nsignal s\nconst C := 1\nvar v := 2\nenum Place { HERE, THERE }\n\n\
                      func f():\n\tf()\n\treturn Place.HERE\n\nclass Inner:\n\tstatic func g() -> Inner:\n\t\treturn Lonely\n";
        for (rule, lines) in [
            (&FUNCTION, vec![7, 12]),
            (&CONSTANT, vec![3]),
            (&SIGNAL, vec![2]),
            (&MEMBER, vec![4]),
            (&CLASS, vec![11]),
            (&ENUM_MEMBER, vec![5]),
        ] {
            assert_eq!(findings(rule, source), lines, "{}", rule.name);
        }
        // Godot calls `_process` and `_init`, not any name starting with `_`.
        let source = "@warning_ignore(\"unused_signal\")\nsignal r\nsignal s\n\
                      @warning_ignore_start(\"unused_signal\")\n@warning_ignore_restore(\"unused_signal\")\nsignal t\n";
        assert_eq!(findings(&SIGNAL, source), [3, 6]);
        let source = "@export var a: int\n@export_range(0, 1) var b: int\n\n\
                      func _process(_d):\n\tpass\n\nfunc _init():\n\tpass\n\nfunc _lost():\n\tpass\n";
        assert_eq!(findings(&FUNCTION, source), [10]);
        // These texts do not name this function, or would name half of them.
        for usage in [
            "print(\"create_menu_\" + n)",
            "o.call(\"menu_\" + n)",
            "o.call(f)\n\tvar g = \"create_menu_\" + n",
            "o.call(\"_\" + n)",
            "o.call(\"get_\" + n)",
        ] {
            let usage = format!("func _ready():\n\t{usage}\n");
            let source = "func create_menu_file():\n\tpass\nfunc get_file():\n\tpass\n";
            let found = project_findings(&FUNCTION, &[("a.gd", source), ("b.gd", &usage)]);
            assert_eq!(found.len(), 2, "{usage}");
        }
        // `QUIT` keeps its number.
        let menu =
            "enum Menu { OPEN,\nSEPARATOR,\nQUIT = 9,\nLAST }\nvar x := [Menu.OPEN, Menu.QUIT]\n";
        assert_eq!(findings(&ENUM_MEMBER, menu), [2, 4]);
        let places = "enum Place { HERE,\n\tTHERE,\n\tFAR = 9 }\n";
        assert_eq!(findings(&ENUM_MEMBER, places), [1, 2, 3]);
        let renumbers = messages(&ENUM_MEMBER, places);
        let renumbers: Vec<_> = renumbers.iter().map(|m| m.contains("renumbers")).collect();
        assert_eq!(renumbers, [true, false, false]);
        // In a test file, only what the frameworks call is used.
        let suite = "func test_a():\n\tpass\n\nfunc before_each():\n\tpass\n\nfunc lost():\n\tpass\n\n\
                     class TestMove:\n\tpass\n\nclass Lost:\n\tpass\n";
        for (path, rule, lines) in [
            ("test_a.gd", &FUNCTION, vec![7]),
            ("test_a.gd", &CLASS, vec![13]),
            ("a.gd", &FUNCTION, vec![1, 4, 7]),
            ("a.gd", &CLASS, vec![10, 13]),
        ] {
            let found = project_findings(rule, &[(path, suite)]);
            let found: Vec<_> = found.into_iter().map(|(_, line)| line).collect();
            assert_eq!(found, lines, "{path} {}", rule.name);
        }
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
        assert_eq!(findings(&MEMBER, source), []);

        // An enum read as a whole uses all its values.
        let files = [
            ("a.gd", "enum Place { HERE, THERE }\n"),
            ("b.gd", "var x := A.Place.values()\n"),
        ];
        assert_eq!(project_findings(&ENUM_MEMBER, &files), []);

        // So does an enum read by name, like a dictionary.
        for used in ["A.Place[name]", "A.Place.has(name)", "Place.get(name)"] {
            let usage = format!("var x := {used}\n");
            let files = [("a.gd", "enum Place { HERE, THERE }\n"), ("b.gd", &usage)];
            assert_eq!(project_findings(&ENUM_MEMBER, &files), [], "{used}");
        }

        // The editor lists every value of an exported enum, and scenes store the number.
        let places = ("a.gd", "class_name A\nenum Place { HERE, THERE }\n");
        for exported in [
            "@export var p: A.Place\n",
            "@export var p := A.Place.HERE\n",
            "@export var p: Array[A.Place]\n",
        ] {
            let files = [places, ("b.gd", exported)];
            assert_eq!(project_findings(&ENUM_MEMBER, &files), [], "{exported}");
        }
        // The place of a separator in a menu, and the index that a button sends.
        for source in [
            "enum Menu { OPEN, SEPARATOR, QUIT }\nvar x := [Menu.OPEN, Menu.QUIT]\n",
            "enum Zoom { IN, OUT }\nfunc _on_zoom(z: Zoom):\n\tprint(z, Zoom.IN)\n",
        ] {
            assert_eq!(findings(&ENUM_MEMBER, source), [], "{source}");
        }
        let counts = "enum Place { MAX, COUNT, SIZE, PLACE_MAX, PLACE_COUNT }\n";
        assert_eq!(findings(&ENUM_MEMBER, counts), []);

        for ignored in [
            "@warning_ignore(\"unused_signal\")\nsignal s\n",
            "@warning_ignore(\"unused_signal\") signal s\n",
            "extends Node\n@warning_ignore_start(\"unused_signal\")\nsignal r\n\nsignal s\n",
        ] {
            assert_eq!(findings(&SIGNAL, ignored), [], "{ignored}");
        }

        // An override is used through its base class.
        let base = "class_name Base\nfunc play():\n\tpass\n\nfunc turn():\n\tplay()\n\nfunc _ready():\n\tturn()\n";
        let child = "extends Base\nfunc play():\n\tsuper()\n";
        assert_eq!(
            project_findings(&FUNCTION, &[("base.gd", base), ("child.gd", child)]),
            []
        );

        // A name built at run time.
        for usage in [
            "o.call(\"create_menu_\" + n)",
            "if o.has_method(\"create_menu_%s\" % n): pass",
            "o.call(n + \"_menu_file\")",
            "var f = \"create_menu_\" + n + \"_x\"\n\to.call(f)",
        ] {
            let usage = format!("func _ready():\n\t{usage}\n");
            let files = [
                ("a.gd", "func create_menu_file():\n\tpass\n"),
                ("b.gd", &usage),
            ];
            assert_eq!(project_findings(&FUNCTION, &files), [], "{usage}");
        }

        // A runner lists the methods and keeps those that start with a prefix.
        let runner = "func _ready():\n\tfor m in o.get_method_list():\n\t\tcheck(m.name, p)\n";
        for (prefix, lines) in [
            ("bench_", vec![]),
            ("benchmark_", vec![1]),
            ("be_", vec![1]),
        ] {
            let prefix = format!("const P = {{\"prefix\": \"{prefix}\"}}\n");
            let source =
                "func bench_sort():\n\tpass\nconst USED = 1\nfunc _init():\n\tprint(USED)\n";
            let files = [("a.gd", source), ("b.gd", runner), ("c.gd", &prefix)];
            let found = project_findings(&FUNCTION, &files);
            let found: Vec<_> = found.into_iter().filter(|(f, _)| f == "a.gd").collect();
            let found: Vec<_> = found.into_iter().map(|(_, line)| line).collect();
            assert_eq!(found, lines, "{prefix}");
        }

        // `RichTextEffect` reads the name of its tag.
        let effect = "extends RichTextEffect\nvar bbcode := \"accent\"\n";
        assert_eq!(findings(&MEMBER, effect), []);
        assert_eq!(findings(&MEMBER, "var bbcode := \"accent\"\n"), [1]);

        // The values of a file format: they say what the numbers mean.
        let format = "enum Wave { PCM = 1, FLOAT = 3 }\nvar x := Wave.PCM\n";
        assert_eq!(findings(&ENUM_MEMBER, format), []);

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
    }

    #[test]
    fn an_autoload_serves_the_code_loaded_at_run_time() {
        let root = std::env::temp_dir().join(format!("gdrigor-api-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let settings = "[autoload]\n\nApi=\"*res://api.gd\"\n";
        std::fs::write(root.join("project.godot"), settings).unwrap();
        let source =
            "func lost():\n\tpass\nfunc _lost():\n\tpass\nclass Menu:\n\tfunc add():\n\t\tpass\n";
        let pack = "func _ready():\n\tProjectSettings.load_resource_pack(path)\n";
        for (path, loader, lines) in [
            ("api.gd", pack, vec![3]),
            ("api.gd", "", vec![1, 3, 6]),
            ("other.gd", pack, vec![1, 3, 6]),
        ] {
            let (found, _) = run(&[&FUNCTION], &[(path, source), ("z.gd", loader)], &root);
            let found: Vec<_> = found.into_iter().map(|d| d.line).collect();
            assert_eq!(found, lines, "{path} {loader}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stays_quiet_on_gut_classes() {
        let gut = [("test_a.gd", "class TestMove:\n\textends GutTest\n")];
        assert_eq!(project_findings(&CLASS, &gut), []);
    }

    #[test]
    fn stays_quiet_on_what_a_test_tool_calls() {
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends GdUnitTestSuite
func test_a():
	pass
func before_test():
	pass
func xtest_b():
	pass
"#
            ),
            []
        );
        assert_eq!(
            findings(
                &CLASS,
                r#"extends GutTest
class XTestC:
	pass
"#
            ),
            []
        );
        let files = [
            ("base.gd", "class_name Base\nextends GutTest\n"),
            ("a.gd", "extends Base\nfunc test_a():\n\tpass\n"),
        ];
        assert_eq!(project_findings(&FUNCTION, &files), []);
    }

    #[test]
    fn reports_what_a_test_tool_does_not_call() {
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends GdUnitTestSuite
func lost():
	pass
"#
            ),
            [2]
        );
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends Node
func xtest_b():
	pass
"#
            ),
            [2]
        );
    }

    #[test]
    fn stays_quiet_on_hooks_of_an_unknown_base() {
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends TerrainThing
func _helper():
	pass
func build():
	super()
"#
            ),
            []
        );
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends "res://addons/gone/base.gd"
func _helper():
	pass
"#
            ),
            []
        );
    }

    #[test]
    fn reports_the_rest_of_an_unknown_base() {
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends TerrainThing
func lost():
	pass
"#
            ),
            [2]
        );
        assert_eq!(
            findings(
                &FUNCTION,
                r#"extends Node
func _helper():
	pass
"#
            ),
            [2]
        );
    }

    #[test]
    fn does_not_ask_to_remove_a_handler_that_a_scene_misses() {
        let scene = "[gd_scene format=3]\n[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\n[node name=\"A\" type=\"Button\"]\nscript = ExtResource(\"1\")\n[connection signal=\"pressed\" from=\".\" to=\".\" method=\"_on_old_name\"]\n";
        let files = [
            ("a.gd", "extends Button\nfunc _on_new_name():\n\tpass\n"),
            ("a.tscn", scene),
        ];
        let (found, _) = run(&[&FUNCTION], &files, std::path::Path::new(""));
        assert!(
            found[0].message.contains("missing-signal-method"),
            "{found:?}"
        );
        let (found, _) = run(&[&FUNCTION], &files[..1], std::path::Path::new(""));
        assert!(found[0].message.contains("remove"), "{found:?}");
    }

    #[test]
    fn a_name_in_a_table_is_used() {
        let root = std::env::temp_dir().join(format!("gdrigor-table-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source =
            "func spell_fire():\n\tpass\nfunc spell_ice():\n\tpass\nfunc lost():\n\tpass\n";
        for (file, text) in [
            (
                "t.csv",
                "id,call\n1,\"spell_fire\"\n2, spell_ice\nthe lost city,3\n",
            ),
            (
                "t.json",
                "{\"a\": \"spell_fire\", \"b\": [\"spell_ice\"], \"c\": \"lost city\"}",
            ),
        ] {
            std::fs::write(root.join(file), text).unwrap();
            let files = [("a.gd", source), (file, "")];
            let found = run(&[&FUNCTION], &files, &root).0;
            let lines: Vec<_> = found.iter().map(|d| d.line).collect();
            assert_eq!(lines, [5], "{file}");
            std::fs::remove_file(root.join(file)).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stays_quiet_on_the_virtual_methods_of_extensions() {
        for source in [
            "extends MultiplayerPeerExtension\nfunc _close():\n\tpass\n",
            "extends OpenXRExtensionWrapper\nfunc _on_instance_created(i):\n\tpass\n",
            "class Peer:\n\textends MultiplayerPeerExtension\n\tfunc _close():\n\t\tpass\nvar p := Peer.new()\n",
        ] {
            assert_eq!(findings(&FUNCTION, source), [], "{source}");
        }
        let plain = "extends Node\nfunc _close():\n\tpass\n";
        assert_eq!(findings(&FUNCTION, plain), [2]);
    }

    #[test]
    fn names_the_dead_caller() {
        let files = [
            (
                "a.gd",
                "class_name A\nvar b\nfunc rate():\n\treturn b.rate()\n",
            ),
            ("b.gd", "class_name B\nfunc rate():\n\treturn 1\n"),
        ];
        let (found, _) = run(&[&FUNCTION], &files, std::path::Path::new(""));
        let messages: Vec<_> = found.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "function never called: remove `rate`",
                "only called by `A.rate`, which nothing calls: remove both",
            ]
        );
    }
}
