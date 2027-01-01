//! What the rules need from each `.tscn`, and how a node path resolves across scenes. Anything that
//! cannot be read for sure is `Unknown`, which keeps the rules quiet.

use std::collections::{BTreeMap, HashMap};

use gdsyntax::resource::{self, AstNode, Value};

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

/// `None` for a file Godot would not load.
fn parse(path: &str, text: &str) -> Option<Scene> {
    let tree = resource::parse(text);
    if !tree.errors().is_empty() {
        return None;
    }
    let mut scene = Scene {
        path: path.to_string(),
        uid: None,
        nodes: BTreeMap::new(),
        connections: Vec::new(),
    };
    let mut externals = HashMap::new();
    let mut built_in = HashMap::new();
    let id = |v: Option<Value>| {
        let v = v?;
        v.as_str().or_else(|| v.as_int().map(|id| id.to_string()))
    };
    for section in tree.file().sections() {
        let field = |name| section.field_str(name);
        match section.name()?.as_str() {
            "gd_scene" => scene.uid = field("uid"),
            "ext_resource" => {
                let id = id(section.field("id"))?;
                let external = External {
                    path: project_path(path, &field("path").unwrap_or_default()),
                    uid: field("uid"),
                };
                externals.insert(id, external);
            }
            "sub_resource" => {
                if field("type").as_deref() == Some("GDScript")
                    && let Some(source) = section.property("script/source")
                {
                    built_in.insert(id(section.field("id"))?, source.as_str()?);
                }
            }
            "node" => {
                let name = field("name")?;
                let node_path = match field("parent") {
                    None => ".".to_string(),
                    Some(parent) => join(&parent, &name)?,
                };
                let script = section.property("script").map(|v| {
                    if let Some(id) = v.ext_resource_id() {
                        externals
                            .get(&id)
                            .map_or(Attached::Unknown, |e: &External| Attached::File(e.clone()))
                    } else if let Some(id) = v.sub_resource_id() {
                        built_in
                            .get(&id)
                            .map_or(Attached::Unknown, |s| Attached::BuiltIn(s.clone()))
                    } else if v.is_null() {
                        Attached::None
                    } else {
                        Attached::Unknown
                    }
                });
                let instance = section.field("instance").map(|v| {
                    let external = v.ext_resource_id().and_then(|id| externals.get(&id));
                    external.cloned().unwrap_or_default()
                });
                let node = Node {
                    script,
                    instance,
                    placeholder: section.field("instance_placeholder").is_some(),
                    typed: section.field("type").is_some(),
                };
                scene.nodes.insert(node_path, node);
            }
            "connection" => {
                let start = section.header()?.syntax().text_range().start();
                scene.connections.push(Connection {
                    signal: field("signal")?,
                    to: field("to")?,
                    method: field("method")?,
                    line: tree.position(start.into()).line,
                });
            }
            _ => {}
        }
    }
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
        for (path, text) in files.iter().filter(|(path, _)| is_scene(path)) {
            // An unreadable scene is not there: what instances it stays quiet.
            scenes.list.extend(parse(path, text));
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
}
