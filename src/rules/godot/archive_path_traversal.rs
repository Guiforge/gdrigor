//! The name of a file in a zip may hold `..`: written as it is, it lands outside its folder.

use std::collections::HashSet;

use gdsyntax::ast::{AstNode, CallExpr, Expr, ForStmt, Func, Literal, NameRef, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{Context, called_name, code, is_call_to, receiver_code, string_value};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "archive-path-traversal",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // A file that writes `".."` or simplifies a path already looks at where it goes.
    let looks = || {
        cx.nodes::<Literal>(SyntaxKind::LITERAL)
            .filter_map(|l| string_value(Expr::Literal(l)))
            // Not the dots of `"Downloading..."`.
            .any(|text| text == ".." || text.contains("../") || text.contains("/.."))
    };
    if !cx.writes("ZIPReader") || !cx.writes("get_files") || cx.writes("simplify_path") || looks() {
        return;
    }
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        let function = function.syntax();
        let entries = entry_names(function);
        // `is_safe(entry)` or `Paths.is_safe(entry)`: a function of the project may be the check.
        let checked = descendants_of::<CallExpr>(function).any(|call| {
            let is_ours = receiver_code(&call).is_none_or(|r| {
                r == "self"
                    || r.starts_with(char::is_uppercase)
                        && cx.project.declarations_of(&r).next().is_some()
            });
            is_ours
                && called_name(&call).is_some_and(|name| cx.project.declares_function(&name))
                && call.arguments().any(|a| uses(a.syntax(), &entries))
        });
        if checked {
            continue;
        }
        for call in descendants_of::<CallExpr>(function) {
            let mut arguments = call.arguments();
            let (Some(path), Some(mode)) = (arguments.next(), arguments.next()) else {
                continue;
            };
            if is_call_to(&call, &["open"])
                && receiver_code(&call).is_some_and(|r| r == "FileAccess")
                && code(mode.syntax()).contains("WRITE")
                && uses(path.syntax(), &entries)
            {
                report(
                    findings,
                    call.syntax(),
                    "a file name from a zip can hold `..` and land outside the folder: skip the \
                     names that contain `..`",
                );
            }
        }
    }
}

/// The variables of the function that hold a name from `get_files`, or a text made from one.
fn entry_names(function: &SyntaxNode) -> HashSet<String> {
    let mut names = HashSet::new();
    // In source order, so a variable comes after those it is made from.
    for node in function.descendants() {
        let (name, value) = if let Some(v) = Var::cast(node.clone()) {
            (v.name(), v.initializer())
        } else if let Some(f) = ForStmt::cast(node) {
            (f.variable(), f.iterable())
        } else {
            continue;
        };
        let (Some(name), Some(value)) = (name, value) else {
            continue;
        };
        let lists = value
            .syntax()
            .descendants()
            .filter_map(CallExpr::cast)
            .any(|call| is_call_to(&call, &["get_files"]) && !is_of_a_folder(&call));
        if lists || uses(value.syntax(), &names) {
            names.insert(name.text().to_string());
        }
    }
    names
}

/// `dir.get_files()` and `DirAccess.get_files_at` list a folder: its names are safe.
fn is_of_a_folder(call: &CallExpr) -> bool {
    receiver_code(call).is_none_or(|r| r.contains("dir") || r.contains("Dir"))
}

/// One of these names is written here, other than as `name.get_file()`, which drops the folders.
fn uses(node: &SyntaxNode, names: &HashSet<String>) -> bool {
    node.descendants().filter_map(NameRef::cast).any(|n| {
        n.name().is_some_and(|name| names.contains(name.text()))
            && !n
                .syntax()
                .parent()
                .is_some_and(|p| code(&p).ends_with(". get_file"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    const OPEN: &str = "func f(zip: ZIPReader, dir):\n\tfor file in zip.get_files():\n";

    #[test]
    fn reports() {
        for (body, line) in [
            ("\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n", 3),
            (
                "\t\tvar path := dir.path_join(file.trim_prefix(\"a/\"))\n\t\tFileAccess.open(path, FileAccess.WRITE)\n",
                4,
            ),
        ] {
            assert_eq!(findings(&RULE, &format!("{OPEN}{body}")), [line], "{body}");
        }
        let source = "func f(zip: ZIPReader):\n\tvar files := zip.get_files()\n\tfor i in files.size():\n\
                      \t\tvar f := FileAccess.open(\"user://\" + files[i], FileAccess.WRITE_READ)\n";
        assert_eq!(findings(&RULE, source), [4]);
        let source = format!(
            "{OPEN}\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n\t\tprint(\"Downloading...\")\n"
        );
        assert_eq!(findings(&RULE, &source), [3]);
        let source = format!(
            "{OPEN}\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n\nfunc open(_p, _m):\n\tpass\n"
        );
        assert_eq!(findings(&RULE, &source), [3]);
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "\t\tif \"..\" in file:\n\t\t\tcontinue\n\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n",
            "\t\tif (dir + file).simplify_path().begins_with(dir):\n\t\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n",
            "\t\tFileAccess.open(dir + file.get_file(), FileAccess.WRITE)\n",
            "\t\tFileAccess.open(dir + file, FileAccess.READ)\n",
            "\t\tif is_safe(file):\n\t\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n\nfunc is_safe(_f):\n\tpass\n",
            "\t\tif Paths.is_safe(file):\n\t\t\tFileAccess.open(dir + file, FileAccess.WRITE)\n\nclass Paths:\n\tstatic func is_safe(_f):\n\t\tpass\n",
        ] {
            assert_eq!(findings(&RULE, &format!("{OPEN}{body}")), [], "{body}");
        }
        let source = "func f(z: ZIPReader, dir: DirAccess):\n\tfor file in dir.get_files():\n\
                      \t\tFileAccess.open(file, FileAccess.WRITE)\n";
        assert_eq!(findings(&RULE, source), []);
    }
}
