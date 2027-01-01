//! Which function names which, across the whole project. Names, not types: a name whose owner is
//! unknown stands for every function that has it.

use std::collections::{BTreeMap, HashMap, HashSet};

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{ArrayExpr, AstNode, AttributeExpr, Expr, ForStmt, Func, NameRef, Var};
use gdsyntax::rowan::TextRange;

use crate::context::{enclosing_named_function, is_local, nodes};
use crate::index::Index;
use crate::project::{Kind, Project, Script};
use crate::rules::unused::VIRTUAL_METHODS;

/// `name`, or `owner.name`.
pub type NamedRef = (Option<String>, String);

/// The function that writes the name (empty: outside any function), and the name written.
pub type Link = (String, NamedRef);

/// The position of a script in `Project::scripts`, and the name of a function in it.
type Function<'a> = (usize, &'a str);

/// The names of functions, by the path of their script.
type FunctionNames = HashMap<String, HashSet<String>>;

pub struct Reachability {
    /// The functions that running code ends up naming.
    pub reached: FunctionNames,
    /// The test steps that never lead to a check.
    pub unchecked: FunctionNames,
}

fn named_ref(e: Expr) -> Option<NamedRef> {
    match e {
        Expr::Name(n) => Some((None, n.name()?.text().to_string())),
        Expr::Attribute(a) => Some((owner(&a), a.name()?.text().to_string())),
        _ => None,
    }
}

/// `self.x` is `x`; an owner that is not a plain name stays unknown (`?`).
fn owner(a: &AttributeExpr) -> Option<String> {
    match a.base() {
        Some(Expr::Name(n)) => n.name().map(|token| token.text().to_string()),
        Some(Expr::SelfExpr(_)) => None,
        _ => Some("?".to_string()),
    }
}

pub fn links(index: &Index) -> Vec<Link> {
    // Sorted ranges: walking up the parents of every name costs three times the rest of the linter.
    let functions: Vec<(TextRange, String)> = nodes::<Func>(index, SyntaxKind::FUNC)
        .filter_map(|f| Some((f.syntax().text_range(), f.name()?.text().to_string())))
        .collect();
    let names = nodes::<NameRef>(index, SyntaxKind::NAME_REF).map(Expr::Name);
    let attributes = nodes::<AttributeExpr>(index, SyntaxKind::ATTRIBUTE).map(Expr::Attribute);
    names
        .chain(attributes)
        .filter_map(|e| {
            let start = e.syntax().text_range().start();
            let function = functions
                .partition_point(|(range, _)| range.start() <= start)
                .checked_sub(1)
                .and_then(|i| functions.get(i))
                .filter(|(range, _)| range.contains(start))
                .map(|(_, name)| name.clone())
                .unwrap_or_default();
            let (owner, name) = named_ref(e)?;
            // `super()` calls the function of the same name in the parent class.
            if name == "super" {
                return Some((function.clone(), (Some("?".to_string()), function)));
            }
            Some((function, (owner, name)))
        })
        .collect()
}

pub fn statics(index: &Index) -> HashSet<String> {
    nodes::<Func>(index, SyntaxKind::FUNC)
        .filter(Func::is_static)
        .filter_map(|f| Some(f.name()?.text().to_string()))
        .collect()
}

/// The functions in a list of steps: `Array[Callable] = [...]`, or `for test in [...]`.
pub fn steps(index: &Index) -> Vec<NamedRef> {
    let variables = nodes::<Var>(index, SyntaxKind::VAR)
        .filter(|v| {
            v.declared_type()
                .is_some_and(|t| t.syntax().to_string().contains("Array[Callable]"))
        })
        .map(|v| v.syntax().clone());
    let loops = nodes::<ForStmt>(index, SyntaxKind::FOR_STMT)
        .filter(|f| {
            f.variable().is_some_and(|variable| {
                variable.text().starts_with("test")
                    || f.declared_type()
                        .is_some_and(|t| t.syntax().to_string().trim() == "Callable")
            })
        })
        .map(|f| f.syntax().clone());
    variables
        .chain(loops)
        .flat_map(|node| node.children().filter_map(ArrayExpr::cast))
        .flat_map(|list| {
            let function = enclosing_named_function(list.syntax());
            // A local variable in the list is not a step, even if a function has its name.
            let is_variable = |(owner, name): &NamedRef| {
                owner.is_none()
                    && function
                        .as_ref()
                        .is_some_and(|f| is_local(f.syntax(), name))
            };
            list.elements()
                .filter_map(named_ref)
                .filter(|step| !is_variable(step))
                .collect::<Vec<_>>()
        })
        .collect()
}

struct Graph<'a> {
    scripts: &'a [Script],
    /// The scripts that have a function of this name.
    functions: HashMap<&'a str, Vec<usize>>,
    /// The scripts that declare this class.
    classes: HashMap<&'a str, Vec<usize>>,
    /// What each function names.
    links: BTreeMap<Function<'a>, Vec<&'a NamedRef>>,
}

impl<'a> Graph<'a> {
    fn new(scripts: &'a [Script], check_function: Option<&String>) -> Self {
        let mut graph = Self {
            scripts,
            functions: HashMap::new(),
            classes: HashMap::new(),
            links: BTreeMap::new(),
        };
        for (i, script) in scripts.iter().enumerate() {
            for d in &script.declarations {
                match d.kind {
                    Kind::Function => graph.functions.entry(&d.name).or_default().push(i),
                    Kind::Class => graph.classes.entry(&d.name).or_default().push(i),
                    _ => {}
                }
            }
        }
        // Only a name that some test declares leads anywhere, and most names are not one.
        let is_test = |i: &usize| scripts.get(*i).is_some_and(|s| s.is_test);
        graph.functions.retain(|_, all| all.iter().any(is_test));
        for (i, script) in scripts.iter().enumerate() {
            for (function, named) in &script.links {
                if graph.functions.contains_key(named.1.as_str())
                    || Some(&named.1) == check_function
                {
                    graph.links.entry((i, function)).or_default().push(named);
                }
            }
        }
        graph
    }

    fn is_class(&self, owner: Option<&str>) -> bool {
        owner.is_some_and(|o| self.classes.contains_key(o))
    }

    /// The test functions that `owner.name`, written in script `from`, may stand for.
    fn targets(&self, from: usize, (owner, name): &'a NamedRef) -> Vec<Function<'a>> {
        let Some(all) = self.functions.get(name.as_str()) else {
            return Vec::new();
        };
        let close: Vec<usize> = match owner {
            None => all.iter().copied().filter(|&i| i == from).collect(),
            Some(o) => {
                let class = self.classes.get(o.as_str());
                let is_inside = |i: &usize| class.is_some_and(|c| c.contains(i));
                all.iter().copied().filter(is_inside).collect()
            }
        };
        let chosen = if close.is_empty() { all } else { &close };
        // Behind an unknown owner stands an object: its methods, not the `static` functions of a
        // test (Godot warns about such calls). `reached` handles scripts loaded by their path.
        let is_object = owner.is_some() && !self.is_class(owner.as_deref());
        chosen
            .iter()
            .filter(|&&i| {
                self.scripts.get(i).is_some_and(|script| {
                    // Code outside tests checks nothing. Following it would lead an `m.x()` in a
                    // test to every check.
                    script.is_test && !(is_object && script.statics.contains(name))
                })
            })
            .map(|&i| (i, name.as_str()))
            .collect()
    }

    fn reachable_from(&self, starts: Vec<Function<'a>>) -> HashSet<Function<'a>> {
        let mut reached: HashSet<_> = starts.iter().copied().collect();
        let mut pending = starts;
        while let Some(function) = pending.pop() {
            for named in self.links.get(&function).into_iter().flatten() {
                for target in self.targets(function.0, named) {
                    if reached.insert(target) {
                        pending.push(target);
                    }
                }
            }
        }
        reached
    }

    /// The functions that write the name of the check function, or lead to one that does.
    fn checking(&self, check_function: Option<&String>) -> HashSet<Function<'a>> {
        let mut callers: HashMap<Function, Vec<Function>> = HashMap::new();
        let mut pending = Vec::new();
        for (&function, links) in &self.links {
            if writes(links, check_function) {
                pending.push(function);
            }
            for named in links {
                for target in self.targets(function.0, named) {
                    callers.entry(target).or_default().push(function);
                }
            }
        }
        let mut checking: HashSet<_> = pending.iter().copied().collect();
        while let Some(target) = pending.pop() {
            for &caller in callers.get(&target).into_iter().flatten() {
                if checking.insert(caller) {
                    pending.push(caller);
                }
            }
        }
        checking
    }
}

fn writes(links: &[&NamedRef], check_function: Option<&String>) -> bool {
    links.iter().any(|(_, name)| Some(name) == check_function)
}

fn by_path<'a>(
    scripts: &[Script],
    functions: impl IntoIterator<Item = Function<'a>>,
) -> FunctionNames {
    let mut names = FunctionNames::new();
    for (i, name) in functions {
        if let Some(script) = scripts.get(i) {
            let of_script = names.entry(script.path.clone()).or_default();
            of_script.insert(name.to_string());
        }
    }
    names
}

pub fn reachability(project: &Project) -> Reachability {
    let graph = Graph::new(&project.scripts, project.settings.check_function.as_ref());
    Reachability {
        reached: reached(project, &graph),
        unchecked: unchecked(project, &graph),
    }
}

fn reached(project: &Project, graph: &Graph) -> FunctionNames {
    let scripts = &project.scripts;
    let virtual_methods: HashSet<&str> = VIRTUAL_METHODS.lines().collect();
    let mut starts = Vec::new();
    for (i, script) in scripts.iter().enumerate() {
        for (function, named) in &script.links {
            // Code outside tests reaches a test only through its class; a test, also through
            // its tables.
            if script.is_test && function.is_empty()
                || !script.is_test && graph.is_class(named.0.as_deref())
            {
                starts.extend(graph.targets(i, named));
            }
        }
        if !script.is_test {
            continue;
        }
        // Godot and texts (`call("f")`, a scene, a script loaded by its path) call a function
        // without writing its name in the code.
        let file_name = script.path.rsplit('/').next().unwrap_or(&script.path);
        let is_loaded = project.scene_references.contains(file_name)
            || scripts
                .iter()
                .any(|s| s.path != script.path && s.referenced.contains(file_name));
        for d in &script.declarations {
            if d.kind != Kind::Function {
                continue;
            }
            let mentions = project.mentions(&d.name);
            if is_loaded
                || mentions.test_strings + mentions.scenes > 0
                || virtual_methods.contains(d.name.as_str())
            {
                starts.push((i, d.name.as_str()));
            }
        }
    }
    by_path(scripts, graph.reachable_from(starts))
}

fn unchecked(project: &Project, graph: &Graph) -> FunctionNames {
    let check_function = project.settings.check_function.as_ref();
    let checking = graph.checking(check_function);
    // The graph does not follow an alias declared outside functions: its script stays quiet.
    let has_shared_alias = |script: usize| {
        graph
            .links
            .get(&(script, ""))
            .is_some_and(|links| writes(links, check_function))
    };
    let scripts = &project.scripts;
    let steps = scripts
        .iter()
        .enumerate()
        .flat_map(|(i, script)| script.steps.iter().map(move |step| (i, step)))
        .flat_map(|(i, step)| graph.targets(i, step))
        .filter(|step| !has_shared_alias(step.0) && !checking.contains(step));
    by_path(scripts, steps)
}
