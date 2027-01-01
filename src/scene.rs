//! What the rules need from each `.tscn`, and how a node path resolves across scenes. Anything that
//! cannot be read for sure is `Unknown`, which keeps the rules quiet.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// A file named by `[ext_resource]`: Godot finds it by its uid, or else by its path.
#[derive(Debug, Clone, Default)]
pub struct External {
    /// Relative to the project folder.
    pub path: String,
    pub uid: Option<String>,
}

/// The `script` property of a node.
#[derive(Debug)]
pub enum Attached {
    File(External),
    /// The code of a script written in the scene.
    BuiltIn(String),
    /// `script = null`, or something gdrigor does not know.
    None,
    Unknown,
}

#[derive(Debug, Default)]
pub struct Node {
    pub script: Option<Attached>,
    pub instance: Option<External>,
    placeholder: bool,
    /// Has a `type`: a node of this scene, not a change to a node of an instance.
    typed: bool,
    unique: bool,
}

#[derive(Debug)]
pub struct Connection {
    pub signal: String,
    /// The node path of the receiver, from the root of the scene.
    pub to: String,
    pub method: String,
    pub line: usize,
}

#[derive(Debug)]
pub struct Scene {
    pub path: String,
    uid: Option<String>,
    /// The name of the root node.
    pub root: String,
    /// The scripts the scene loads without putting them on a node.
    pub loose_scripts: Vec<External>,
    /// By path from the root, which is `.`.
    pub nodes: BTreeMap<String, Node>,
    pub connections: Vec<Connection>,
}

/// `res://a.gd`, or a path relative to the folder of `from`.
pub fn project_path(from: &str, written: &str) -> String {
    if let Some(path) = written.strip_prefix("res://") {
        return path.to_string();
    }
    if written.starts_with("uid://") {
        return written.to_string();
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in written.split('/') {
        match part {
            ".." => drop(parts.pop()),
            "." | "" => {}
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// `base` then `path`, both node paths. `None` above the root of the scene.
pub fn join(base: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| *p != ".").collect();
    for part in path.split('/') {
        match part {
            ".." => {
                parts.pop()?;
            }
            "." | "" => {}
            _ => parts.push(part),
        }
    }
    Some(if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    })
}

/// `parse` for each file, on every core: a large game has megabytes of scenes, and the other threads
/// wait for them.
fn parse_all(files: &[&(String, String)]) -> Vec<Option<Scene>> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut parsed = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some((path, text)) = files.get(index) else {
                return parsed;
            };
            parsed.push((index, parse(path, text)));
        }
    };
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    // A thread costs more than a few scenes.
    let count = cores.min(files.len().div_ceil(32));
    let mut parsed: Vec<_> = thread::scope(|scope| {
        let workers: Vec<_> = (0..count).map(|_| scope.spawn(work)).collect();
        let done = |w: thread::ScopedJoinHandle<_>| {
            w.join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        };
        workers.into_iter().flat_map(done).collect()
    });
    parsed.sort_by_key(|(index, _)| *index);
    parsed.into_iter().map(|(_, scene)| scene).collect()
}

/// The brackets and the strings left open in a text.
#[derive(Default)]
struct Open {
    depth: u32,
    quoted: bool,
    escaped: bool,
}

impl Open {
    fn read(&mut self, byte: u8) {
        if self.quoted {
            self.quoted = self.escaped || byte != b'"';
            self.escaped = !self.escaped && byte == b'\\';
            return;
        }
        match byte {
            b'"' => self.quoted = true,
            b'[' | b'(' | b'{' => self.depth += 1,
            b']' | b')' | b'}' => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
    }

    fn is_closed(&self) -> bool {
        self.depth == 0 && !self.quoted
    }
}

/// The tags, and the few properties the rules read, each with its line: most of a scene is tiles,
/// meshes and positions, which are only skipped. `None` when a string or a bracket stays open.
fn statements(text: &str) -> Option<Vec<(usize, &str)>> {
    let text = text.trim_start_matches('\u{feff}');
    let mut found = Vec::new();
    let mut open = Open::default();
    let (mut start, mut end, mut first_line) = (0, 0, 1);
    for (number, line) in (1..).zip(text.split_inclusive('\n')) {
        if open.is_closed() {
            (start, first_line) = (end, number);
        }
        end += line.len();
        // A comment may hold a quote.
        if !(open.is_closed() && line.trim_start().starts_with(';')) {
            line.bytes().for_each(|byte| open.read(byte));
        }
        if open.is_closed() {
            let statement = text.get(start..end)?.trim();
            let wanted = ["[", "script", "unique_name_in_owner"];
            if wanted.iter().any(|w| statement.starts_with(w)) {
                found.push((first_line, statement));
            }
        }
    }
    open.is_closed().then_some(found)
}

/// The tag and the `name=value` fields of `[tag name=value ...]`.
fn header(statement: &str) -> Option<(&str, HashMap<&str, &str>)> {
    let inside = statement.strip_prefix('[')?.strip_suffix(']')?;
    let (tag, mut rest) = inside.split_once(' ').unwrap_or((inside, ""));
    let mut fields = HashMap::new();
    while let Some((name, after)) = rest.split_once('=') {
        let mut open = Open::default();
        let end = after.bytes().position(|byte| {
            let ends = open.is_closed() && byte.is_ascii_whitespace();
            open.read(byte);
            ends
        });
        let (value, next) = after.split_at_checked(end.unwrap_or(after.len()))?;
        fields.insert(name.trim(), value);
        rest = next;
    }
    Some((tag, fields))
}

/// The text of `"a \"b\""` or `&"name"`.
fn string(value: &str) -> Option<String> {
    let value = value.strip_prefix('&').unwrap_or(value);
    let inside = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut text = String::with_capacity(inside.len());
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        text.push(match c {
            '\\' => match chars.next()? {
                'n' => '\n',
                't' => '\t',
                other => other,
            },
            c => c,
        });
    }
    Some(text)
}

/// The id of `ExtResource("1_a")`, or of `ExtResource( 1 )` before Godot 4.
fn reference<'a>(value: &'a str, kind: &str) -> Option<&'a str> {
    let inside = value.strip_prefix(kind)?.strip_prefix('(')?;
    Some(inside.strip_suffix(')')?.trim().trim_matches('"'))
}

/// `None` for a file that is cut or broken.
fn parse(path: &str, text: &str) -> Option<Scene> {
    let mut scene = Scene {
        path: path.to_string(),
        uid: None,
        root: String::new(),
        loose_scripts: Vec::new(),
        nodes: BTreeMap::new(),
        connections: Vec::new(),
    };
    let mut externals: HashMap<&str, External> = HashMap::new();
    let mut scripts = Vec::new();
    let mut built_in: HashMap<&str, String> = HashMap::new();
    // The sub-resource or the node that the next properties belong to.
    let (mut sub_resource, mut node_path) = (None, None);
    for (line, statement) in statements(text)? {
        if !statement.starts_with('[') {
            let (key, value) = statement.split_once('=')?;
            let (key, value) = (key.trim_end(), value.trim_start());
            if key == "script/source"
                && let Some(id) = sub_resource
            {
                built_in.insert(id, string(value)?);
            }
            let node = node_path.as_ref().and_then(|p| scene.nodes.get_mut(p));
            let Some(node) = node else { continue };
            if key == "unique_name_in_owner" {
                node.unique = value == "true";
            } else if key == "script" {
                node.script = Some(if let Some(id) = reference(value, "ExtResource") {
                    scripts.retain(|s| *s != id);
                    let external = externals.get(id).cloned();
                    external.map_or(Attached::Unknown, Attached::File)
                } else if let Some(id) = reference(value, "SubResource") {
                    let source = built_in.get(id).cloned();
                    source.map_or(Attached::Unknown, Attached::BuiltIn)
                } else if value == "null" {
                    Attached::None
                } else {
                    Attached::Unknown
                });
            }
            continue;
        }
        let (tag, fields) = header(statement)?;
        let field = |name: &str| fields.get(name).copied();
        let text = |name| field(name).and_then(string);
        // Godot 3 wrote ids as numbers.
        let id = field("id").map(|id| id.trim_matches('"'));
        (sub_resource, node_path) = (None, None);
        match tag {
            "gd_scene" => scene.uid = text("uid"),
            "ext_resource" => {
                let id = id?;
                let external = External {
                    path: project_path(path, &text("path").unwrap_or_default()),
                    uid: text("uid"),
                };
                if text("type").is_some_and(|t| t.ends_with("Script")) {
                    scripts.push(id);
                }
                externals.insert(id, external);
            }
            "sub_resource" => {
                sub_resource = id.filter(|_| text("type").as_deref() == Some("GDScript"));
            }
            "node" => {
                let name = text("name")?;
                let below = if let Some(parent) = text("parent") {
                    join(&parent, &name)?
                } else {
                    scene.root = name;
                    ".".to_string()
                };
                let instance = field("instance").map(|value| {
                    let id = reference(value, "ExtResource");
                    id.and_then(|id| externals.get(id))
                        .cloned()
                        .unwrap_or_default()
                });
                let node = Node {
                    instance,
                    placeholder: field("instance_placeholder").is_some(),
                    typed: field("type").is_some(),
                    ..Node::default()
                };
                // Deeper than any game: looking up its paths would take seconds.
                if below.len() > 4096 {
                    return None;
                }
                scene.nodes.insert(below.clone(), node);
                node_path = Some(below);
            }
            "connection" => scene.connections.push(Connection {
                signal: text("signal")?,
                to: text("to")?,
                method: text("method")?,
                line,
            }),
            _ => {}
        }
    }
    let loose = scripts.iter().filter_map(|id| externals.get(id));
    scene.loose_scripts = loose.cloned().collect();
    Some(scene)
}

/// What is at a node path.
pub enum Found<'a> {
    Unknown,
    Absent,
    /// The node is there, with its script.
    Node(Option<&'a Attached>),
}

/// Deeper, scenes instance each other in a loop.
const MAX_DEPTH: usize = 32;

#[derive(Default)]
pub struct Scenes {
    /// Sorted by path.
    pub list: Vec<Scene>,
    /// The text of the scenes that cannot be parsed.
    pub unreadable: Vec<String>,
    by_uid: HashMap<String, usize>,
}

impl Scenes {
    /// `files`: path and text of each text file, of which the `.tscn` are read.
    pub fn new(files: &[(String, String)]) -> Self {
        let mut scenes = Self::default();
        let is_scene = |path: &str| {
            std::path::Path::new(path)
                .extension()
                .is_some_and(|e| e == "tscn")
        };
        let files: Vec<_> = files.iter().filter(|(path, _)| is_scene(path)).collect();
        for ((_, text), parsed) in files.iter().zip(parse_all(&files)) {
            match parsed {
                Some(scene) => scenes.list.push(scene),
                None => scenes.unreadable.push(text.clone()),
            }
        }
        scenes.list.sort_by(|a, b| a.path.cmp(&b.path));
        let uids = scenes.list.iter().enumerate();
        scenes.by_uid = uids
            .filter_map(|(i, s)| Some((s.uid.clone()?, i)))
            .collect();
        scenes
    }

    /// The scene an external file is, if it was read.
    pub fn index(&self, external: &External) -> Option<usize> {
        let by_uid = external.uid.as_ref().and_then(|u| self.by_uid.get(u));
        by_uid.copied().or_else(|| {
            let by_path = |s: &Scene| s.path.as_str().cmp(external.path.as_str());
            self.list.binary_search_by(by_path).ok()
        })
    }

    pub fn find(&self, scene: usize, path: &str) -> Found<'_> {
        self.find_below(scene, path, 0)
    }

    fn find_below(&self, scene: usize, path: &str, depth: usize) -> Found<'_> {
        let Some(scene) = self.list.get(scene).filter(|_| depth < MAX_DEPTH) else {
            return Found::Unknown;
        };
        let inside = |external: &External, rest: &str| {
            self.index(external)
                .map_or(Found::Unknown, |s| self.find_below(s, rest, depth + 1))
        };
        let node = scene.nodes.get(path);
        if let Some(node) = node {
            if let Some(script) = &node.script {
                return Found::Node(Some(script));
            }
            if node.placeholder {
                return Found::Unknown;
            }
            if let Some(instance) = &node.instance {
                return inside(instance, ".");
            }
            if node.typed {
                return Found::Node(None);
            }
        }
        // A node of an instance: ask the closest one above, the root for an inherited scene.
        let mut above = path;
        while above != "." {
            above = above.rsplit_once('/').map_or(".", |(parent, _)| parent);
            let Some(parent) = scene.nodes.get(above) else {
                continue;
            };
            if parent.placeholder {
                return Found::Unknown;
            }
            if let Some(instance) = &parent.instance {
                let rest = path.strip_prefix(above).unwrap_or(path);
                return inside(instance, rest.trim_start_matches('/'));
            }
        }
        // A change to a node that gdrigor does not see.
        if node.is_some() {
            Found::Unknown
        } else {
            Found::Absent
        }
    }

    /// The path of `%name` for the script of `node`: in its scene, then in what the scene
    /// inherits and what the node and its parents instance. `Err` when a part cannot be read.
    pub fn unique(&self, scene: usize, node: &str, name: &str) -> Result<Option<String>, ()> {
        self.unique_below(scene, node, name, 0)
    }

    fn unique_below(
        &self,
        scene: usize,
        node: &str,
        name: &str,
        depth: usize,
    ) -> Result<Option<String>, ()> {
        let scene = self
            .list
            .get(scene)
            .filter(|_| depth < MAX_DEPTH)
            .ok_or(())?;
        let named =
            |(path, node): &(&String, &Node)| node.unique && path.rsplit('/').next() == Some(name);
        if let Some((path, _)) = scene.nodes.iter().find(named) {
            return Ok(Some(path.clone()));
        }
        let mut above = node;
        loop {
            let instance = scene.nodes.get(above).and_then(|n| n.instance.as_ref());
            if let Some(instance) = instance {
                let rest = if above == "." {
                    node
                } else {
                    node.strip_prefix(above).unwrap_or_default()
                };
                let rest = rest.trim_start_matches('/');
                let rest = if rest.is_empty() { "." } else { rest };
                let inner = self.index(instance).ok_or(())?;
                if let Some(found) = self.unique_below(inner, rest, name, depth + 1)? {
                    return Ok(join(above, &found));
                }
            }
            if above == "." {
                return Ok(None);
            }
            above = above.rsplit_once('/').map_or(".", |(parent, _)| parent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_rules_need() {
        let text = "\u{feff}[gd_scene format=3 uid=\"uid://s\"]\r\n; a \"comment\r\n\
            [ext_resource type=\"Script\" path=\"res://a.gd\" id=1]\r\n\
            [node name=\"A \\\"b\\\"\" type=\"Node\" groups=[\"x y]\"]]\r\nscript = ExtResource( 1 )\r\n\
            metadata/x = {\r\n\"[node name=\": 1\r\n}\r\n[editable path=\".\"]\r\n\
            [connection signal=\"s\" from=\".\" to=\".\" method=\"_on_s\"]\r\n";
        let scene = parse("b.tscn", text).unwrap();
        assert_eq!(
            (scene.uid.as_deref(), scene.root.as_str()),
            (Some("uid://s"), "A \"b\"")
        );
        let script = scene.nodes["."].script.as_ref();
        assert!(matches!(script, Some(Attached::File(e)) if e.path == "a.gd"));
        assert_eq!((scene.nodes.len(), scene.connections[0].line), (1, 10));
        assert!(parse("b.tscn", "[gd_scene\n").is_none());
        assert!(parse("b.tscn", "a = \"\n").is_none());
    }
}
