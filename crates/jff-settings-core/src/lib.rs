//! Editing jff's config.kdl without a GUI around it.
//!
//! The file stays a kdl::KdlDocument the whole time, so comments and formatting in the parts
//! we never touch come out the same after a save.
//!
//! The config can be one file or a main file that says `include "./cfg/rules.kdl"` and so on. We
//! read every included file and treat all of them as one document, in the order jff expands
//! them. A node that is already there is edited in the file it lives in, a new one goes to the
//! file made for it (window-rule to rules.kdl, binds to keybinds.kdl, ...) or to the main file
//! when that one isn't included. `JffConfig::migrate_to_split` turns a single file into that
//! layout.
//!
//! Finding the file works like in jff: $JFF_CONFIG, then $XDG_CONFIG_HOME/jff/config.kdl, then
//! ~/.config/jff/config.kdl. No file yet means we start from DEFAULT_CONFIG and the first save
//! creates it.
//!
//! save() writes the files that changed, runs `jff check-config` and puts the old ones back if jff doesn't like it.
//! jff watches the file anyway, so a good save shows up right away.
//!
//! Nodes are addressed by path, like ["keyboard", "xkb", "layout"]. "window-rule#2" picks the
//! third window-rule and "*#3" the fourth child no matter its name (binds are named after their
//! key combo, so that's how you get at them). Careful: an unknown key inside a block jff knows
//! is an error for jff, only write keys it has.

pub mod actions;
pub mod i18n;
pub mod ipc;
pub mod json;
pub mod modes;
pub mod xkb;

use i18n::tr;
use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Used when there's no file yet. Has to match DEFAULT_CONFIG in src/config/mod.rs of the
/// compositor.
pub const DEFAULT_CONFIG: &str = r#"keyboard {
    repeat-delay 200
    repeat-rate 25
}
binds {
    Alt+Return { terminal; }
    Alt+M { maximize; }
    Alt+F { fullscreen; }
    Alt+Q { close; }
    Alt+O { overview; }
    Alt+Tab { switch-window; }
    Alt+Shift+Tab { switch-window-back; }
    Alt+Shift+R { reload-config; }
    Ctrl+Alt+BackSpace { quit; }
    Super+Escape { toggle-shortcuts-inhibit; }
    Super+equal { zoom-in; }
    Super+minus { zoom-out; }
    Super+0 { zoom-reset; }
    XF86MonBrightnessUp { brightness-up; }
    XF86MonBrightnessDown { brightness-down; }
    Alt+1 { workspace 1; }
    Alt+2 { workspace 2; }
    Alt+3 { workspace 3; }
    Alt+4 { workspace 4; }
    Alt+5 { workspace 5; }
    Alt+6 { workspace 6; }
    Alt+7 { workspace 7; }
    Alt+8 { workspace 8; }
    Alt+9 { workspace 9; }
    Alt+Shift+1 { move-to-workspace 1; }
    Alt+Shift+2 { move-to-workspace 2; }
    Alt+Shift+3 { move-to-workspace 3; }
    Alt+Shift+4 { move-to-workspace 4; }
    Alt+Shift+5 { move-to-workspace 5; }
    Alt+Shift+6 { move-to-workspace 6; }
    Alt+Shift+7 { move-to-workspace 7; }
    Alt+Shift+8 { move-to-workspace 8; }
    Alt+Shift+9 { move-to-workspace 9; }
    Ctrl+Alt+Right { workspace-next; }
    Ctrl+Alt+Left { workspace-prev; }
    Print { screenshot-area; }
    Ctrl+Print { screenshot-fullscreen; }
    Alt+Print { screenshot-window; }
}
"#;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// Not valid KDL, or jff check-config explains what's wrong with it.
    Parse(String),
    /// jff check-config said no and the old file is back.
    Invalid(String),
    /// JFF_CONFIG, XDG_CONFIG_HOME and HOME are all unset.
    NoPath,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Parse(e) | Error::Invalid(e) => write!(f, "{}", e.trim()),
            Error::NoPath => write!(
                f,
                "{}",
                tr("no config path: JFF_CONFIG, XDG_CONFIG_HOME and HOME are unset")
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Argument or property value, only the types jff's config actually uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl Arg {
    fn to_kdl(&self) -> KdlValue {
        match self {
            Arg::Str(s) => KdlValue::String(s.clone()),
            Arg::Int(i) => KdlValue::Integer(i128::from(*i)),
            Arg::Float(f) => KdlValue::Float(*f),
            Arg::Bool(b) => KdlValue::Bool(*b),
        }
    }

    fn from_kdl(value: &KdlValue) -> Option<Arg> {
        match value {
            KdlValue::String(s) => Some(Arg::Str(s.clone())),
            KdlValue::Integer(i) => i64::try_from(*i).ok().map(Arg::Int),
            KdlValue::Float(f) => Some(Arg::Float(*f)),
            KdlValue::Bool(b) => Some(Arg::Bool(*b)),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Arg::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// The files a split config is made of, in the order the main file includes them, without the
/// extension. They live in `cfg/` next to the main file.
pub const SPLIT_FILES: &[&str] = &[
    "animation",
    "autostart",
    "keybinds",
    "input",
    "display",
    "layout",
    "rules",
    "misc",
    "overview",
    "blur",
];

/// What each of the split files holds, for the comment at the top of it.
fn split_title(file: &str) -> &'static str {
    match file {
        "animation" => "Window animations",
        "autostart" => "Programs started with jff",
        "keybinds" => "Keyboard shortcuts",
        "input" => "Keyboard, mouse, touchpad and cursor",
        "display" => "Displays, colors and tearing",
        "layout" => "Workspaces, gaps, borders and tiling containers",
        "rules" => "Window rules and container rules",
        "overview" => "Overview, window switcher, workspace wall and hot corner",
        "blur" => "Blur",
        _ => "Everything else",
    }
}

/// The split file a top-level setting belongs to.
fn route(name: &str) -> &'static str {
    match name {
        "window-animations" => "animation",
        "autostart" | "sh-autostart" | "restore-apps" => "autostart",
        "binds" => "keybinds",
        "keyboard" | "input" | "cursor" => "input",
        "outputs"
        | "primary-output"
        | "allow-tearing"
        | "force-tearing"
        | "wine-single-output"
        | "color-management"
        | "color-representation"
        | "render-device"
        | "edge-warp" => "display",
        "workspaces"
        | "gaps"
        | "radius"
        | "popup-radius"
        | "border"
        | "maximize-new-windows"
        | "maximize-fill"
        | "no-client-decorations"
        | "tiling-containers"
        | "remember-container-layouts"
        | "hide-behind-containers"
        | "container-template"
        | "layout-rule" => "layout",
        "window-rule" | "container-rule" | "layer-rule" => "rules",
        "overview" | "switcher" | "workspace-wall" | "hot-corner" => "overview",
        "blur" => "blur",
        _ => "misc",
    }
}

const MAX_INCLUDE_DEPTH: usize = 8;

/// Where `include "FILE"` written in the file `from` points, like jff reads it.
pub fn include_path(from: &Path, file: &str) -> PathBuf {
    if let Some(rest) = file.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    let path = Path::new(file);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        from.parent().unwrap_or_else(|| Path::new(".")).join(path)
    }
}

fn include_target(node: &KdlNode) -> Option<&str> {
    if node.name().value() != "include" {
        return None;
    }
    first_arg(node)?.as_string()
}

/// One file of the config.
struct Part {
    path: PathBuf,
    doc: KdlDocument,
    dirty: bool,
    /// Set once the first save has copied the old file to <file>.bak.
    backed_up: bool,
}

struct Change {
    path: PathBuf,
    before: Option<String>,
    after: String,
}

pub struct JffConfig {
    /// `parts[0]` is the file jff loads, the others are what it includes.
    parts: Vec<Part>,
    /// No config file on disk yet.
    is_new: bool,
    /// One entry per save, newest last.
    history: Vec<Vec<Change>>,
}

impl JffConfig {
    /// None if we can't tell where home is.
    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("JFF_CONFIG") {
            return Some(path.into());
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("jff").join("config.kdl"))
    }

    /// A missing file gives the defaults, it only gets created on save.
    pub fn load() -> Result<Self> {
        Self::load_from(Self::default_path().ok_or(Error::NoPath)?)
    }

    pub fn load_from(path: PathBuf) -> Result<Self> {
        let (text, is_new) = match fs::read_to_string(&path) {
            Ok(text) => (text, false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (DEFAULT_CONFIG.to_string(), true),
            Err(e) => return Err(e.into()),
        };
        let doc = match text.parse::<KdlDocument>() {
            Ok(doc) => doc,
            // check-config points at the actual line, the parser error alone is a lot less useful
            Err(e) => {
                let why = match check_with_jff(&path) {
                    Err(Error::Invalid(why)) => why,
                    _ => e.to_string(),
                };
                return Err(Error::Parse(why));
            }
        };
        if is_new {
            // a config that doesn't exist yet starts out split
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let (main, mut parts) = split_doc(&doc, &dir);
            let mut all = vec![Part {
                path,
                doc: main,
                dirty: true,
                backed_up: false,
            }];
            all.append(&mut parts);
            return Ok(Self {
                parts: all,
                is_new: true,
                history: Vec::new(),
            });
        }
        let mut config = Self {
            parts: vec![Part {
                path,
                doc,
                dirty: false,
                backed_up: false,
            }],
            is_new: false,
            history: Vec::new(),
        };
        config.load_includes(0, 0)?;
        Ok(config)
    }

    fn load_includes(&mut self, part: usize, depth: usize) -> Result<()> {
        if depth > MAX_INCLUDE_DEPTH {
            return Err(Error::Parse(trf!(
                "{file}: includes are nested more than {depth} deep",
                file = self.parts[part].path.display(),
                depth = MAX_INCLUDE_DEPTH
            )));
        }
        let from = self.parts[part].path.clone();
        let files: Vec<String> = self.parts[part]
            .doc
            .nodes()
            .iter()
            .filter_map(|n| {
                if n.name().value() == "include" {
                    Some(include_target(n).unwrap_or_default().to_owned())
                } else {
                    None
                }
            })
            .collect();
        for file in files {
            if file.is_empty() {
                return Err(Error::Parse(trf!(
                    "{file}: include takes the path of a file, like include \"./cfg/binds.kdl\"",
                    file = from.display()
                )));
            }
            let target = include_path(&from, &file);
            if self.parts.iter().any(|p| p.path == target) {
                return Err(Error::Parse(trf!(
                    "{file} is included twice",
                    file = target.display()
                )));
            }
            let (doc, new) = match fs::read_to_string(&target) {
                Ok(text) => (
                    text.parse::<KdlDocument>()
                        .map_err(|e| Error::Parse(format!("{}: {e}", target.display())))?,
                    false,
                ),
                // jff can't start without it, so make it on the next save
                Err(e) if e.kind() == io::ErrorKind::NotFound => (KdlDocument::new(), true),
                Err(e) => return Err(e.into()),
            };
            self.parts.push(Part {
                path: target,
                doc,
                dirty: new,
                backed_up: false,
            });
            let index = self.parts.len() - 1;
            self.load_includes(index, depth + 1)?;
        }
        Ok(())
    }

    /// The file jff loads.
    pub fn path(&self) -> &Path {
        &self.parts[0].path
    }

    /// Every file the config is made of, the main one first.
    pub fn files(&self) -> Vec<PathBuf> {
        self.parts.iter().map(|p| p.path.clone()).collect()
    }

    /// True until the first save creates the file.
    pub fn is_new(&self) -> bool {
        self.is_new
    }

    pub fn is_dirty(&self) -> bool {
        self.parts.iter().any(|p| p.dirty)
    }

    /// The config is spread over included files.
    pub fn is_split(&self) -> bool {
        self.parts.len() > 1
    }

    /// A real file with settings in it and no `include` at all: the one case where
    /// [`JffConfig::migrate_to_split`] makes sense.
    pub fn can_split(&self) -> bool {
        !self.is_new
            && self.parts.len() == 1
            && !self.parts[0].doc.nodes().is_empty()
            && !self.parts[0]
                .doc
                .nodes()
                .iter()
                .any(|n| n.name().value() == "include")
    }

    /// The user said no to splitting, so we don't ask again.
    pub fn split_declined(&self) -> bool {
        self.marker_path().is_some_and(|p| p.exists())
    }

    pub fn decline_split(&self) {
        if let Some(path) = self.marker_path() {
            let _ = fs::write(path, "jff-settings keeps this config in a single file\n");
        }
    }

    fn marker_path(&self) -> Option<PathBuf> {
        Some(
            self.parts[0]
                .path
                .parent()?
                .join(".jff-settings-single-file"),
        )
    }

    /// Moves every top-level setting of a single config file to the file made for it in `cfg/`
    /// and leaves `include` lines in the main file. The old main file is kept as
    /// `<file>.pre-split.bak`. jff checks the result, and if it doesn't like it everything is put
    /// back. Gives back the files that were written.
    pub fn migrate_to_split(&mut self) -> Result<Vec<PathBuf>> {
        // the files to put back are about to move
        self.history.clear();
        if !self.can_split() {
            return Err(Error::Invalid(
                tr("this config is already split, or has nothing to split").into(),
            ));
        }
        if !jff_supports_include() {
            return Err(Error::Invalid(
                tr("the jff you have installed doesn't read include lines yet, update jff first")
                    .into(),
            ));
        }
        let main_path = self.parts[0].path.clone();
        let dir = main_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let (main, parts) = split_doc(&self.parts[0].doc, &dir);
        if let Some(taken) = parts.iter().find(|p| p.path.exists()) {
            return Err(Error::Invalid(trf!(
                "{file} already exists, move it away first",
                file = taken.path.display()
            )));
        }
        let old = fs::read_to_string(&main_path)?;
        let mut backup = main_path.file_name().unwrap_or_default().to_os_string();
        backup.push(".pre-split.bak");
        fs::write(main_path.with_file_name(backup), &old)?;

        let mut written: Vec<PathBuf> = Vec::new();
        let mut result = Ok(());
        for part in &parts {
            match write_atomic(&part.path, &part.doc.to_string()) {
                Ok(()) => written.push(part.path.clone()),
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        if result.is_ok() {
            result = write_atomic(&main_path, &main.to_string())
                .and_then(|()| check_with_jff(&main_path));
        }
        if let Err(e) = result {
            let _ = write_atomic(&main_path, &old);
            for file in &written {
                let _ = fs::remove_file(file);
            }
            return Err(e);
        }
        let mut all = vec![Part {
            path: main_path,
            doc: main,
            dirty: false,
            backed_up: true,
        }];
        all.extend(parts.into_iter().map(|mut p| {
            p.dirty = false;
            p.backed_up = true;
            p
        }));
        self.parts = all;
        Ok(written)
    }

    // where the nodes are

    /// Every top-level node as (file, position in it), in the order jff reads them.
    fn top_nodes(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        self.walk(0, 0, &mut out);
        out
    }

    fn walk(&self, part: usize, depth: usize, out: &mut Vec<(usize, usize)>) {
        if depth > MAX_INCLUDE_DEPTH {
            return;
        }
        for (i, node) in self.parts[part].doc.nodes().iter().enumerate() {
            match include_target(node) {
                Some(file) => {
                    let target = include_path(&self.parts[part].path, file);
                    if let Some(child) = self.parts.iter().position(|p| p.path == target) {
                        self.walk(child, depth + 1, out);
                    }
                }
                None if node.name().value() == "include" => {}
                None => out.push((part, i)),
            }
        }
    }

    /// The top-level node a path starts with.
    fn locate(&self, segment_text: &str) -> Option<(usize, usize)> {
        let (name, index) = segment(segment_text);
        self.top_nodes()
            .into_iter()
            .filter(|&(p, i)| name_matches(&self.parts[p].doc.nodes()[i], name))
            .nth(index)
    }

    /// The file a new top-level node called `name` is written to.
    fn home(&self, name: &str) -> usize {
        let wanted = format!("{}.kdl", route(name));
        self.parts
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, p)| {
                p.path
                    .file_name()
                    .is_some_and(|f| f.to_string_lossy() == wanted)
            })
            .map_or(0, |(i, _)| i)
    }

    fn find(&self, path: &[&str]) -> Option<&KdlNode> {
        let (first, rest) = path.split_first()?;
        let (p, i) = self.locate(first)?;
        let node = &self.parts[p].doc.nodes()[i];
        if rest.is_empty() {
            Some(node)
        } else {
            find_node(node.children()?, rest)
        }
    }

    /// For a change: the file it lives in counts as edited.
    fn find_mut(&mut self, path: &[&str]) -> Option<&mut KdlNode> {
        let (first, rest) = path.split_first()?;
        let (p, i) = self.locate(first)?;
        self.parts[p].dirty = true;
        let node = &mut self.parts[p].doc.nodes_mut()[i];
        if rest.is_empty() {
            Some(node)
        } else {
            find_node_mut(node.children_mut().as_mut()?, rest)
        }
    }

    /// Makes the node, and the ones before it with the same name, if they are missing.
    fn ensure(&mut self, path: &[&str]) -> &mut KdlNode {
        let (first, rest) = path.split_first().expect("empty path");
        let (name, index) = segment(first);
        loop {
            let have = self
                .top_nodes()
                .into_iter()
                .filter(|&(p, i)| name_matches(&self.parts[p].doc.nodes()[i], name))
                .count();
            if have > index {
                break;
            }
            let real = if name == "*" { "node" } else { name };
            let home = self.home(real);
            self.parts[home].doc.nodes_mut().push(KdlNode::new(real));
            self.parts[home].dirty = true;
        }
        let (p, i) = self.locate(first).expect("just made");
        self.parts[p].dirty = true;
        let node = &mut self.parts[p].doc.nodes_mut()[i];
        if rest.is_empty() {
            node
        } else {
            ensure_node(node.ensure_children(), rest)
        }
    }

    // reads

    pub fn has(&self, path: &[&str]) -> bool {
        self.find(path).is_some()
    }

    pub fn get_int(&self, path: &[&str]) -> Option<i64> {
        let value = self.find(path).and_then(first_arg)?;
        i64::try_from(value.as_integer()?).ok()
    }

    /// Takes 3 and 3.0 alike.
    pub fn get_float(&self, path: &[&str]) -> Option<f64> {
        match self.find(path).and_then(first_arg)? {
            KdlValue::Float(f) => Some(*f),
            KdlValue::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn get_str(&self, path: &[&str]) -> Option<String> {
        self.find(path)
            .and_then(first_arg)?
            .as_string()
            .map(str::to_owned)
    }

    /// jff takes some settings as `parent N` and also as `parent { child N }` (workspace count,
    /// hot corner size). The child wins, then the parent's own number.
    pub fn get_int_or_positional(&self, path: &[&str]) -> Option<i64> {
        self.get_int(path).or_else(|| {
            let parent = path.get(..path.len().checked_sub(1)?)?;
            self.get_int(parent)
        })
    }

    /// Flags the way jff reads them: bare name is on, #false is off, "yes"/"no" and "on"/"off"
    /// strings work too. Falls back to `default` when the node is missing.
    pub fn flag(&self, path: &[&str], default: bool) -> bool {
        let Some(node) = self.find(path) else {
            return default;
        };
        match first_arg(node) {
            None => true,
            Some(value) => value
                .as_bool()
                .or_else(|| match value.as_string() {
                    Some("true" | "yes" | "on") => Some(true),
                    Some("false" | "no" | "off") => Some(false),
                    _ => None,
                })
                .unwrap_or(default),
        }
    }

    pub fn args(&self, path: &[&str]) -> Vec<Arg> {
        self.find(path).map(node_args).unwrap_or_default()
    }

    /// One key=value property.
    pub fn get_prop(&self, path: &[&str], key: &str) -> Option<Arg> {
        let node = self.find(path)?;
        let entry = node
            .entries()
            .iter()
            .find(|e| e.name().map(|n| n.value()) == Some(key))?;
        Arg::from_kdl(entry.value())
    }

    /// Every key=value property of a node, in file order.
    pub fn props(&self, path: &[&str]) -> Vec<(String, Arg)> {
        let Some(node) = self.find(path) else {
            return Vec::new();
        };
        node.entries()
            .iter()
            .filter_map(|e| Some((e.name()?.value().to_owned(), Arg::from_kdl(e.value())?)))
            .collect()
    }

    /// Counts the children of `parent` (&[] is the top level) with this name, "*" matches any.
    pub fn count(&self, parent: &[&str], name: &str) -> usize {
        if parent.is_empty() {
            return self
                .top_nodes()
                .into_iter()
                .filter(|&(p, i)| name_matches(&self.parts[p].doc.nodes()[i], name))
                .count();
        }
        self.children_of(parent).map_or(0, |doc| {
            doc.nodes().iter().filter(|n| name_matches(n, name)).count()
        })
    }

    /// Child names in file order.
    pub fn child_names(&self, parent: &[&str]) -> Vec<String> {
        if parent.is_empty() {
            return self
                .top_nodes()
                .into_iter()
                .map(|(p, i)| self.parts[p].doc.nodes()[i].name().value().to_owned())
                .collect();
        }
        self.children_of(parent)
            .map(|doc| {
                doc.nodes()
                    .iter()
                    .map(|n| n.name().value().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// First child plus its args, which is the action of a bind.
    pub fn first_child(&self, path: &[&str]) -> Option<(String, Vec<Arg>)> {
        let child = self.find(path)?.children()?.nodes().first()?;
        Some((child.name().value().to_owned(), node_args(child)))
    }

    fn children_of(&self, parent: &[&str]) -> Option<&KdlDocument> {
        self.find(parent)?.children()
    }

    // writes

    pub fn set_int(&mut self, path: &[&str], value: i64) {
        self.set_args(path, &[Arg::Int(value)]);
    }

    pub fn set_float(&mut self, path: &[&str], value: f64) {
        self.set_args(path, &[Arg::Float(value)]);
    }

    pub fn set_str(&mut self, path: &[&str], value: &str) {
        self.set_args(path, &[Arg::Str(value.to_owned())]);
    }

    /// Mirror of get_int_or_positional. Writes wherever the value already lives, or as a child if
    /// it isn't there yet.
    pub fn set_int_or_positional(&mut self, path: &[&str], value: i64) {
        if self.get_int(path).is_none() {
            if let Some(parent) = path
                .get(..path.len().saturating_sub(1))
                .filter(|p| !p.is_empty())
            {
                if self.get_int(parent).is_some() {
                    self.set_int(parent, value);
                    return;
                }
            }
        }
        self.set_int(path, value);
    }

    /// Bare name for on, #false for off.
    pub fn set_flag(&mut self, path: &[&str], on: bool) {
        let node = self.ensure(path);
        node.entries_mut().retain(|e| e.name().is_some());
        if !on {
            node.entries_mut()
                .insert(0, KdlEntry::new(KdlValue::Bool(false)));
        }
    }

    /// For switches that only exist when written (off, content-type-hint). On is the bare name,
    /// off just removes the node.
    pub fn set_presence(&mut self, path: &[&str], on: bool) {
        if on {
            let node = self.ensure(path);
            node.entries_mut().retain(|e| e.name().is_some());
        } else {
            self.remove(path);
        }
    }

    /// Swaps the positional args, properties stay.
    pub fn set_args(&mut self, path: &[&str], values: &[Arg]) {
        let node = self.ensure(path);
        let props: Vec<KdlEntry> = node
            .entries()
            .iter()
            .filter(|e| e.name().is_some())
            .cloned()
            .collect();
        let entries = node.entries_mut();
        entries.clear();
        entries.extend(values.iter().map(|v| KdlEntry::new(v.to_kdl())));
        entries.extend(props);
    }

    /// Sets one key=value, makes the node if it's missing.
    pub fn set_prop(&mut self, path: &[&str], key: &str, value: Arg) {
        let node = self.ensure(path);
        let entry = KdlEntry::new_prop(key, value.to_kdl());
        match node
            .entries_mut()
            .iter_mut()
            .find(|e| e.name().map(|n| n.value()) == Some(key))
        {
            Some(existing) => *existing = entry,
            None => node.entries_mut().push(entry),
        }
    }

    /// Removes a property. If the node ends up empty it goes too, jff rejects a bare match line.
    pub fn remove_prop(&mut self, path: &[&str], key: &str) {
        let Some(node) = self.find_mut(path) else {
            return;
        };
        node.entries_mut()
            .retain(|e| e.name().map(|n| n.value()) != Some(key));
        let empty = node.entries().is_empty() && node.children().is_none();
        if empty {
            self.remove(path);
        }
    }

    /// Removes the node at `path` when nothing is left in it: no arguments, no properties and
    /// no children. jff refuses an empty `match` and an empty `any`, so the rows that edit them
    /// call this after they took something out. True when the node was removed.
    pub fn remove_if_empty(&mut self, path: &[&str]) -> bool {
        let empty = self.find(path).is_some_and(|node| {
            node.entries().is_empty()
                && node
                    .children()
                    .map_or(true, |children| children.nodes().is_empty())
        });
        if empty {
            self.remove(path);
        }
        empty
    }

    /// Removing a node puts jff's default back in charge.
    pub fn remove(&mut self, path: &[&str]) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        let Some((p, i)) = self.locate(first) else {
            return;
        };
        if rest.is_empty() {
            self.parts[p].doc.nodes_mut().remove(i);
            self.parts[p].dirty = true;
        } else if let Some(children) = self.parts[p].doc.nodes_mut()[i].children_mut().as_mut() {
            if remove_node(children, rest) {
                self.parts[p].dirty = true;
            }
        }
    }

    /// Adds a child to `parent` (&[] is the top level), making parent if needed. Gives back its
    /// index among the children with the same name.
    pub fn add(&mut self, parent: &[&str], name: &str, args: &[Arg]) -> usize {
        let mut node = KdlNode::new(name);
        node.entries_mut()
            .extend(args.iter().map(|a| KdlEntry::new(a.to_kdl())));
        if parent.is_empty() {
            let home = self.home(name);
            self.parts[home].doc.nodes_mut().push(node);
            self.parts[home].dirty = true;
            let last = self.parts[home].doc.nodes().len() - 1;
            return self
                .top_nodes()
                .into_iter()
                .filter(|&(p, i)| self.parts[p].doc.nodes()[i].name().value() == name)
                .position(|at| at == (home, last))
                .unwrap_or(0);
        }
        let doc = self.ensure(parent).ensure_children();
        doc.nodes_mut().push(node);
        doc.nodes()
            .iter()
            .filter(|n| n.name().value() == name)
            .count()
            - 1
    }

    /// Order matters for window rules, hence the swap. The two can be in different files.
    pub fn swap(&mut self, parent: &[&str], name: &str, a: usize, b: usize) {
        if parent.is_empty() {
            let at: Vec<(usize, usize)> = self
                .top_nodes()
                .into_iter()
                .filter(|&(p, i)| name_matches(&self.parts[p].doc.nodes()[i], name))
                .collect();
            let (Some(&(pa, ia)), Some(&(pb, ib))) = (at.get(a), at.get(b)) else {
                return;
            };
            if pa == pb {
                self.parts[pa].doc.nodes_mut().swap(ia, ib);
            } else {
                let first = self.parts[pa].doc.nodes()[ia].clone();
                let second = self.parts[pb].doc.nodes()[ib].clone();
                self.parts[pa].doc.nodes_mut()[ia] = second;
                self.parts[pb].doc.nodes_mut()[ib] = first;
            }
            self.parts[pa].dirty = true;
            self.parts[pb].dirty = true;
            return;
        }
        let Some(node) = self.find_mut(parent) else {
            return;
        };
        let Some(doc) = node.children_mut().as_mut() else {
            return;
        };
        let at: Vec<usize> = doc
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| name_matches(n, name))
            .map(|(i, _)| i)
            .collect();
        if let (Some(&x), Some(&y)) = (at.get(a), at.get(b)) {
            doc.nodes_mut().swap(x, y);
        }
    }

    /// Gives a bind another key combo. The caller checks the name first, see actions::valid_combo.
    pub fn rename(&mut self, path: &[&str], name: &str) {
        if let Some(node) = self.find_mut(path) {
            node.set_name(name);
        }
    }

    /// Replaces the first child or adds one. That's the action of a bind.
    pub fn set_first_child(&mut self, path: &[&str], name: &str, args: &[Arg]) {
        let children = self.ensure(path).ensure_children();
        let mut child = KdlNode::new(name);
        child
            .entries_mut()
            .extend(args.iter().map(|a| KdlEntry::new(a.to_kdl())));
        match children.nodes_mut().first_mut() {
            Some(first) => *first = child,
            None => children.nodes_mut().push(child),
        }
    }

    // save

    /// Writes the files that changed, then runs jff check-config on the config. If jff refuses,
    /// the old files come back (or the new ones are deleted when there were none) and
    /// Error::Invalid has the reason. No jff on PATH means no check.
    ///
    /// The first save of a session also copies each old file to <file>.bak.
    pub fn save(&mut self) -> Result<()> {
        if !self.is_dirty() {
            return Ok(());
        }
        // what to put back: file and what was in it, None when it wasn't there
        let mut written: Vec<(PathBuf, Option<String>)> = Vec::new();
        let mut failure: Option<Error> = None;
        for part in self.parts.iter_mut().filter(|p| p.dirty) {
            let previous = match fs::read_to_string(&part.path) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => {
                    failure = Some(e.into());
                    break;
                }
            };
            if let (Some(text), false) = (&previous, part.backed_up) {
                let mut name = part.path.file_name().unwrap_or_default().to_os_string();
                name.push(".bak");
                if let Err(e) = fs::write(part.path.with_file_name(name), text) {
                    failure = Some(e.into());
                    break;
                }
                part.backed_up = true;
            }
            if let Err(e) = write_atomic(&part.path, &part.doc.to_string()) {
                failure = Some(e);
                break;
            }
            written.push((part.path.clone(), previous));
        }
        if failure.is_none() {
            if let Err(e) = check_with_jff(&self.parts[0].path) {
                failure = Some(e);
            }
        }
        if let Some(e) = failure {
            for (path, previous) in written {
                match previous {
                    Some(text) => {
                        let _ = write_atomic(&path, &text);
                    }
                    None => {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
            return Err(e);
        }
        for part in &mut self.parts {
            if part.dirty {
                part.dirty = false;
            }
        }
        self.is_new = false;
        let changes: Vec<Change> = written
            .into_iter()
            .map(|(path, before)| {
                let after = fs::read_to_string(&path).unwrap_or_default();
                Change {
                    path,
                    before,
                    after,
                }
            })
            .collect();
        self.history.push(changes);
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// Puts the files back to how they were before the last save and reads them again.
    /// Refuses when one of them was edited since, so that edit isn't lost.
    pub fn undo(&mut self) -> Result<()> {
        let Some(changes) = self.history.pop() else {
            return Ok(());
        };
        let edited = changes
            .iter()
            .any(|c| fs::read_to_string(&c.path).ok().as_deref() != Some(c.after.as_str()));
        if edited {
            self.history.clear();
            return Err(Error::Invalid(
                tr("the config was edited outside this window").to_owned(),
            ));
        }
        for c in &changes {
            match &c.before {
                Some(text) => write_atomic(&c.path, text)?,
                None => fs::remove_file(&c.path)?,
            }
        }
        let mut fresh = Self::load_from(self.parts[0].path.clone())?;
        // the .bak of the session is already there
        for part in &mut fresh.parts {
            part.backed_up = self
                .parts
                .iter()
                .any(|old| old.path == part.path && old.backed_up);
        }
        fresh.history = std::mem::take(&mut self.history);
        *self = fresh;
        Ok(())
    }
}

/// Cuts a single document into the main file (a list of includes) and the files of
/// [`SPLIT_FILES`] in `dir/cfg/`. Nodes keep their order inside a file, so window rules stay in
/// the order they were in.
fn split_doc(doc: &KdlDocument, dir: &Path) -> (KdlDocument, Vec<Part>) {
    let mut docs: Vec<KdlDocument> = SPLIT_FILES.iter().map(|_| KdlDocument::new()).collect();
    let misc = SPLIT_FILES.iter().position(|f| *f == "misc").unwrap_or(0);
    for node in doc.nodes() {
        let file = route(node.name().value());
        let at = SPLIT_FILES.iter().position(|f| *f == file).unwrap_or(misc);
        docs[at].nodes_mut().push(node.clone());
    }
    let mut parts = Vec::new();
    for (name, body) in SPLIT_FILES.iter().zip(docs) {
        let text = format!(
            "// {}\n// Edited by hand or by jff-settings, included from config.kdl\n\n{}",
            split_title(name),
            body.to_string().trim_start_matches('\n')
        );
        let doc = text.parse::<KdlDocument>().unwrap_or(body);
        parts.push(Part {
            path: dir.join("cfg").join(format!("{name}.kdl")),
            doc,
            dirty: true,
            backed_up: false,
        });
    }
    let mut main = String::from(
        "// jff configuration. Each file below holds one kind of setting, jff-settings\n// writes new settings to the file made for them.\n",
    );
    for name in SPLIT_FILES {
        main.push_str(&format!("include \"./cfg/{name}.kdl\"\n"));
    }
    (
        main.parse::<KdlDocument>()
            .unwrap_or_else(|_| KdlDocument::new()),
        parts,
    )
}

/// Whether the jff on PATH reads `include`. An old one ignores the line, so a config split
/// for it would load as an empty one. No jff on PATH: we can't tell, so yes.
pub fn jff_supports_include() -> bool {
    let dir = std::env::temp_dir().join(format!("jff-settings-probe-{}", std::process::id()));
    if fs::create_dir_all(&dir).is_err() {
        return true;
    }
    let file = dir.join("probe.kdl");
    let supported = match fs::write(&file, "include \"./does-not-exist.kdl\"\n") {
        // a jff that follows includes fails on the missing file
        Ok(()) => !matches!(check_with_jff(&file), Ok(())) || !jff_on_path(),
        Err(_) => true,
    };
    let _ = fs::remove_dir_all(&dir);
    supported
}

fn jff_on_path() -> bool {
    !matches!(Command::new("jff").arg("--version").output(), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

fn first_arg(node: &KdlNode) -> Option<&KdlValue> {
    node.entries()
        .iter()
        .find(|e| e.name().is_none())
        .map(|e| e.value())
}

fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let tmp = path.with_file_name(format!(".{name}.settings-tmp"));
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// `jff check-config FILE` exits 0 if it loads and 1 if not.
fn check_with_jff(file: &Path) -> Result<()> {
    match Command::new("jff").arg("check-config").arg(file).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(Error::Invalid(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn node_args(node: &KdlNode) -> Vec<Arg> {
    node.entries()
        .iter()
        .filter(|e| e.name().is_none())
        .filter_map(|e| Arg::from_kdl(e.value()))
        .collect()
}

/// "window-rule#2" is the third window-rule, no # means the first. "*" matches any name.
fn segment(seg: &str) -> (&str, usize) {
    if let Some((name, index)) = seg.rsplit_once('#') {
        if let (false, Ok(index)) = (name.is_empty(), index.parse()) {
            return (name, index);
        }
    }
    (seg, 0)
}

fn name_matches(node: &KdlNode, name: &str) -> bool {
    name == "*" || node.name().value() == name
}

fn find_node<'a>(doc: &'a KdlDocument, path: &[&str]) -> Option<&'a KdlNode> {
    let (first, rest) = path.split_first()?;
    let (name, index) = segment(first);
    let node = doc
        .nodes()
        .iter()
        .filter(|n| name_matches(n, name))
        .nth(index)?;
    if rest.is_empty() {
        Some(node)
    } else {
        find_node(node.children()?, rest)
    }
}

fn find_node_mut<'a>(doc: &'a mut KdlDocument, path: &[&str]) -> Option<&'a mut KdlNode> {
    let (first, rest) = path.split_first()?;
    let (name, index) = segment(first);
    let node = doc
        .nodes_mut()
        .iter_mut()
        .filter(|n| name_matches(n, name))
        .nth(index)?;
    if rest.is_empty() {
        Some(node)
    } else {
        find_node_mut(node.children_mut().as_mut()?, rest)
    }
}

fn ensure_node<'a>(doc: &'a mut KdlDocument, path: &[&str]) -> &'a mut KdlNode {
    let (first, rest) = path.split_first().expect("empty path");
    let (name, index) = segment(first);
    while doc.nodes().iter().filter(|n| name_matches(n, name)).count() <= index {
        doc.nodes_mut()
            .push(KdlNode::new(if name == "*" { "node" } else { name }));
    }
    let node = doc
        .nodes_mut()
        .iter_mut()
        .filter(|n| name_matches(n, name))
        .nth(index)
        .expect("just inserted");
    if rest.is_empty() {
        node
    } else {
        ensure_node(node.ensure_children(), rest)
    }
}

fn remove_node(doc: &mut KdlDocument, path: &[&str]) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return false;
    };
    let (name, index) = segment(first);
    if rest.is_empty() {
        let at = doc
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| name_matches(n, name))
            .nth(index)
            .map(|(i, _)| i);
        match at {
            Some(i) => {
                doc.nodes_mut().remove(i);
                true
            }
            None => false,
        }
    } else {
        let node = doc
            .nodes_mut()
            .iter_mut()
            .filter(|n| name_matches(n, name))
            .nth(index);
        match node.and_then(|n| n.children_mut().as_mut()) {
            Some(children) => remove_node(children, rest),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jff-core-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn splits_by_kind_and_keeps_rule_order() {
        let doc: KdlDocument = "gaps 8\nwindow-rule { match app-id=\"a\" }\nbinds { Alt+Q { close; } }\nwindow-rule { match app-id=\"b\" }\nsomething-new 1\n"
            .parse()
            .unwrap();
        let (main, parts) = split_doc(&doc, Path::new("/x"));
        assert_eq!(main.nodes().len(), SPLIT_FILES.len());
        let rules = parts
            .iter()
            .find(|p| p.path.ends_with("cfg/rules.kdl"))
            .unwrap();
        assert_eq!(rules.doc.nodes().len(), 2);
        let layout = parts
            .iter()
            .find(|p| p.path.ends_with("cfg/layout.kdl"))
            .unwrap();
        assert_eq!(layout.doc.nodes().len(), 1);
        let misc = parts
            .iter()
            .find(|p| p.path.ends_with("cfg/misc.kdl"))
            .unwrap();
        assert_eq!(misc.doc.nodes().len(), 1);
    }

    #[test]
    fn reads_and_writes_through_includes() {
        let dir = temp("include");
        fs::create_dir_all(dir.join("cfg")).unwrap();
        fs::write(
            dir.join("cfg/rules.kdl"),
            "window-rule { match app-id=\"a\" }\n",
        )
        .unwrap();
        fs::write(dir.join("cfg/misc.kdl"), "gaps 4\n").unwrap();
        fs::write(
            dir.join("config.kdl"),
            "include \"./cfg/rules.kdl\"\nwindow-rule { match app-id=\"b\" }\ninclude \"./cfg/misc.kdl\"\n",
        )
        .unwrap();
        let mut cfg = JffConfig::load_from(dir.join("config.kdl")).unwrap();
        assert!(cfg.is_split());
        assert_eq!(cfg.count(&[], "window-rule"), 2);
        assert_eq!(cfg.get_int(&["gaps"]), Some(4));
        // the second rule lives in the main file, the first one in rules.kdl
        assert_eq!(
            cfg.get_prop(&["window-rule#1", "match"], "app-id"),
            Some(Arg::Str("b".into()))
        );
        cfg.set_prop(&["window-rule#0", "match"], "title", Arg::Str("t".into()));
        cfg.set_int(&["gaps"], 9);
        // a new rule goes to rules.kdl, but it comes last in the order jff reads them
        // only when rules.kdl is the last file, here it comes before the one in the main file
        let at = cfg.add(&[], "window-rule", &[]);
        assert_eq!(at, 1);
        cfg.save().unwrap();
        let rules = fs::read_to_string(dir.join("cfg/rules.kdl")).unwrap();
        assert!(rules.contains("title=t") || rules.contains("title=\"t\""));
        assert!(fs::read_to_string(dir.join("cfg/misc.kdl"))
            .unwrap()
            .contains("gaps 9"));
        assert!(fs::read_to_string(dir.join("config.kdl"))
            .unwrap()
            .contains("app-id=\"b\""));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn swaps_rules_across_files() {
        let dir = temp("swap");
        fs::create_dir_all(dir.join("cfg")).unwrap();
        fs::write(
            dir.join("cfg/rules.kdl"),
            "window-rule { match app-id=\"a\" }\n",
        )
        .unwrap();
        fs::write(
            dir.join("config.kdl"),
            "include \"./cfg/rules.kdl\"\nwindow-rule { match app-id=\"b\" }\n",
        )
        .unwrap();
        let mut cfg = JffConfig::load_from(dir.join("config.kdl")).unwrap();
        cfg.swap(&[], "window-rule", 0, 1);
        assert_eq!(
            cfg.get_prop(&["window-rule#0", "match"], "app-id"),
            Some(Arg::Str("b".into()))
        );
        assert_eq!(
            cfg.get_prop(&["window-rule#1", "match"], "app-id"),
            Some(Arg::Str("a".into()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_config_starts_split() {
        let dir = temp("new");
        let cfg = JffConfig::load_from(dir.join("config.kdl")).unwrap();
        assert!(cfg.is_new() && cfg.is_split());
        assert_eq!(cfg.get_int(&["keyboard", "repeat-delay"]), Some(200));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_puts_the_last_save_back() {
        let dir = temp("undo");
        let path = dir.join("config.kdl");
        fs::write(&path, "gaps 4\n").unwrap();
        let mut cfg = JffConfig::load_from(path.clone()).unwrap();
        assert!(!cfg.can_undo());
        cfg.set_int(&["gaps"], 8);
        cfg.save().unwrap();
        cfg.undo().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "gaps 4\n");
        assert_eq!(cfg.get_int(&["gaps"]), Some(4));
        assert!(!cfg.can_undo());
    }

    #[test]
    fn undo_keeps_an_edit_made_by_hand() {
        let dir = temp("undo-edited");
        let path = dir.join("config.kdl");
        fs::write(&path, "gaps 4\n").unwrap();
        let mut cfg = JffConfig::load_from(path.clone()).unwrap();
        cfg.set_int(&["gaps"], 8);
        cfg.save().unwrap();
        fs::write(&path, "gaps 12\n").unwrap();
        assert!(cfg.undo().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "gaps 12\n");
    }

    #[test]
    fn include_loops_are_errors() {
        let dir = temp("loop");
        fs::write(dir.join("a.kdl"), "include \"./config.kdl\"\n").unwrap();
        fs::write(dir.join("config.kdl"), "include \"./a.kdl\"\n").unwrap();
        assert!(JffConfig::load_from(dir.join("config.kdl")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn alternatives_of_any_are_read_and_pruned() {
        let dir = temp("any");
        fs::write(
            dir.join("config.kdl"),
            "window-rule { any { match app-id=\"a\"; match title=\"t\" not-tag=\"x\" } }\n",
        )
        .unwrap();
        let mut cfg = JffConfig::load_from(dir.join("config.kdl")).unwrap();
        let any = ["window-rule#0", "any"];
        assert_eq!(cfg.count(&any, "match"), 2);
        assert_eq!(
            cfg.get_prop(&["window-rule#0", "any", "match#1"], "not-tag"),
            Some(Arg::Str("x".into()))
        );
        // the last line of an alternative takes the alternative with it, the next one moves up
        cfg.remove_prop(&["window-rule#0", "any", "match#0"], "app-id");
        assert_eq!(cfg.count(&any, "match"), 1);
        assert!(!cfg.remove_if_empty(&any));
        cfg.remove_prop(&["window-rule#0", "any", "match#0"], "title");
        cfg.remove_prop(&["window-rule#0", "any", "match#0"], "not-tag");
        assert_eq!(cfg.count(&any, "match"), 0);
        // jff refuses an `any` with nothing in it
        assert!(cfg.remove_if_empty(&any));
        assert!(!cfg.has(&any));
        // a new alternative makes `any` again
        cfg.set_prop(
            &["window-rule#0", "any", "match#0"],
            "app-id",
            Arg::Str("b".into()),
        );
        assert_eq!(cfg.count(&any, "match"), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
