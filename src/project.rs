//! What every script declares and mentions: names, not types. A rowan tree cannot change thread,
//! so only this plain data travels.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gdsyntax::ast::{AstNode, CallExpr, Expr, Literal, Member, ParamList, Type, Var, code_tokens};
use gdsyntax::rowan::TextRange;
use gdsyntax::{SyntaxKind, SyntaxToken, SyntaxTree};

use crate::context::{code, enclosing_function, nodes, string_content, string_value};
use crate::index::{Index, words};
use crate::rules::conventions::{invalid_uid, missing_res_path};
use crate::rules::general::repeated_string;
use crate::rules::godot::await_in_live_iteration;
use crate::rules::godot::missing_node_path::{self, NodeEdits};
use crate::rules::godot::missing_signal_method;
use crate::rules::quality::duplicated_block::{self, Copied, Window};
use crate::rules::test_code::call_graph::{self, Link, NamedRef, Reachability};
use crate::rules::typing::walked;
use crate::rules::unused::{built_name, unknown_input_action, unused_script};
use crate::scene::{self, External, Scenes};
use crate::settings::Settings;

/// What a class member declares. Local variables are not listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Function,
    Constant,
    Signal,
    Variable,
    /// A `class_name` or an inner class.
    Class,
    Enum,
    EnumMember,
}

#[derive(Debug)]
pub struct Declaration {
    pub name: String,
    pub kind: Kind,
    /// Where the name is written.
    pub offset: usize,
    /// The inner class or named enum around it, `None` at the top level.
    pub parent: Option<String>,
    /// The written type: what a function returns, or the type of a variable or constant.
    pub declared_type: Option<String>,
    /// The written type of each parameter of a function, empty for anything else.
    pub parameters: Vec<Option<String>>,
    /// How many of them have no default value.
    pub required: usize,
    /// A function that has an `await` of its own, lambdas aside: a coroutine.
    pub awaits: bool,
    /// Has an `@export...` annotation: the editor and the scenes use it.
    pub exported: bool,
    /// The written value of an enum member.
    pub value: Option<String>,
}

/// How many times a name is mentioned. Its declarations do not count, nor does the inside of the
/// function or class that bears it: a function only called by itself has zero everywhere.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mentions {
    /// In code the player runs.
    pub code: usize,
    /// As a word of a string in code the player runs.
    pub strings: usize,
    /// In the code of tests and tools, see `Settings::is_test`.
    pub test_code: usize,
    /// As a word of a string in tests and tools.
    pub test_strings: usize,
    /// As a word of a `.tscn`, `.tres`, `.cfg` or `project.godot`.
    pub scenes: usize,
}

impl Mentions {
    /// By the game: its code, its strings or its scenes.
    pub fn by_game(self) -> bool {
        self.code + self.strings + self.scenes > 0
    }

    pub fn by_tests(self) -> bool {
        self.test_code + self.test_strings > 0
    }
}

pub struct Script {
    pub path: String,
    /// See `Settings::is_test`.
    pub is_test: bool,
    /// The class or the path after `extends`.
    pub extends: Option<String>,
    /// `extends A.B` or `extends "res://a.gd".B`: an inner class, which nothing here resolves.
    pub dotted_extends: bool,
    pub class_name: Option<String>,
    /// The names of classes it uses as a value, as in `Foo.new()`, and what its inner classes
    /// extend, for `missing-node-path`.
    pub used_as_value: HashSet<String>,
    /// The scripts it names in a string.
    pub loads: Vec<String>,
    /// The strings that may name a node it makes.
    pub made_names: HashSet<String>,
    pub node_edits: NodeEdits,
    /// Top level constants: name and value, as written by `context::code`.
    pub constants: Vec<(String, String)>,
    /// The strings it compares or looks up, without duplicates. Moved into `Project`, except those of the tests.
    strings: Vec<String>,
    /// The strings that are a whole name, such as `"speed"`. Moved into `Project`.
    quoted_names: HashSet<String>,
    /// In source order, inner classes included.
    pub declarations: Vec<Declaration>,
    /// Each `X` read as a whole by `X.keys()`, `X.values()`, `X.size()` or `X.find_key(...)`, or
    /// like a dictionary by `X[name]`, `X.has(name)` or `X.get(name)`, and the names written in
    /// exported variables: the editor lists every value of an enum.
    pub enumerated: Vec<String>,
    /// Each `X` of `X.erase(...)`, `X.pop_front()`..., for `await-in-live-iteration`.
    pub shrunk: Vec<String>,
    /// See `missing_res_path::optional_paths`.
    pub optional_paths: Vec<String>,
    /// Name and number of arguments of each `x.f(...)` that it calls, `self`, `super` and classes
    /// aside: `x` may have any type.
    pub called_on_objects: HashSet<(String, usize)>,
    /// See `walked::walked_parameters`.
    pub walked_parameters: HashSet<(String, usize)>,
    /// Those of them that a `for` walks.
    pub looped_parameters: HashSet<(String, usize)>,
    /// Name, count in code, count in strings. Moved into `Project`.
    mentions: Vec<(String, usize, usize)>,
    /// The actions it adds to the `InputMap`, `*` for a computed name, for `unknown-input-action`.
    pub actions: Vec<String>,
    /// See `built_name::parts`.
    pub name_parts: Vec<String>,
    /// The signals it makes with `add_user_signal`, for `string-signal-connect`.
    pub user_signals: Vec<String>,
    /// The scripts its text refers to, see `unused_script::referenced`.
    pub referenced: HashSet<String>,
    /// See `unused_script::listed_folders`.
    pub listed_folders: Vec<String>,
    /// Who names whom, and the test steps it lists, see `test_code::call_graph`.
    pub links: Vec<Link>,
    pub steps: Vec<NamedRef>,
    pub statics: HashSet<String>,
    /// See `duplicated_block`.
    pub windows: Vec<Window>,
    /// For `invalid-uid`.
    pub uids: Vec<invalid_uid::Use>,
}

pub fn script(tree: &SyntaxTree, index: &Index, path: &str, settings: &Settings) -> Script {
    let mut strings: Vec<String> = nodes::<Literal>(index, SyntaxKind::LITERAL)
        .filter_map(|l| repeated_string::tested_string(&l))
        .collect();
    strings.sort();
    strings.dedup();

    let mut members = Members::default();
    let file = tree.file();
    if let Some(name) = file.class_name().and_then(|c| c.name()) {
        members.add(&name, Kind::Class, None, None, tree.root().text_range());
    }
    let mut constants = Vec::new();
    for member in file.members() {
        if let Member::Const(c) = &member
            && let (Some(name), Some(value)) = (c.name(), c.initializer())
        {
            constants.push((name.text().to_string(), code(value.syntax())));
        }
        members.add_member(member, None);
    }

    // Only the rules about checks read the call graph.
    let links = if settings.check_function.is_some() {
        call_graph::links(index)
    } else {
        Vec::new()
    };
    Script {
        used_as_value: missing_node_path::used_as_value(index),
        loads: missing_node_path::loads(index),
        made_names: missing_node_path::made_names(index),
        node_edits: missing_node_path::node_edits(index),
        path: path.to_string(),
        dotted_extends: file
            .extends()
            .is_some_and(|e| e.names().count() > usize::from(e.path().is_none())),
        class_name: file
            .class_name()
            .and_then(|c| c.name())
            .map(|n| n.text().to_string()),
        is_test: settings.is_test(path),
        extends: file.extends().and_then(|e| {
            let path = e
                .path()
                .as_ref()
                .and_then(|p| string_content(p.text()).map(str::to_string));
            path.or_else(|| Some(e.names().last()?.text().to_string()))
        }),
        constants,
        strings,
        quoted_names: nodes::<Literal>(index, SyntaxKind::LITERAL)
            .filter_map(|l| string_value(Expr::Literal(l)))
            .filter(|text| words(text).next() == Some(text))
            .collect(),
        enumerated: enumerated(tree.source(), index),
        shrunk: called_on(tree.source(), index, await_in_live_iteration::REMOVALS).collect(),
        optional_paths: missing_res_path::optional_paths(index),
        called_on_objects: called_on_objects(index),
        walked_parameters: walked::walked_parameters(index, false),
        looped_parameters: walked::walked_parameters(index, true),
        mentions: mentions(index, &members.own_ranges),
        declarations: members.declarations,
        actions: unknown_input_action::added_names(index, "add_action"),
        name_parts: built_name::parts(index),
        user_signals: unknown_input_action::added_names(index, "add_user_signal"),
        referenced: unused_script::referenced(tree.source()),
        listed_folders: unused_script::listed_folders(index),
        links,
        steps: call_graph::steps(index),
        statics: call_graph::statics(index),
        windows: duplicated_block::windows(tree, index, path, settings),
        uids: invalid_uid::in_script(tree, index, path, settings),
    }
}

/// See `Script::called_on_objects`.
fn called_on_objects(index: &Index) -> HashSet<(String, usize)> {
    nodes::<CallExpr>(index, SyntaxKind::CALL)
        .filter_map(|call| {
            let Expr::Attribute(callee) = call.callee()? else {
                return None;
            };
            let base = code(callee.base()?.syntax());
            let is_object = !matches!(base.as_str(), "self" | "super")
                && !base.starts_with(|c: char| c.is_ascii_uppercase());
            let name = callee.name().filter(|_| is_object)?.text().to_string();
            Some((name, call.arguments().count()))
        })
        .collect()
}

/// `spell_fire` in a cell of a `.csv` or a value of a `.json`: code may call it from there.
fn count_table_names(files: &[PathBuf], names: &mut HashMap<String, NameUse>) {
    for path in files {
        let is = |wanted: &str| path.extension().is_some_and(|e| e == wanted);
        if !is("csv") && !is("json") {
            continue;
        }
        let text = unused_script::text_of(path).unwrap_or_default();
        // The whole cell or string only: a sentence of a translation names nothing.
        let values: Vec<&str> = if is("json") {
            text.split('"').skip(1).step_by(2).collect()
        } else {
            let cells = text.split([',', ';', '\t', '\r', '\n']);
            cells.map(|c| c.trim().trim_matches('"')).collect()
        };
        for value in values {
            if let Some(name) = names.get_mut(value) {
                name.mentions.scenes += 1;
            }
        }
    }
}

/// See `Script::mentions`.
fn mentions(
    index: &Index,
    own_ranges: &HashMap<String, Vec<TextRange>>,
) -> Vec<(String, usize, usize)> {
    let outside = |name: &str, offsets: &[usize]| {
        let Some(ranges) = own_ranges.get(name) else {
            return offsets.len();
        };
        let is_outside = |offset: &&usize| !ranges.iter().any(|r| contains(*r, **offset));
        offsets.iter().filter(is_outside).count()
    };
    let in_code = index.names.iter().map(|(name, offsets)| {
        let in_strings = index.words.get(name).copied().unwrap_or_default();
        ((*name).to_string(), outside(name, offsets), in_strings)
    });
    let only_in_strings = index
        .words
        .iter()
        .filter(|(word, _)| !index.names.contains_key(*word))
        .map(|(word, count)| ((*word).to_string(), 0, *count));
    in_code.chain(only_in_strings).collect()
}

/// See `Script::enumerated`.
fn enumerated(source: &str, index: &Index) -> Vec<String> {
    let exported = nodes::<Var>(index, SyntaxKind::VAR).filter(is_exported);
    let before_bracket = |(name, offsets): &(&&str, &Vec<usize>)| {
        let follows = |offset: &usize| {
            source
                .get(offset + name.len()..)
                .is_some_and(|rest| rest.starts_with('['))
        };
        offsets.iter().any(follows)
    };
    let subscripted = index
        .names
        .iter()
        .filter(before_bracket)
        .map(|(name, _)| (*name).to_string());
    let mut names: Vec<String> = exported
        .flat_map(|v| {
            code_tokens(v.syntax())
                .map(|t| t.text().to_string())
                .collect::<Vec<_>>()
        })
        .chain(called_on(
            source,
            index,
            &["keys", "values", "size", "find_key", "has", "get"],
        ))
        .chain(subscripted)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The last name before each `.method`, for these methods.
fn called_on<'a>(
    source: &'a str,
    index: &'a Index,
    methods: &'a [&str],
) -> impl Iterator<Item = String> + 'a {
    methods
        .iter()
        .filter_map(|method| index.names.get(method))
        .flatten()
        .filter_map(|offset| source.get(..*offset)?.strip_suffix('.'))
        .filter_map(|before| {
            before
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
        })
        .map(str::to_string)
}

fn is_exported(v: &Var) -> bool {
    v.annotations()
        .filter_map(|a| a.name())
        .any(|name| name.text().trim_start_matches('@').starts_with("export"))
}

fn contains(range: TextRange, offset: usize) -> bool {
    (usize::from(range.start())..usize::from(range.end())).contains(&offset)
}

#[derive(Default)]
struct Members {
    declarations: Vec<Declaration>,
    /// For each declared name, where writing it is not using it.
    own_ranges: HashMap<String, Vec<TextRange>>,
}

impl Members {
    fn add(
        &mut self,
        name: &SyntaxToken,
        kind: Kind,
        parent: Option<&str>,
        declared_type: Option<String>,
        own_range: TextRange,
    ) {
        self.own_ranges
            .entry(name.text().to_string())
            .or_default()
            .push(own_range);
        self.declarations.push(Declaration {
            name: name.text().to_string(),
            kind,
            offset: name.text_range().start().into(),
            parent: parent.map(str::to_string),
            declared_type,
            parameters: Vec::new(),
            required: 0,
            awaits: false,
            exported: false,
            value: None,
        });
    }

    fn add_member(&mut self, member: Member, parent: Option<&str>) {
        let written = |t: Type| code(t.syntax()).replace(' ', "");
        match member {
            Member::Func(f) => {
                if let Some(name) = f.name() {
                    let return_type = f.return_type().map(|t| t.text().trim().to_string());
                    let own_range = f.syntax().text_range();
                    self.add(&name, Kind::Function, parent, return_type, own_range);
                    let params = f.params();
                    let params = params.iter().flat_map(ParamList::params);
                    if let Some(added) = self.declarations.last_mut() {
                        let all = f.params();
                        let all = all.iter().flat_map(ParamList::params);
                        added.required = all.filter(|p| p.default_value().is_none()).count();
                        added.parameters = params.map(|p| p.declared_type().map(written)).collect();
                        added.awaits = f.syntax().descendants().any(|n| {
                            n.kind() == SyntaxKind::AWAIT_EXPR
                                && enclosing_function(&n).as_ref() == Some(f.syntax())
                        });
                    }
                }
            }
            Member::Const(c) => {
                if let Some(name) = c.name() {
                    let declared_type = c.declared_type().map(written);
                    let own_range = name.text_range();
                    self.add(&name, Kind::Constant, parent, declared_type, own_range);
                }
            }
            Member::Signal(s) => {
                if let Some(name) = s.name() {
                    self.add(&name, Kind::Signal, parent, None, name.text_range());
                }
            }
            Member::Var(v) => {
                if let Some(name) = v.name() {
                    let declared_type = v.declared_type().map(written);
                    let own_range = name.text_range();
                    self.add(&name, Kind::Variable, parent, declared_type, own_range);
                    if let Some(added) = self.declarations.last_mut() {
                        added.exported = is_exported(&v);
                    }
                }
            }
            Member::Enum(e) => {
                let enum_name = e.name();
                if let Some(name) = &enum_name {
                    self.add(name, Kind::Enum, parent, None, name.text_range());
                }
                let parent = enum_name.as_ref().map_or(parent, |name| Some(name.text()));
                for v in e.values() {
                    let Some(name) = v.name() else { continue };
                    self.add(&name, Kind::EnumMember, parent, None, name.text_range());
                    if let Some(added) = self.declarations.last_mut() {
                        added.value = v.value().map(|value| code(value.syntax()));
                    }
                }
            }
            Member::Class(c) => {
                let Some(name) = c.name() else { return };
                self.add(&name, Kind::Class, parent, None, c.syntax().text_range());
                let Some(body) = c.body() else { return };
                for member in body.syntax().children().filter_map(Member::cast) {
                    self.add_member(member, Some(name.text()));
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct NameUse {
    mentions: Mentions,
    /// Index of the script, then index of the declaration in the script.
    declarations: Vec<(usize, usize)>,
}

pub struct Project {
    /// Sorted by path.
    pub scripts: Vec<Script>,
    /// The `4.x` of `project.godot`, `None` when it does not say.
    godot_minor: Option<u32>,
    /// The project folder, where `res://` points.
    pub root: PathBuf,
    pub settings: Settings,
    names: HashMap<String, NameUse>,
    /// What `get("speed")` or the `speed = 3` of a scene may reach.
    names_in_data: HashSet<String>,
    /// For each string that the game compares or looks up, the scripts that do.
    tested_strings: HashMap<String, Vec<usize>>,
    /// The scripts that scenes, resources and `.cfg` files refer to.
    pub scene_references: HashSet<String>,
    /// Every other file of the folder, unread.
    pub other_files: Vec<PathBuf>,
    /// The scripts that these files refer to. Read by the first rule that needs it: a project where
    /// every script is used never pays for it.
    pub other_references: OnceLock<HashSet<String>>,
    /// Computed by the first rule that needs it, once for all files.
    pub reachability: OnceLock<Reachability>,
    /// The scripts that only tests extend, for `only-used-by-tests`.
    pub test_bases: OnceLock<HashSet<String>>,
    pub scenes: Scenes,
    /// The scripts that `.tres` resources refer to: code may put them on a node.
    pub resource_references: HashSet<String>,
    pub unread: Unread,
    /// Some file could not be read, or an extension adds classes: a class nobody declares may exist.
    pub incomplete: bool,
    /// The wrong ids written in scenes, resources and `project.godot`, for `invalid-uid`.
    pub bad_uids: Vec<invalid_uid::Use>,
    pub uid_alerts: OnceLock<Vec<invalid_uid::Alert>>,
    /// Script path by uid, from the `.uid` files.
    uids: OnceLock<HashMap<String, String>>,
    /// The text of `project.godot`.
    pub godot_file: String,
    /// The paths of the scripts and of the text files, for `file_paths`.
    text_paths: Vec<String>,
    file_paths: OnceLock<HashMap<String, Vec<String>>>,
    pub node_users: OnceLock<missing_node_path::Users>,
    pub missing_methods: OnceLock<Vec<missing_signal_method::Missing>>,
    /// For `duplicated-block`, by path.
    pub copies: OnceLock<HashMap<String, Vec<Copied>>>,
}

/// What is in the project and was not read, though Godot loads it.
#[derive(PartialEq, Eq)]
pub enum Unread {
    Nothing,
    /// A `.scn`, which may use any script.
    BinaryScene,
    /// A link to a folder, which may hold anything, classes included.
    LinkedFolder,
}

/// What a script extends.
pub enum Base<'a> {
    Engine,
    Script(&'a Script),
    Unknown,
}

/// The minor version of Godot 4 that `project.godot` asks for.
pub fn godot_minor(text: &str) -> Option<u32> {
    // `config/features=PackedStringArray("4.3", "Mobile")`
    text.lines()
        .filter(|line| line.starts_with("config/features="))
        .flat_map(|line| line.split('"'))
        .find_map(|feature| feature.strip_prefix("4.")?.parse().ok())
}

impl Project {
    /// `files`: path and text of each `.tscn`, `.tres`, `.cfg` and of `project.godot`.
    pub fn new(
        mut scripts: Vec<Script>,
        files: &[(String, String)],
        other_files: Vec<PathBuf>,
        root: PathBuf,
        settings: Settings,
    ) -> Self {
        scripts.sort_by(|a, b| a.path.cmp(&b.path));
        let mut names: HashMap<String, NameUse> = HashMap::new();
        let mut tested_strings: HashMap<String, Vec<usize>> = HashMap::new();
        let texts = || files.iter().map(|(_, text)| text);
        let scene_lines = texts().flat_map(|text| text.lines());
        let mut names_in_data: HashSet<String> = scene_lines
            .filter_map(|line| Some(line.split_once(" = ")?.0.to_string()))
            .collect();
        let godot_minor = settings.godot_minor.or_else(|| {
            let root = files.iter().find(|(path, _)| path == "project.godot");
            root.and_then(|(_, text)| godot_minor(text))
        });
        for (script_index, script) in scripts.iter_mut().enumerate() {
            if !script.is_test {
                for text in script.strings.drain(..) {
                    tested_strings.entry(text).or_default().push(script_index);
                }
            }
            names_in_data.extend(script.quoted_names.drain());
            for (name, in_code, in_strings) in script.mentions.drain(..) {
                let mentions = &mut names.entry(name).or_default().mentions;
                if script.is_test {
                    mentions.test_code += in_code;
                    mentions.test_strings += in_strings;
                } else {
                    mentions.code += in_code;
                    mentions.strings += in_strings;
                }
            }
            for (index, declaration) in script.declarations.iter().enumerate() {
                if let Some(name) = names.get_mut(&declaration.name) {
                    name.declarations.push((script_index, index));
                }
            }
        }
        for word in texts().flat_map(|text| words(text)) {
            // No rule asks about a word that scripts never write.
            if let Some(name) = names.get_mut(word) {
                name.mentions.scenes += 1;
            }
        }
        count_table_names(&other_files, &mut names);
        let scene_references = texts()
            .flat_map(|text| unused_script::referenced(text))
            .collect();
        let incomplete = other_files
            .iter()
            .any(|f| f.extension().is_some_and(|e| e == "gdextension"));
        let has_extension =
            |path: &Path, wanted: &str| path.extension().is_some_and(|e| e == wanted);
        let resources = files
            .iter()
            .filter(|(path, _)| has_extension(Path::new(path), "tres"));
        Self {
            resource_references: resources
                .flat_map(|(_, text)| unused_script::referenced(text))
                .collect(),
            unread: if other_files.iter().any(|f| has_extension(f, "scn")) {
                Unread::BinaryScene
            } else {
                Unread::Nothing
            },
            scenes: Scenes::new(files),
            incomplete,
            bad_uids: files
                .iter()
                .filter(|_| settings.is_enabled(invalid_uid::RULE.name))
                .flat_map(|(path, text)| invalid_uid::in_text(path, text))
                .collect(),
            uid_alerts: OnceLock::new(),
            uids: OnceLock::new(),
            missing_methods: OnceLock::new(),
            node_users: OnceLock::new(),
            copies: OnceLock::new(),
            godot_file: files
                .iter()
                .find(|(path, _)| path == "project.godot")
                .map(|(_, text)| text.clone())
                .unwrap_or_default(),
            text_paths: files.iter().map(|(path, _)| path.clone()).collect(),
            file_paths: OnceLock::new(),
            scripts,
            godot_minor,
            root,
            settings,
            names,
            names_in_data,
            tested_strings,
            scene_references,
            other_files,
            other_references: OnceLock::new(),
            reachability: OnceLock::new(),
            test_bases: OnceLock::new(),
        }
    }

    /// The script at this path, written like `Context::file`.
    pub fn script(&self, path: &str) -> Option<&Script> {
        let index = self
            .scripts
            .binary_search_by(|s| s.path.as_str().cmp(path))
            .ok()?;
        self.scripts.get(index)
    }

    /// The files that were seen, by their path in lowercase: what a system that ignores case
    /// takes for one file, with the same answer on every system.
    pub fn file_paths(&self) -> &HashMap<String, Vec<String>> {
        self.file_paths.get_or_init(|| {
            let scripts = self.scripts.iter().map(|s| s.path.clone());
            let others = self.other_files.iter().filter_map(|path| {
                let path = path.strip_prefix(&self.root).ok()?;
                let parts: Vec<_> = path.iter().map(|p| p.to_string_lossy()).collect();
                Some(parts.join("/"))
            });
            let mut paths: HashMap<String, Vec<String>> = HashMap::new();
            for path in scripts.chain(self.text_paths.iter().cloned()).chain(others) {
                paths.entry(path.to_lowercase()).or_default().push(path);
            }
            paths
        })
    }

    /// The uid written next to this script.
    pub fn uid_of(&self, script: &str) -> Option<String> {
        let text = fs::read_to_string(self.root.join(format!("{script}.uid"))).ok()?;
        Some(text.trim().to_string())
    }

    /// The script an external file is, by its path or else its uid.
    /// Like Godot, which follows the uid: the path may be the old one of a moved script.
    pub fn script_at(&self, external: &External) -> Option<&Script> {
        let Some(uid) = &external.uid else {
            return self.script(&external.path);
        };
        let uids = self.uids.get_or_init(|| {
            let scripts = self.scripts.iter();
            scripts
                .filter_map(|s| Some((self.uid_of(&s.path)?, s.path.clone())))
                .collect()
        });
        if let Some(path) = uids.get(uid) {
            return self.script(path);
        }
        // The path is only good enough for a script without a uid of its own.
        let script = self.script(&external.path)?;
        self.uid_of(&script.path).is_none().then_some(script)
    }

    /// What the script or scene at `from` extends, written `extends`.
    pub fn base_of(&self, from: &str, extends: Option<&str>) -> Base<'_> {
        let Some(extends) = extends else {
            return Base::Engine;
        };
        let is_path = extends.starts_with("res://")
            || Path::new(extends).extension().is_some_and(|e| e == "gd");
        let found = if is_path {
            self.script(&scene::project_path(from, extends))
        } else {
            let named = |s: &&Script| s.class_name.as_deref() == Some(extends);
            self.scripts.iter().find(named)
        };
        if let Some(script) = found {
            return Base::Script(script);
        }
        let is_class = |(_, d): (_, &Declaration)| d.kind == Kind::Class;
        if is_path || self.incomplete || self.declarations_of(extends).any(is_class) {
            Base::Unknown
        } else {
            Base::Engine
        }
    }

    /// The names set in a section of `project.godot`, such as `[input]`, with their values. Reads
    /// the file.
    pub fn section(&self, header: &str) -> Vec<(String, String)> {
        let text = fs::read_to_string(self.root.join("project.godot")).unwrap_or_default();
        text.lines()
            .skip_while(|l| l.trim() != header)
            .skip(1)
            .take_while(|l| !l.starts_with('['))
            .filter_map(|l| l.split_once('='))
            .map(|(name, value)| {
                let name = name.trim().trim_matches('"');
                (name.to_string(), value.to_string())
            })
            .collect()
    }

    /// Zero everywhere for a name that scripts never write.
    pub fn mentions(&self, name: &str) -> Mentions {
        self.names.get(name).map(|n| n.mentions).unwrap_or_default()
    }

    /// This string is written in a script, or is set by a scene.
    pub fn is_in_data(&self, text: &str) -> bool {
        self.names_in_data.contains(text)
    }

    /// Another class has a member of this name, and `shape.name` may read either: both extend the
    /// same class of the project, or are in the same file.
    pub fn is_shared(&self, script: &Script, member: &Declaration) -> bool {
        let parent = script.extends.as_ref();
        let is_class = |(_, d): (_, &Declaration)| d.kind == Kind::Class;
        let is_ours = parent.is_some_and(|p| self.declarations_of(p).any(is_class));
        self.declarations_of(&member.name).any(|(other, d)| {
            if other.path == script.path {
                d.parent != member.parent
            } else {
                is_ours
                    && other.extends.as_ref() == parent
                    && d.parent.is_none()
                    && member.parent.is_none()
            }
        })
    }

    /// The files of the game that compare or look up this string, sorted.
    pub fn files_testing(&self, text: &str) -> Vec<&str> {
        let scripts = self.tested_strings.get(text).into_iter().flatten();
        let scripts = scripts.filter_map(|&i| self.scripts.get(i));
        scripts.map(|s| s.path.as_str()).collect()
    }

    /// The project asks for an older Godot than 4.`minor`. Unknown: a recent one.
    pub fn is_before_4(&self, minor: u32) -> bool {
        self.godot_minor.is_some_and(|written| written < minor)
    }

    /// Every declaration of this name, with its script.
    pub fn declarations_of(&self, name: &str) -> impl Iterator<Item = (&Script, &Declaration)> {
        let places = self.names.get(name).map(|n| n.declarations.as_slice());
        places.unwrap_or_default().iter().filter_map(|&(s, d)| {
            let script = self.scripts.get(s)?;
            Some((script, script.declarations.get(d)?))
        })
    }

    /// A function of the project has this name, so a call may not reach the engine method.
    pub fn declares_function(&self, name: &str) -> bool {
        self.declarations_of(name)
            .any(|(_, d)| d.kind == Kind::Function)
    }

    /// The function of this name in the closest script of the project that this one extends.
    pub fn overridden(&self, path: &str, function: &str) -> Option<&Declaration> {
        let mut script = self.script(path)?;
        // Two scripts that extend each other do not load, but must not hang.
        for _ in 0..self.scripts.len() {
            let parent = script.extends.as_deref()?;
            script = if let Some(path) = parent.strip_prefix("res://") {
                self.script(path)?
            } else {
                let mut classes = self.declarations_of(parent);
                let is_class = |d: &Declaration| d.kind == Kind::Class && d.parent.is_none();
                classes.find(|(_, d)| is_class(d))?.0
            };
            let mut functions = script.declarations.iter();
            let found = functions
                .find(|d| d.kind == Kind::Function && d.parent.is_none() && d.name == function);
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// The type that every function of this name returns, `None` when they differ.
    pub fn return_type(&self, function: &str) -> Option<&str> {
        let mut types = self
            .declarations_of(function)
            .filter(|(_, d)| d.kind == Kind::Function)
            .map(|(_, d)| d.declared_type.as_deref());
        let first = types.next()?;
        types.all(|t| t == first).then_some(first)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project;

    #[test]
    fn declarations_of_a_file() {
        let p = project(&[(
            "a.gd",
            "class_name A\nextends Node\n\nsignal s\nconst X := \"v\"\nconst Y: Array[int] = [1,2]\n\
             @export var e: int\nvar v\nenum { ALONE }\nenum Place { HERE }\n\n\
             func f() -> Array[Unit]:\n\tvar local\n\nclass B:\n\tfunc g():\n\t\tpass\n",
        )]);
        let script = p.script("a.gd").unwrap();
        let constants = [("X", "\"v\""), ("Y", "[ 1 , 2 ]")];
        assert_eq!(
            script.constants,
            constants.map(|(n, v)| (n.to_string(), v.to_string()))
        );
        let found: Vec<_> = script
            .declarations
            .iter()
            .map(|d| {
                let declared_type = d.declared_type.as_deref().unwrap_or("");
                let parent = d.parent.as_deref().unwrap_or("");
                (d.name.as_str(), d.kind, parent, declared_type, d.exported)
            })
            .collect();
        assert_eq!(
            found,
            [
                ("A", Kind::Class, "", "", false),
                ("s", Kind::Signal, "", "", false),
                ("X", Kind::Constant, "", "", false),
                ("Y", Kind::Constant, "", "Array[int]", false),
                ("e", Kind::Variable, "", "int", true),
                ("v", Kind::Variable, "", "", false),
                ("ALONE", Kind::EnumMember, "", "", false),
                ("Place", Kind::Enum, "", "", false),
                ("HERE", Kind::EnumMember, "Place", "", false),
                ("f", Kind::Function, "", "Array[Unit]", false),
                ("B", Kind::Class, "", "", false),
                ("g", Kind::Function, "B", "", false),
            ]
        );
        assert_eq!(script.declarations[0].offset, 11);
        assert!(p.script("b.gd").is_none());
    }

    #[test]
    fn return_type_of_functions_with_the_same_name() {
        let a =
            "func d() -> Unit:\n\tpass\n\nfunc e() -> Unit:\n\tpass\n\nfunc g() -> Unit:\n\tpass\n";
        let b =
            "func d() -> Unit:\n\tpass\n\nfunc e() -> City:\n\tpass\n\nfunc g():\n\tpass\nvar h\n";
        let p = project(&[("a.gd", a), ("b.gd", b)]);
        let types = ["d", "e", "g", "h", "unknown"].map(|n| p.return_type(n));
        assert_eq!(types, [Some("Unit"), None, None, None, None]);
        assert!(p.declares_function("e") && !p.declares_function("h"));
        let places: Vec<_> = p
            .declarations_of("e")
            .map(|(s, d)| (s.path.as_str(), d.offset))
            .collect();
        assert_eq!(places, [("a.gd", 30), ("b.gd", 30)]);
    }

    #[test]
    fn mentions_by_origin() {
        let p = project(&[
            ("a.gd", "func f():\n\tf()\n\tb.g(\"see f\")\n"),
            ("b.gd", "func g():\n\ta.f()\n\t# f\n"),
            ("test_a.gd", "func h():\n\ta.f()\n\ta.f()\n\tx(\"f\")\n"),
            ("x.tscn", "[connection signal=\"s\" method=\"f\"]\n"),
        ]);
        let expected = Mentions {
            code: 1,
            strings: 1,
            test_code: 2,
            test_strings: 1,
            scenes: 1,
        };
        assert_eq!(p.mentions("f"), expected);
        assert_eq!(p.mentions("h"), Mentions::default());
        assert_eq!(p.mentions("unknown"), Mentions::default());
    }

    /// Godot accepts these keywords and constants as names.
    #[test]
    fn mentions_of_a_name_that_is_also_a_keyword() {
        let names = ["match", "when", "PI", "TAU", "INF", "NAN"];
        for name in names {
            let source = format!("func {name}():\n\tpass\n\nfunc f():\n\tself.{name}()\n");
            let p = project(&[("a.gd", &source)]);
            assert_eq!(p.mentions(name).code, 1, "{name}");
            assert!(p.declares_function(name), "{name}");
        }
    }
}
