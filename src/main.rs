//! `gdrigor [FOLDER] [--strict] [--disable rule,rule] [--fix | --add-ignores [rule,rule]]
//! [--format text|github|json]`: always the whole
//! project. `--explain RULE` only prints what a rule is about, `--show-settings` what would run.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::{ErrorKind, Write};
use std::num::NonZero;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{Scope, ScopedJoinHandle};
use std::time::Instant;
use std::{env, fs, thread};

use gdsyntax::{Position, SyntaxTree};

mod add_ignores;
mod context;
mod explain;
mod fix;
#[cfg(test)]
mod fuzz;
mod index;
mod output;
mod project;
mod rules;
mod scene;
mod settings;
mod show_settings;
mod suppression;
#[cfg(test)]
mod testing;

use context::Context;
use index::Index;
use output::Format;
use project::{Project, Script, Unread};
use rules::{Diagnostic, READ_ERROR, Rule};
use settings::Settings;

const HELP: &str = "\
usage: gdrigor [FOLDER] [options]

Lints the Godot project in FOLDER, the current folder by default.

  --strict                   also typing, naming, style and size
  --disable rule,family      turn rules off
  --fix                      correct what has only one safe answer
  --add-ignores [rule,rule]  silence today's alerts with comments
  --format text|github|json  how alerts are written
  --explain RULE             print what a rule is about
  --show-settings            print which rules run, and why
  -V, --version              print the version
  -h, --help                 print this help

Exit codes: 0 no alert, 1 alerts, 2 it could not do its job.";

const TRY_HELP: &str = "try `gdrigor --help`";

struct Report {
    files: usize,
    /// Files or folders that could not be read or parsed.
    errors: usize,
    silenced: usize,
    /// The files `--fix` or `--add-ignores` wrote, with how many alerts each one lost.
    changed: Vec<(String, usize)>,
    diagnostics: Vec<Diagnostic>,
}

impl Report {
    fn code(&self) -> u8 {
        if self.errors > 0 || self.files == 0 {
            2
        } else {
            u8::from(!self.diagnostics.is_empty())
        }
    }
}

struct SourceFile {
    path: PathBuf,
    /// Relative to the project folder, with `/` on every system.
    relative: String,
    size: u64,
    /// Read instead of the disk: `--add-ignores` tries a text before writing it.
    text: Option<String>,
    /// Read for what it declares, never judged: an add-on in `addons`.
    excluded: bool,
}

/// What the project folder contains.
#[derive(Default)]
struct Sources {
    /// The `.gd` files, largest first.
    files: Vec<SourceFile>,
    /// Path and text of each `.tscn`, `.tres`, `.cfg` and of `project.godot`.
    scenes: Vec<(String, String)>,
    /// The other files, except translations and prose, which name a script without using it.
    others: Vec<PathBuf>,
    unreadable: Vec<Diagnostic>,
    /// A link to a folder, which is not walked.
    linked_folder: bool,
    settings: Settings,
}

struct Cli {
    folder: PathBuf,
    settings: Settings,
    active: Vec<&'static Rule>,
    add_ignores: bool,
    fix: bool,
    show_settings: bool,
    format: Format,
}

/// Writes the output. `false` when it could not: a closed one (`| head`) is not a failure, a full
/// disk is.
fn print(mut out: impl Write, text: &str) -> bool {
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != ErrorKind::BrokenPipe => {
            let _ = writeln!(std::io::stderr(), "cannot write the output: {e}");
            false
        }
        _ => true,
    }
}

/// The code of a run that only prints.
fn printed(text: &str) -> ExitCode {
    if print(std::io::stdout().lock(), text) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    }
}

/// Room for the deepest code gdsyntax accepts: Windows gives the main thread only 1 MB.
const STACK: usize = 16 * 1024 * 1024;

/// Like `scope.spawn`, with enough stack to read deeply nested code.
#[expect(
    clippy::expect_used,
    reason = "`scope.spawn` panics too when no thread can start"
)]
fn spawn_deep<'scope, T: Send + 'scope>(
    scope: &'scope Scope<'scope, '_>,
    f: impl FnOnce() -> T + Send + 'scope,
) -> ScopedJoinHandle<'scope, T> {
    thread::Builder::new()
        .stack_size(STACK)
        .spawn_scoped(scope, f)
        .expect("cannot start a thread")
}

fn with_deep_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    thread::scope(|scope| {
        let result = spawn_deep(scope, f).join();
        result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn main() -> ExitCode {
    with_deep_stack(lint)
}

fn lint() -> ExitCode {
    let started = Instant::now();
    if let Some(answer) = about(env::args_os().skip(1)) {
        return printed(&format!("{answer}\n"));
    }
    if env::args_os().len() <= 3 && env::args_os().nth(1).is_some_and(|a| a == "--explain") {
        return explain_rule(env::args_os().nth(2).as_deref());
    }
    let cli = match arguments(env::args_os().skip(1)) {
        Ok(cli) => cli,
        Err(message) => {
            // `eprintln!` panics when stderr is closed.
            let _ = writeln!(std::io::stderr(), "{message}\n{TRY_HELP}");
            return ExitCode::from(2);
        }
    };
    if cli.show_settings {
        let sources = Sources::read(&cli.folder, cli.settings.clone());
        let text = show_settings::show(&cli.folder, &cli.settings, &sources.paths());
        return printed(&text);
    }
    let mut sources = Sources::read(&cli.folder, cli.settings);
    let mut report = run(&cli.folder, &sources, &cli.active);
    let mut refusals = Vec::new();
    if cli.fix {
        refusals = fix::fix(&cli.folder, &mut sources, &cli.active, &mut report).1;
    }
    if cli.add_ignores {
        refusals = add_ignores::add_ignores(&cli.folder, &mut sources, &cli.active, &mut report);
    }

    let path = |d: &Diagnostic| {
        // From the current folder, so that editors and CI can open it.
        let path = if cli.folder == Path::new(".") {
            PathBuf::from(&d.file)
        } else {
            cli.folder.join(&d.file)
        };
        let path = path.display().to_string();
        match cli.format {
            Format::Text => path,
            // GitHub only finds a file by its path from the root, with `/`.
            Format::Github | Format::Json => {
                let path = if cfg!(windows) {
                    path.replace('\\', "/")
                } else {
                    path
                };
                path.strip_prefix("./").unwrap_or(&path).to_string()
            }
        }
    };
    let text = output::write(cli.format, &report.diagnostics, path);
    let is_written = print(std::io::stdout().lock(), &text);
    let mut stderr = std::io::stderr().lock();
    if report.files == 0 {
        let _ = writeln!(stderr, "no `.gd` file in {}", cli.folder.display());
    }
    for refusal in &refusals {
        let _ = writeln!(stderr, "left as is: {refusal}");
    }
    if cli.fix || cli.add_ignores {
        let _ = stderr.write_all(changes(&report.changed, cli.fix).as_bytes());
    }
    let millis = started.elapsed().as_millis();
    let _ = stderr.write_all(summary(&report, millis).as_bytes());
    ExitCode::from(if is_written { report.code() } else { 2 })
}

/// "1 file", "2 files".
fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// What `--fix` or `--add-ignores` wrote.
fn changes(changed: &[(String, usize)], is_fix: bool) -> String {
    let what = if is_fix { "fixed" } else { "silenced" };
    let mut text = String::new();
    let mut total = 0;
    for (file, n) in changed {
        let _ = writeln!(text, "changed {file}: {n} {what}");
        total += n;
    }
    let (files, alerts) = (count(changed.len(), "file"), count(total, "alert"));
    let _ = writeln!(text, "{files} changed, {alerts} {what}");
    text
}

/// What goes to stderr after the alerts: the counts, and what to do next.
fn summary(report: &Report, millis: u128) -> String {
    let mut text = format!(
        "{}, {}, {} hidden by ignore comments, {millis} ms\n",
        count(report.files, "file"),
        count(report.errors, "read error"),
        report.silenced
    );
    if report.diagnostics.is_empty() {
        return text;
    }
    let mut counts = BTreeMap::new();
    for d in &report.diagnostics {
        *counts.entry(d.rule).or_insert(0) += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    // Stable: rules with as many alerts stay in the order of their names.
    counts.sort_by_key(|(_, n)| Reverse(*n));
    let _ = writeln!(text, "{}:", count(report.diagnostics.len(), "alert"));
    for (rule, n) in counts {
        let _ = writeln!(text, "  {rule}: {n}");
    }
    // A file that cannot be read has no rule to explain, and stops `--add-ignores`.
    if report.errors == 0 {
        text += "next: `gdrigor --explain RULE` says why; `gdrigor --add-ignores` silences them all, \
            to start clean on an old project\n";
    }
    text
}

/// `--help` or `--version`, wherever it is on the line.
fn about(mut args: impl Iterator<Item = OsString>) -> Option<&'static str> {
    args.find_map(|arg| match arg.to_str() {
        Some("--version" | "-V") => Some(concat!("gdrigor ", env!("CARGO_PKG_VERSION"))),
        Some("--help" | "-h") => Some(HELP),
        _ => None,
    })
}

fn explain_rule(name: Option<&OsStr>) -> ExitCode {
    let Some(name) = name.map(OsStr::to_string_lossy) else {
        let _ = writeln!(
            std::io::stderr(),
            "`--explain` needs a rule name\n{TRY_HELP}"
        );
        return ExitCode::from(2);
    };
    if let Some(text) = explain::section(&name) {
        printed(&format!("{text}\n"))
    } else {
        let _ = writeln!(std::io::stderr(), "unknown rule: {name}\n{TRY_HELP}");
        ExitCode::from(2)
    }
}

fn arguments(args: impl Iterator<Item = OsString>) -> Result<Cli, String> {
    let mut args = args.peekable();
    let mut folder = None;
    let mut disabled = Vec::new();
    let mut strict = false;
    let mut add_ignores = None;
    let mut fix = false;
    let mut show_settings = false;
    let mut format = Format::default();
    while let Some(arg) = args.next() {
        // `--disable=x` reads as `--disable x`.
        let (name, mut value) = match arg.to_str().and_then(|a| a.split_once('=')) {
            Some((name, value)) if name.starts_with("--") => (name.into(), Some(value.into())),
            _ => (arg.clone(), None::<OsString>),
        };
        if name == "--disable" {
            let list = value.take().or_else(|| args.next());
            let list = list.ok_or("`--disable` needs rule names")?;
            disabled.extend(rule_names(&list, settings::is_known)?);
        } else if name == "--strict" {
            strict = true;
        } else if name == "--format" {
            let name = value.take().or_else(|| args.next());
            let name = name.and_then(|name| name.into_string().ok());
            format = name
                .and_then(|name| Format::parse(&name))
                .ok_or("`--format` takes `text`, `github` or `json`")?;
        } else if name == "--show-settings" {
            show_settings = true;
        } else if name == "--fix" {
            fix = true;
        } else if name == "--add-ignores" {
            // Its list is optional: an option or the folder may come next instead.
            let list = value.take().or_else(|| {
                args.next_if(|a| {
                    !a.as_encoded_bytes().starts_with(b"-") && (folder.is_some() || !is_project(a))
                })
            });
            let is_rule = |name: &str| rules::names().any(|n| n == name);
            add_ignores = Some(list.map(|l| rule_names(&l, is_rule)).transpose()?);
        } else if arg.as_encoded_bytes().starts_with(b"-") || folder.is_some() {
            return Err(format!("unexpected argument: {}", arg.to_string_lossy()));
        } else {
            folder = Some(PathBuf::from(arg));
        }
        if value.is_some() {
            return Err(format!("`{}` takes no value", name.to_string_lossy()));
        }
    }
    if fix && add_ignores.is_some() {
        return Err("`--fix` and `--add-ignores` go one at a time".to_string());
    }
    if show_settings && (fix || add_ignores.is_some()) {
        return Err("`--show-settings` changes nothing: run it alone".to_string());
    }
    let folder = folder.unwrap_or_else(|| PathBuf::from("."));
    if !folder.is_dir() {
        return Err(format!("not a folder: {}", folder.display()));
    }
    // Anywhere else, every rule about `res://` would be wrong.
    if !is_project(&folder) {
        let mut message = format!("no project.godot in {}", folder.display());
        let near: Vec<_> = nearby_projects(&folder)
            .iter()
            .map(|p| {
                let path = p.display().to_string();
                // A path with a space must be one argument.
                let quote = if path.contains(' ') { "\"" } else { "" };
                format!("`gdrigor {quote}{path}{quote}`")
            })
            .collect();
        if !near.is_empty() {
            let _ = write!(message, ": try {}", near.join(" or "));
        }
        return Err(message);
    }
    let file = folder.join(settings::FILE_NAME);
    let mut settings = match fs::read_to_string(&file) {
        // What is off is not even prepared, such as the fingerprints of `duplicated-block`.
        Ok(text) => Settings::read_with(&text, &disabled)?,
        Err(e) if e.kind() == ErrorKind::NotFound => Settings {
            disable: disabled,
            ..Settings::default()
        },
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    settings.strict |= strict;
    check_scripts(&folder, &settings)?;
    let wanted = add_ignores.as_ref().and_then(Option::as_ref);
    let is_on = |rule: &str| settings.is_enabled(rule);
    if let Some(rule) = wanted.into_iter().flatten().find(|r| !is_on(r)) {
        return Err(format!("`{rule}` is off: there is nothing to silence"));
    }
    let active = rules::all()
        .filter(|r| is_on(r.name))
        .filter(|r| wanted.is_none_or(|names| names.iter().any(|n| n == r.name)))
        .collect();
    Ok(Cli {
        folder,
        settings,
        active,
        add_ignores: add_ignores.is_some(),
        fix,
        show_settings,
        format,
    })
}

/// The scripts `names` and `palette` name are in the project, and the palette has `spacings`.
fn check_scripts(folder: &Path, settings: &Settings) -> Result<(), String> {
    let fail = |message| Err(format!("{}: {message}", settings::FILE_NAME));
    let mut scripts = settings.names.iter().chain(&settings.palette);
    let is_script = |s: &String| {
        // From project.godot down: no `/`, no `..`.
        let inside = Path::new(s)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
        inside && !s.starts_with('.') && folder.join(s).is_file()
    };
    if let Some(script) = scripts.find(|s| !is_script(s)) {
        return fail(format!(
            "no script `{script}`: write its path from project.godot, without `res://`"
        ));
    }
    let Some(spacings) = &settings.spacings else {
        return Ok(());
    };
    let Some(palette) = &settings.palette else {
        return fail("`spacings` needs `palette`".to_string());
    };
    let text = fs::read_to_string(folder.join(palette)).unwrap_or_default();
    let declares = |line: &str| {
        let constant = line.trim_start().strip_prefix("const ");
        let rest = constant.and_then(|c| c.trim_start().strip_prefix(spacings.as_str()));
        rest.is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    };
    if !text.lines().any(declares) {
        return fail(format!("no constant `{spacings}` in `{palette}`"));
    }
    Ok(())
}

/// The names of a `rule,rule` list, all known.
fn rule_names(list: &OsStr, is_known: impl Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let known = |name: &str| {
        is_known(name)
            .then(|| name.to_string())
            .ok_or_else(|| format!("unknown rule: {name}"))
    };
    list.to_string_lossy().split(',').map(known).collect()
}

fn is_project(folder: impl AsRef<Path>) -> bool {
    folder.as_ref().join("project.godot").is_file()
}

/// The projects just around a folder that has none: the closest one above, else those just below.
fn nearby_projects(folder: &Path) -> Vec<PathBuf> {
    // `..` and not `./..`, `game` and not `./game`.
    let short = |p: PathBuf| p.strip_prefix(".").map(Path::to_path_buf).unwrap_or(p);
    let above = std::iter::successors(Some(folder.join("..")), |p| Some(p.join("..")));
    if let Some(parent) = above.take(3).find(|p| is_project(p)) {
        return vec![short(parent)];
    }
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut below: Vec<_> = entries
        .map(|e| e.path())
        .filter(|p| is_project(p))
        .map(short)
        .collect();
    below.sort();
    // A folder of demos has a hundred.
    below.truncate(3);
    below
}

fn relative(root: &Path, path: &Path) -> String {
    let parts: Vec<_> = path
        .strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

impl Sources {
    fn read(root: &Path, settings: Settings) -> Self {
        let mut sources = Self {
            settings,
            ..Self::default()
        };
        sources.walk(root, root);
        // Largest first: a 10,000 line script taken last would keep every other thread waiting.
        sources
            .files
            .sort_by(|a, b| b.size.cmp(&a.size).then(a.relative.cmp(&b.relative)));
        sources
    }

    /// Skips what Godot skips: hidden files and folders, `.gdignore`, other projects. Does not
    /// follow links to folders.
    fn walk(&mut self, root: &Path, folder: &Path) {
        let entries = fs::read_dir(folder).and_then(Iterator::collect::<std::io::Result<Vec<_>>>);
        let entries = match entries {
            Ok(entries) => entries,
            Err(e) => return self.add_unreadable(root, folder, &e),
        };
        for entry in entries {
            let path = entry.path();
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let kind = entry.file_type();
            self.linked_folder |= kind.as_ref().is_ok_and(fs::FileType::is_symlink)
                && path.is_dir()
                && !path.join(".gdignore").exists();
            if kind.is_ok_and(|t| t.is_dir()) {
                if !path.join(".gdignore").exists() && !is_project(&path) {
                    self.walk(root, &path);
                }
            } else if path.extension().is_some_and(|e| e == "gd") {
                let relative = relative(root, &path);
                self.files.push(SourceFile {
                    excluded: self.settings.excluded(&relative),
                    relative,
                    size: fs::metadata(&path).map_or(0, |m| m.len()),
                    path,
                    text: None,
                });
            } else if path
                .extension()
                .is_some_and(|e| ["tscn", "tres", "godot", "cfg"].iter().any(|s| e == *s))
            {
                match fs::read(&path) {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        self.scenes.push((relative(root, &path), text));
                    }
                    Err(e) => self.add_unreadable(root, &path, &e),
                }
            } else if !path
                .extension()
                // A `.uid` names its own script.
                .is_some_and(|e| ["md", "po", "pot", "uid"].iter().any(|s| e == *s))
            {
                self.others.push(path);
            }
        }
    }

    /// The files that may get an alert.
    fn paths(&self) -> Vec<String> {
        let judged = self.files.iter().filter(|f| !f.excluded);
        judged
            .map(|f| f.relative.clone())
            .chain(self.scenes.iter().map(|(path, _)| path.clone()))
            .collect()
    }

    fn add_unreadable(&mut self, root: &Path, path: &Path, error: &std::io::Error) {
        self.unreadable
            .push(read_error(&relative(root, path), None, error.to_string()));
    }
}

fn read_error(file: &str, position: Option<Position>, message: String) -> Diagnostic {
    let position = position.unwrap_or(Position { line: 1, column: 1 });
    Diagnostic {
        file: file.to_string(),
        line: position.line,
        column: position.column,
        rule: READ_ERROR,
        message,
        fix: Vec::new(),
    }
}

/// The tree of a file, or its first syntax error.
fn parse(file: &SourceFile) -> Result<SyntaxTree, Diagnostic> {
    let fail = |position, message| Err(read_error(&file.relative, position, message));
    let tree = if let Some(text) = &file.text {
        gdsyntax::parse(text.as_str())
    } else {
        match fs::read(&file.path) {
            Ok(bytes) => gdsyntax::parse_bytes(&bytes),
            Err(e) => return fail(None, e.to_string()),
        }
    };
    match tree.errors().into_iter().next() {
        Some(e) => fail(Some(rules::position(&tree, e.start)), e.message),
        None => Ok(tree),
    }
}

/// What a thread learns from its files before it knows the others, and the files it cannot read.
type Batch = (Vec<Script>, Vec<Diagnostic>);

fn run(folder: &Path, sources: &Sources, active: &[&'static Rule]) -> Report {
    let mut diagnostics = sources.unreadable.clone();
    let mut silenced = 0;
    let next = AtomicUsize::new(0);
    let count = thread::available_parallelism().map_or(1, NonZero::get);

    thread::scope(|scope| {
        let (to_main, batches) = mpsc::channel();
        let workers: Vec<_> = (0..count)
            .map(|_| {
                let (to_worker, project) = mpsc::channel();
                let to_main = to_main.clone();
                let next = &next;
                let handle = spawn_deep(scope, move || {
                    work(sources, next, active, to_main, &project)
                });
                (to_worker, handle)
            })
            .collect();
        // `batches` only ends once every sender is gone.
        drop(to_main);

        let mut scripts = Vec::new();
        for (batch, unreadable) in batches {
            scripts.extend(batch);
            diagnostics.extend(unreadable);
        }
        let mut project = Project::new(
            scripts,
            &sources.scenes,
            sources.others.clone(),
            folder.to_path_buf(),
            sources.settings.clone(),
        );
        project.incomplete |= !diagnostics.is_empty();
        if sources.linked_folder {
            project.unread = Unread::LinkedFolder;
        }
        let project = Arc::new(project);
        for (to_worker, _) in &workers {
            // A dead thread receives nothing: `join` shows its panic just below.
            let _ = to_worker.send(Arc::clone(&project));
        }
        diagnostics.extend(rules::check_project(&project, active));
        for (_, handle) in workers {
            match handle.join() {
                Ok((found, count)) => {
                    diagnostics.extend(found);
                    silenced += count;
                }
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
    });

    diagnostics.sort();
    Report {
        files: sources.files.iter().filter(|f| !f.excluded).count(),
        errors: diagnostics.iter().filter(|d| d.rule == READ_ERROR).count(),
        silenced,
        changed: Vec::new(),
        diagnostics,
    }
}

/// One thread: parses files until none is left, sends what they declare, waits for the whole
/// project, then runs the rules. The trees never leave it.
fn work(
    sources: &Sources,
    next: &AtomicUsize,
    active: &[&'static Rule],
    to_main: Sender<Batch>,
    project: &Receiver<Arc<Project>>,
) -> (Vec<Diagnostic>, usize) {
    let mut trees = Vec::new();
    let mut unreadable = Vec::new();
    while let Some(file) = sources.files.get(next.fetch_add(1, Ordering::Relaxed)) {
        match parse(file) {
            Ok(tree) => trees.push((file, tree)),
            Err(error) if !file.excluded => unreadable.push(error),
            Err(_) => {}
        }
    }
    let mut judged = Vec::with_capacity(trees.len());
    let mut scripts = Vec::with_capacity(trees.len());
    for (file, tree) in &trees {
        let path = file.relative.as_str();
        let index = Index::new(tree);
        if index.faithful {
            scripts.push(project::script(tree, &index, path, &sources.settings));
            if !file.excluded {
                judged.push((path, tree, index));
            }
        } else if !file.excluded {
            let message = "the syntax tree does not match the file: report it as a gdrigor bug";
            unreadable.push(read_error(path, None, message.to_string()));
        }
    }
    let _ = to_main.send((scripts, unreadable));
    // Otherwise the main thread would wait for more batches forever.
    drop(to_main);

    let mut diagnostics = Vec::new();
    let mut silenced = 0;
    if let Ok(project) = project.recv() {
        for (path, tree, index) in &judged {
            let (found, count) = rules::check(&Context::new(tree, index, path, &project), active);
            diagnostics.extend(found);
            silenced += count;
        }
    }
    // The program is about to end: freeing a million nodes one by one is wasted time. Not in the
    // tests, where the fuzz pass runs a hundred thousand times in one process.
    if cfg!(not(test)) {
        std::mem::forget(judged);
        std::mem::forget(trees);
    }
    (diagnostics, silenced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::UNUSED_IGNORE;

    /// A temporary folder, deleted at the end of the test.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str, files: &[(&str, &[u8])]) -> Self {
            let root = env::temp_dir().join(format!("gdrigor-{}-{name}", std::process::id()));
            for (path, content) in files {
                let path = root.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, content).unwrap();
            }
            Self(root)
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// One rule only, so that a new rule never changes these tests.
    fn size_zero() -> Vec<&'static Rule> {
        rules::all().filter(|r| r.name == "size-zero").collect()
    }

    fn lint(folder: &Path) -> Report {
        let sources = Sources::read(folder, Settings::default());
        run(folder, &sources, &size_zero())
    }

    fn parse_arguments(args: &[&str]) -> Result<Cli, String> {
        arguments(args.iter().map(OsString::from))
    }

    const TWO_FINDINGS: &[u8] = b"func f():\n\tvar a = l.size() == 0\n\tvar b = l.size() > 0\n";

    #[test]
    fn every_byte_is_kept() {
        let source = "\u{feff}# é\r\nfunc f( ) :\r\n\tvar a = [ 1,\r\n\t\t2 ]  # c\r\n\r\n";
        let folder = TempFolder::new("bytes", &[("a.gd", source.as_bytes())]);
        let report = lint(&folder.0);
        assert_eq!(report.code(), 0, "{:?}", report.diagnostics);
    }

    /// Editors do not count the BOM as a column.
    #[test]
    fn columns_of_a_first_line_after_a_bom() {
        let folder = TempFolder::new(
            "bom",
            &[
                ("a.gd", "\u{feff}var a = [].size() == 0\n".as_bytes()),
                ("b.gd", "\u{feff}func f(:\n".as_bytes()),
                ("c.gd", "func f(:\n".as_bytes()),
            ],
        );
        let columns: Vec<_> = lint(&folder.0)
            .diagnostics
            .iter()
            .map(|d| d.column)
            .collect();
        assert_eq!(columns, [9, 7, 7]);
    }

    #[test]
    fn read_error_does_not_stop_the_others() {
        let folder = TempFolder::new(
            "read-error",
            &[
                ("a.gd", b"func f(:\n\tpass\n".as_slice()),
                ("b.gd", TWO_FINDINGS),
                ("c.gd", b"var x = \"\xff\"\n"),
            ],
        );
        let report = lint(&folder.0);
        assert_eq!((report.code(), report.errors, report.files), (2, 2, 3));
        let rules: Vec<_> = report.diagnostics.iter().map(|d| d.rule).collect();
        assert_eq!(rules, [READ_ERROR, "size-zero", "size-zero", READ_ERROR]);
    }

    #[test]
    fn sorted_without_the_godot_folder() {
        let folder = TempFolder::new(
            "sorted",
            &[
                ("b.gd", TWO_FINDINGS),
                ("a/z.gd", TWO_FINDINGS),
                (".godot/c.gd", TWO_FINDINGS),
                ("d.txt", TWO_FINDINGS),
            ],
        );
        let report = lint(&folder.0);
        assert_eq!((report.code(), report.files), (1, 2));
        let places: Vec<_> = report
            .diagnostics
            .iter()
            .map(|d| (d.file.as_str(), d.line))
            .collect();
        assert_eq!(
            places,
            [("a/z.gd", 2), ("a/z.gd", 3), ("b.gd", 2), ("b.gd", 3)]
        );
    }

    /// Godot follows a link to a folder and gdrigor does not: what is there is unknown.
    #[cfg(unix)]
    #[test]
    fn a_linked_folder_silences_the_scene_rules() {
        let scene = "[gd_scene format=3]\n[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\n\
            [node name=\"R\" type=\"Node\"]\nscript = ExtResource(\"1\")\n\
            [connection signal=\"ready\" from=\".\" to=\".\" method=\"_on_ready\"]\n";
        let folder = TempFolder::new(
            "link",
            &[
                ("game/project.godot", b"".as_slice()),
                ("game/a.gd", b"extends Base\nfunc f():\n\t$Gone.show()\n"),
                ("game/a.tscn", scene.as_bytes()),
                ("lib/base.gd", b"class_name Base\n"),
            ],
        );
        let root = folder.0.join("game");
        let rules: Vec<_> = rules::all()
            .filter(|r| r.name.starts_with("missing-") && r.name != "missing-uid")
            .collect();
        let count = || {
            let sources = Sources::read(&root, Settings::default());
            run(&root, &sources, &rules).diagnostics.len()
        };
        assert_eq!(count(), 2);
        std::os::unix::fs::symlink(folder.0.join("lib"), root.join("lib")).unwrap();
        assert_eq!(count(), 0);
    }

    #[test]
    fn folder_without_script() {
        let folder = TempFolder::new("empty", &[("a.txt", b"")]);
        assert_eq!(lint(&folder.0).code(), 2);
    }

    #[test]
    fn summary_counts_and_says_what_next() {
        let mut report = Report {
            files: 1,
            errors: 0,
            silenced: 0,
            changed: Vec::new(),
            diagnostics: Vec::new(),
        };
        assert_eq!(
            summary(&report, 5),
            "1 file, 0 read errors, 0 hidden by ignore comments, 5 ms\n"
        );
        report.diagnostics = ["in-keys", "size-zero", "size-zero"]
            .map(|rule| Diagnostic {
                file: String::new(),
                line: 1,
                column: 1,
                rule,
                message: String::new(),
                fix: Vec::new(),
            })
            .to_vec();
        let text = summary(&report, 5);
        let lines: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(lines[..3], ["3 alerts:", "  size-zero: 2", "  in-keys: 1"]);
        assert!(lines[3].contains("--explain RULE") && lines[3].contains("--add-ignores"));
    }

    #[test]
    fn only_a_closed_output_is_forgiven() {
        struct Fails(ErrorKind);
        impl Write for Fails {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(self.0.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert!(print(Fails(ErrorKind::BrokenPipe), "[]\n"));
        assert!(!print(Fails(ErrorKind::StorageFull), "[]\n"));
        assert!(print(Vec::new(), "[]\n"));
    }

    #[test]
    fn says_which_files_changed() {
        let folder = TempFolder::new(
            "changed",
            &[("a.gd", TWO_FINDINGS), ("b.gd", b"func f():\n\tpass\n")],
        );
        let mut sources = Sources::read(&folder.0, Settings::default());
        let mut report = run(&folder.0, &sources, &size_zero());
        add_ignores::add_ignores(&folder.0, &mut sources, &size_zero(), &mut report);
        assert_eq!(
            changes(&report.changed, false),
            "changed a.gd: 2 silenced\n1 file changed, 2 alerts silenced\n"
        );
        fs::write(
            folder.0.join("a.gd"),
            "func f():\n\tvar a = 1\n\ta = a + 1\n",
        )
        .unwrap();
        let active: Vec<_> = rules::all()
            .filter(|r| r.name == "non-augmented-assignment")
            .collect();
        let mut sources = Sources::read(&folder.0, Settings::default());
        let mut report = run(&folder.0, &sources, &active);
        fix::fix(&folder.0, &mut sources, &active, &mut report);
        assert_eq!(report.changed, [("a.gd".to_string(), 1)]);
        assert_eq!(changes(&[], true), "0 files changed, 0 alerts fixed\n");
    }

    #[test]
    fn help_has_a_line_for_each_option() {
        for option in [
            "--strict",
            "--disable",
            "--fix",
            "--add-ignores",
            "--format",
            "--explain",
            "--show-settings",
            "-V, --version",
            "-h, --help",
            "Exit codes",
        ] {
            let found = HELP.lines().any(|l| l.trim_start().starts_with(option));
            assert!(found, "{option}");
        }
        assert!(HELP.lines().all(|l| l.len() < 80));
    }

    #[test]
    fn help_after_the_folder() {
        let about = |args: &[&str]| about(args.iter().map(OsString::from));
        assert_eq!(about(&["game", "--help"]), Some(HELP));
        assert!(about(&["game", "-V"]).is_some_and(|v| v.starts_with("gdrigor ")));
        assert_eq!(about(&["game", "--strict"]), None);
    }

    #[test]
    fn command_line() {
        let folder = TempFolder::new("args", &[("project.godot", b"")]);
        let root = folder.0.to_str().unwrap();
        let two = "size-zero,in-keys";
        for args in [
            // No folder means the current one: here, not a Godot project.
            &[][..],
            &[root, "--disable", "unknown"],
            &[root, "--add-ignores", "unknown"],
            &[root, "--add-ignores", "global-random"],
            &[root, "--add-ignores", two, "--disable", "in-keys"],
            &[root, "other"],
            &[root, "--fix", "--add-ignores"],
            &[root, "--format"],
            &[root, "--show-settings", "--fix"],
            &[root, "--format", "xml"],
        ] {
            assert!(parse_arguments(args).is_err(), "{args:?}");
        }
        let cli = parse_arguments(&[root, "--disable", "size-zero"]).unwrap();
        assert!(cli.active.iter().all(|r| r.name != "size-zero") && !cli.add_ignores);
        assert!(parse_arguments(&[root, "--fix"]).unwrap().fix);
        let cli = parse_arguments(&["--format", "json", root]).unwrap();
        assert!(matches!(cli.format, Format::Json));
        let cli = parse_arguments(&[root, "--disable", "general,godot"]).unwrap();
        let off = |n: &str| matches!(rules::family(n), Some("general" | "godot"));
        assert!(!cli.active.iter().any(|r| off(r.name)));
        assert!(parse_arguments(&[root, "--add-ignores", "general"]).is_err());
        let cli = parse_arguments(&["--format=json", "--disable=general,godot", root]).unwrap();
        assert!(matches!(cli.format, Format::Json));
        assert!(!cli.active.iter().any(|r| off(r.name)));
        let cli = parse_arguments(&[root, "--strict", "--add-ignores=size-zero"]).unwrap();
        assert!(cli.add_ignores && cli.active.len() == 1);
        assert!(parse_arguments(&[root, "--fix=yes"]).is_err());
        let default = rules::names().count() - rules::OPT_IN.len() - rules::STRICT.len();
        let strict = parse_arguments(&[root, "--strict"]).unwrap();
        assert_eq!(strict.active.len(), default + rules::STRICT.len());
        for (args, count) in [
            (&[root, "--add-ignores"][..], default),
            (&["--add-ignores", root], default),
            (&["--strict", "--add-ignores", two, root], 2),
        ] {
            let cli = parse_arguments(args).unwrap();
            assert!(cli.add_ignores, "{args:?}");
            assert_eq!(cli.active.len(), count, "{args:?}");
        }
    }

    #[test]
    fn project_settings() {
        let folder = TempFolder::new(
            "settings",
            &[
                ("project.godot", b"".as_slice()),
                (
                    "gdrigor.toml",
                    b"disable = [\"in-keys\"]\nexclude = [\"vendor\"]\n",
                ),
                ("a.gd", b"func f():\n\tpass\n"),
                ("vendor/b.gd", TWO_FINDINGS),
                ("vendor/broken.gd", b"func f(:\n"),
                ("cache/.gdignore", b""),
                ("cache/c.gd", TWO_FINDINGS),
                (".trash/d.gd", TWO_FINDINGS),
                ("._a.gd", b"\xff"),
                ("nested/project.godot", b""),
                ("nested/e.gd", TWO_FINDINGS),
            ],
        );
        let root = folder.0.to_str().unwrap();
        let cli = parse_arguments(&[root]).unwrap();
        assert!(cli.active.iter().all(|r| r.name != "in-keys"));
        let sources = Sources::read(&folder.0, cli.settings);
        let report = run(&folder.0, &sources, &size_zero());
        assert_eq!(
            (report.code(), report.files),
            (0, 1),
            "{:?}",
            report.diagnostics
        );
        fs::write(folder.0.join("gdrigor.toml"), "disabel = []").unwrap();
        let message = parse_arguments(&[root]).err().unwrap();
        assert!(message.contains("disabel"), "{message}");
        fs::write(folder.0.join("gdrigor.toml"), "names = [\"res://a.gd\"]").unwrap();
        assert!(parse_arguments(&[root]).is_err());
        fs::write(folder.0.join("gdrigor.toml"), "names = [\"a.gd\"]").unwrap();
        assert!(parse_arguments(&[root]).is_ok());
    }

    /// `[ignore-in]` also covers what is reported outside a script, and leaves the comments of a
    /// silenced rule alone.
    #[test]
    fn ignore_in_a_folder() {
        let folder = TempFolder::new(
            "ignore-in",
            &[
                (
                    "project.godot",
                    b"[autoload]\nA=\"*res://gone.gd\"\n".as_slice(),
                ),
                (
                    "gdrigor.toml",
                    b"[ignore-in]\n\"levels/*\" = [\"size-zero\"]\n\"project.godot\" = [\"conventions\"]\n",
                ),
                ("a.gd", TWO_FINDINGS),
                ("levels/b.gd", TWO_FINDINGS),
                (
                    "levels/deep/c.gd",
                    b"func f():\n\tvar a = l.size() == 0 # gdrigor: ignore=size-zero (test)\n",
                ),
                (
                    "d.gd",
                    b"func f():\n\tvar a = 1 # gdrigor: ignore=size-zero (test)\n",
                ),
            ],
        );
        let cli = parse_arguments(&[folder.0.to_str().unwrap()]).unwrap();
        let active: Vec<_> = rules::all()
            .filter(|r| ["size-zero", "missing-res-path"].contains(&r.name))
            .collect();
        let sources = Sources::read(&folder.0, cli.settings);
        let report = run(&folder.0, &sources, &active);
        let found: Vec<_> = report
            .diagnostics
            .iter()
            .map(|d| (d.file.as_str(), d.rule))
            .collect();
        assert_eq!(
            found,
            [
                ("a.gd", "size-zero"),
                ("a.gd", "size-zero"),
                ("d.gd", UNUSED_IGNORE)
            ]
        );
        assert_eq!(report.silenced, 0);
    }

    #[test]
    fn set_limits() {
        let toml =
            b"strict = true\n[limits]\nfunction-too-long = 2\ntoo-complex = 1\ndeep-nesting = 1\n\
            file-too-long = 3\ntoo-many-arguments = 1\n";
        let code = b"func f(a, b):\n\tif a:\n\t\tif b:\n\t\t\tpass\n";
        let folder = TempFolder::new(
            "limits",
            &[
                ("project.godot", b"".as_slice()),
                ("gdrigor.toml", toml),
                ("a.gd", code),
            ],
        );
        let cli = parse_arguments(&[folder.0.to_str().unwrap()]).unwrap();
        let limited = [
            "function-too-long",
            "too-complex",
            "deep-nesting",
            "file-too-long",
            "too-many-arguments",
        ];
        let active: Vec<_> = cli
            .active
            .into_iter()
            .filter(|r| limited.contains(&r.name))
            .collect();
        let sources = Sources::read(&folder.0, cli.settings);
        let report = run(&folder.0, &sources, &active);
        let messages: Vec<_> = report
            .diagnostics
            .iter()
            .map(|d| d.message.split(':').next().unwrap())
            .collect();
        assert_eq!(
            messages,
            [
                "2 nested blocks at line 3 (at most 1)",
                "file of 4 lines (at most 3)",
                "function of 4 lines (at most 2)",
                "complexity 3 (at most 1)",
                "2 required parameters (at most 1)",
            ]
        );
    }

    #[test]
    fn godot_version_replaces_the_one_of_the_project() {
        let folder = TempFolder::new(
            "version",
            &[
                (
                    "project.godot",
                    b"config/features=PackedStringArray(\"4.5\")\n".as_slice(),
                ),
                ("a.gd", b"var a: Dictionary\n"),
            ],
        );
        let rules: Vec<_> = rules::all()
            .filter(|r| r.name == "untyped-dictionary")
            .collect();
        let count = |toml: &str| {
            let sources = Sources::read(&folder.0, Settings::read(toml).unwrap());
            run(&folder.0, &sources, &rules).diagnostics.len()
        };
        assert_eq!(count(""), 1);
        // `Dictionary[K, T]` comes with 4.4.
        assert_eq!(count("godot-version = \"4.3\""), 0);
        assert_eq!(count("godot-version = \"4.4\""), 1);
    }

    #[test]
    fn settings_that_name_nothing() {
        let folder = TempFolder::new(
            "paths",
            &[
                ("project.godot", b"".as_slice()),
                ("a.gd", b"const SPACINGS = [4]\nconst SPACINGS_2 = [4]\n"),
                ("sub/b.gd", b""),
            ],
        );
        let root = folder.0.to_str().unwrap();
        let outside = format!("{root}/a.gd");
        let read = |toml: String| {
            fs::write(folder.0.join("gdrigor.toml"), &toml).unwrap();
            parse_arguments(&[root]).map(|_| ())
        };
        for toml in [
            format!("names = [\"{outside}\"]"),
            format!("palette = \"{outside}\""),
            "names = [\"sub/../a.gd\"]".to_string(),
            "palette = \"sub/../a.gd\"".to_string(),
            "palette = \"a.gd\"\nspacings = \"SPACING\"".to_string(),
            "spacings = \"SPACINGS\"".to_string(),
        ] {
            assert!(read(toml.clone()).is_err(), "{toml}");
        }
        read("palette = \"a.gd\"\nspacings = \"SPACINGS\"\nnames = [\"sub/b.gd\"]".to_string())
            .unwrap();
    }

    #[test]
    fn a_family_disabled_on_the_command_line_counts() {
        let folder = TempFolder::new(
            "cli-family",
            &[
                ("project.godot", b"".as_slice()),
                ("gdrigor.toml", b"enable = [\"comparison-with-itself\"]\n"),
            ],
        );
        let root = folder.0.to_str().unwrap();
        let cli = parse_arguments(&[root, "--disable", "structure"]).unwrap();
        let on: Vec<_> = cli
            .active
            .iter()
            .filter(|r| rules::family(r.name) == Some("structure"))
            .map(|r| r.name)
            .collect();
        assert_eq!(on, ["comparison-with-itself"]);
        // Alone, that `enable` does nothing.
        assert!(parse_arguments(&[root]).is_err());
    }

    #[test]
    fn godot_version_is_only_read_in_project_godot() {
        let old = b"config/features=PackedStringArray(\"4.3\")\n".as_slice();
        let folder = TempFolder::new(
            "cfg-version",
            &[
                (
                    "project.godot",
                    b"config/features=PackedStringArray(\"4.5\")\n".as_slice(),
                ),
                ("a.cfg", old),
                ("z.cfg", old),
                ("a.gd", b"var a: Dictionary\n"),
            ],
        );
        let rules: Vec<_> = rules::all()
            .filter(|r| r.name == "untyped-dictionary")
            .collect();
        let mut sources = Sources::read(&folder.0, Settings::default());
        // The others first, whatever order the disk lists them in.
        sources
            .scenes
            .sort_by_key(|(path, _)| path == "project.godot");
        assert_eq!(run(&folder.0, &sources, &rules).diagnostics.len(), 1);
    }

    /// Nothing is fixed nor silenced in a folder where the rule does not run.
    #[test]
    fn fix_and_add_ignores_leave_ignored_folders_alone() {
        // `--add-ignores` leaves alone a file with a stale comment: only `--fix` gets one.
        let stale = b"func f(l):\n\tvar a = l.size() == 0\n\tvar b = 1 # gdrigor: ignore=size-zero (x)\n\treturn [a, b]\n";
        let code = b"func f(l):\n\treturn l.size() == 0\n";
        let settings = || Settings::read("[ignore-in]\n\"levels\" = [\"size-zero\"]").unwrap();
        for fixing in [false, true] {
            let code: &[u8] = if fixing { stale } else { code };
            let folder = TempFolder::new(
                &format!("ignore-in-{fixing}"),
                &[("a.gd", code), ("levels/b.gd", code)],
            );
            let read = |path: &str| fs::read(folder.0.join(path)).unwrap();
            let mut sources = Sources::read(&folder.0, settings());
            let mut report = run(&folder.0, &sources, &size_zero());
            if fixing {
                fix::fix(&folder.0, &mut sources, &size_zero(), &mut report);
            } else {
                add_ignores::add_ignores(&folder.0, &mut sources, &size_zero(), &mut report);
            }
            assert_ne!(read("a.gd"), code, "fixing: {fixing}");
            assert_eq!(read("levels/b.gd"), code, "fixing: {fixing}");
        }
    }

    #[test]
    fn folder_without_project_godot() {
        let folder = TempFolder::new("no-project", &[("a.gd", TWO_FINDINGS)]);
        let message = parse_arguments(&[folder.0.to_str().unwrap()])
            .err()
            .unwrap();
        assert!(message.contains("project.godot"), "{message}");
    }

    #[test]
    fn suggests_the_project_just_above_or_below() {
        let folder = TempFolder::new(
            "nearby",
            &[
                ("repo/game/project.godot", b"".as_slice()),
                ("repo/game/scripts/ui/a.gd", b""),
                ("repo/docs/a.md", b""),
                ("other/My Game/project.godot", b""),
            ],
        );
        let message = |path: &str| {
            let root = folder.0.join(path);
            let message = parse_arguments(&[root.to_str().unwrap()]).err().unwrap();
            // As on Linux, whatever the system.
            message.replace('\\', "/")
        };
        let below = "repo/game`";
        assert!(message("repo").ends_with(below), "{}", message("repo"));
        assert!(
            message("other").ends_with("My Game\"`"),
            "{}",
            message("other")
        );
        let above = message("repo/game/scripts/ui");
        assert!(above.ends_with("ui/../..`"), "{above}");
        assert!(!message("repo/docs").contains("try"));
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_argument() {
        use std::os::unix::ffi::OsStringExt;
        let arg = OsString::from_vec(b"--\xff".to_vec());
        assert!(arguments([arg].into_iter()).is_err());
    }
}
