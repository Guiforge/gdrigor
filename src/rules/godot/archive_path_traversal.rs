//! The name of a file in a zip may hold `..`: written as it is, it lands outside its folder.

use std::collections::HashSet;

use gdsyntax::ast::{
    AstNode, BinaryExpr, BinaryOp, CallExpr, Expr, ForStmt, Func, Literal, MatchStmt, Var,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{descendants_of, holders};
use crate::context::{
    Context, called_name, code, is_call_to, receiver, receiver_code, string_value,
};
use crate::rules::{Finding, Rule, report};

/// The methods that give a text made of the one they are called on, or given.
const KEEPS_THE_NAME: &[&str] = &[
    "duplicate",
    "format",
    "get_base_dir",
    "lstrip",
    "path_join",
    "replace",
    "rstrip",
    "slice",
    "strip_edges",
    "substr",
    "to_lower",
    "trim_prefix",
    "trim_suffix",
];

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
    // Only the names listed by a variable known to be a `ZIPReader`.
    let readers = holders(cx, "ZIPReader");
    if readers.is_empty() || cx.writes("simplify_path") || looks() {
        return;
    }
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        let function = function.syntax();
        let entries = entry_names(function, &readers);
        // `is_safe(entry)` or `Paths.is_safe(entry)`: a function of the project may be the check.
        let checked = descendants_of::<CallExpr>(function).any(|call| {
            let is_ours = receiver_code(&call).is_none_or(|r| {
                r == "self"
                    || r.starts_with(char::is_uppercase)
                        && cx.project.declarations_of(&r).next().is_some()
            });
            is_ours
                && called_name(&call).is_some_and(|name| cx.project.declares_function(&name))
                && call.arguments().any(|a| carries(&a, &entries, &readers))
        });
        if checked || compares(function, &entries, &readers) {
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
                && carries(&path, &entries, &readers)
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

/// The variables of the function that hold a name from a zip, or a text made from one.
fn entry_names(function: &SyntaxNode, readers: &[String]) -> HashSet<String> {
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
        if let (Some(name), Some(value)) = (name, value)
            && carries(&value, &names, readers)
        {
            names.insert(name.text().to_string());
        }
    }
    names
}

/// The value of this expression holds the text of a name from the zip. Only what is known to keep
/// it counts: a size, an index or `validate_filename` do not.
fn carries(e: &Expr, names: &HashSet<String>, readers: &[String]) -> bool {
    let any = |mut parts: Vec<Option<Expr>>| {
        parts
            .drain(..)
            .flatten()
            .any(|part| carries(&part, names, readers))
    };
    match e {
        Expr::Name(n) => n.name().is_some_and(|n| names.contains(n.text())),
        Expr::Paren(p) => any(vec![p.inner()]),
        Expr::Subscript(s) => any(vec![s.base()]),
        Expr::Ternary(t) => any(vec![t.true_value(), t.false_value()]),
        Expr::Binary(b) if matches!(b.op(), Some(BinaryOp::Add | BinaryOp::Modulo)) => {
            any(vec![b.lhs(), b.rhs()])
        }
        Expr::Array(a) => any(a.elements().map(Some).collect()),
        Expr::Call(call) => {
            let name = called_name(call).unwrap_or_default();
            if name == "get_files" {
                return receiver_code(call).is_some_and(|r| readers.contains(&r));
            }
            let keeps = match receiver(call) {
                Some(_) => KEEPS_THE_NAME.contains(&name.as_str()),
                None => ["str", "Array", "PackedStringArray"].contains(&name.as_str()),
            };
            let parts = receiver(call).into_iter().chain(call.arguments());
            keeps && any(parts.map(Some).collect())
        }
        _ => false,
    }
}

/// `if name not in allowed` or `allowed.has(name)`: the function chooses the names it takes.
fn compares(function: &SyntaxNode, names: &HashSet<String>, readers: &[String]) -> bool {
    let is_entry = |e: Option<Expr>| e.is_some_and(|e| carries(&e, names, readers));
    descendants_of::<BinaryExpr>(function).any(|b| {
        use BinaryOp::{Equal, In, NotEqual, NotIn};
        matches!(b.op(), Some(Equal | NotEqual | In | NotIn)) && is_entry(b.lhs())
    }) || descendants_of::<CallExpr>(function)
        .any(|call| is_call_to(&call, &["has"]) && is_entry(call.arguments().next()))
        || descendants_of::<MatchStmt>(function).any(|m| is_entry(m.subject()))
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
    fn stays_quiet_without_proof() {
        for body in [
            // A folder, whatever its name.
            "var d := DirAccess.open(s)\n\tfor n in d.get_files():\n\t\tFileAccess.open(n, FileAccess.WRITE)",
            "var files := r.get_files()\n\tfor i in files.size():\n\t\tFileAccess.open(\"p_%d\" % i, FileAccess.WRITE)",
            "var total := r.get_files().size()\n\tFileAccess.open(\"log_%d\" % total, FileAccess.WRITE)",
            "for f in r.get_files():\n\t\tFileAccess.open(s + f.validate_filename(), FileAccess.WRITE)",
            "for f in r.get_files():\n\t\tif f != \"save.json\":\n\t\t\tcontinue\n\t\tFileAccess.open(f, FileAccess.WRITE)",
            "for f in r.get_files():\n\t\tif f not in s:\n\t\t\tcontinue\n\t\tFileAccess.open(f, FileAccess.WRITE)",
            "for f in r.get_files():\n\t\tif s.has(f):\n\t\t\tFileAccess.open(f, FileAccess.WRITE)",
        ] {
            let source = format!("func f(r: ZIPReader, s):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [], "{body}");
        }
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
