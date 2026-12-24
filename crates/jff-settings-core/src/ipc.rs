//! Asking the running jff what is open and connected, over its control socket (`jff msg`).
//!
//! The socket is `$JFF_SOCKET` (jff sets it for what it starts), else
//! `$XDG_RUNTIME_DIR/jff.$WAYLAND_DISPLAY.sock`. One line goes in, one line of JSON comes back.
//! Everything here fails quietly into an empty list: settings that offer the open windows as a
//! convenience must still work when jff isn't running, or is run from a terminal elsewhere.

use crate::json::Json;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// A window as `windows` describes it, only what the settings need.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: i64,
    pub app_id: String,
    pub title: String,
    pub output: Option<String>,
    pub workspace: Option<i64>,
    pub tag: Option<String>,
    pub pid: Option<i64>,
}

impl Window {
    /// The name of its program, as `ps` and `match process` know it. `xwayland-satellite` for
    /// every X11 window.
    pub fn process(&self) -> Option<String> {
        process_name(self.pid?)
    }
}

/// The same name jff compares with.
fn process_name(pid: i64) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let name = name.trim_end_matches('\n');
    // the kernel cuts it at 15 bytes, the executable may have the rest
    if name.len() == 15 {
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
        let exe = exe.as_ref().and_then(|path| path.file_name()?.to_str());
        if let Some(full) = exe.filter(|exe| exe.starts_with(name)) {
            return Some(full.to_owned());
        }
    }
    Some(name.to_owned()).filter(|name| !name.is_empty())
}

/// A monitor as `outputs` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub width: i64,
    pub height: i64,
}

/// A panel or overlay (a layer-shell surface) as `layer-all get` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub namespace: String,
    pub layer: String,
    pub output: Option<String>,
}

/// One panel namespace, once, with where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerNamespace {
    pub namespace: String,
    /// The layer it sits on (`top`, `background`...), the first one seen.
    pub layer: String,
    /// The displays it is on, each once.
    pub outputs: Vec<String>,
}

/// Where jff listens, if it can be told.
pub fn socket_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("JFF_SOCKET").filter(|p| !p.is_empty()) {
        return Some(path.into());
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if let Some(display) = std::env::var_os("WAYLAND_DISPLAY") {
        let path = runtime.join(format!("jff.{}.sock", display.to_string_lossy()));
        if path.exists() {
            return Some(path);
        }
    }
    // started from somewhere that doesn't know the display: take the one jff socket there is
    let mut found: Vec<PathBuf> = std::fs::read_dir(&runtime)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                let n = n.to_string_lossy();
                n.starts_with("jff.") && n.ends_with(".sock")
            })
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Sends one command and gives back the reply when it says `"ok":true`.
pub fn request(line: &str) -> Result<Json, String> {
    let path = socket_path().ok_or("jff isn't running here")?;
    let mut stream = UnixStream::connect(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(format!("{line}\n").as_bytes())
        .map_err(|e| e.to_string())?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|e| e.to_string())?;
    let json = Json::parse(reply.trim())?;
    if json.get("ok").and_then(Json::as_bool) == Some(true) {
        Ok(json)
    } else {
        Err(json
            .get("error")
            .and_then(Json::as_str)
            .unwrap_or("jff said no")
            .to_owned())
    }
}

fn text(json: &Json, key: &str) -> Option<String> {
    json.get(key).and_then(Json::as_str).map(str::to_owned)
}

/// The windows that are open, empty when jff doesn't answer.
pub fn windows() -> Vec<Window> {
    request("windows").map_or_else(|_| Vec::new(), |json| parse_windows(&json))
}

pub fn parse_windows(json: &Json) -> Vec<Window> {
    json.get("windows")
        .map(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(|w| Window {
            id: w.get("id").and_then(Json::as_i64).unwrap_or(0),
            app_id: text(w, "app_id").unwrap_or_default(),
            title: text(w, "title").unwrap_or_default(),
            output: text(w, "output"),
            workspace: w.get("workspace").and_then(Json::as_i64),
            tag: text(w, "tag"),
            pid: w.get("pid").and_then(Json::as_i64),
        })
        .collect()
}

/// The monitors jff drives, empty when jff doesn't answer.
pub fn outputs() -> Vec<Output> {
    request("outputs").map_or_else(|_| Vec::new(), |json| parse_outputs(&json))
}

pub fn parse_outputs(json: &Json) -> Vec<Output> {
    json.get("outputs")
        .map(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|o| {
            Some(Output {
                name: text(o, "name")?,
                width: o.get("width").and_then(Json::as_i64).unwrap_or(0),
                height: o.get("height").and_then(Json::as_i64).unwrap_or(0),
            })
        })
        .collect()
}

/// The panels and overlays that exist right now, empty when jff doesn't answer.
pub fn layers() -> Vec<Layer> {
    request("layer-all get").map_or_else(|_| Vec::new(), |json| parse_layers(&json))
}

pub fn parse_layers(json: &Json) -> Vec<Layer> {
    json.get("layers")
        .map(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|l| {
            Some(Layer {
                namespace: text(l, "namespace").filter(|n| !n.is_empty())?,
                layer: text(l, "layer").unwrap_or_default(),
                output: text(l, "output"),
            })
        })
        .collect()
}

/// The panel namespaces, each once (a panel on two displays is one), sorted.
pub fn layer_namespaces(layers: &[Layer]) -> Vec<LayerNamespace> {
    let mut out: Vec<LayerNamespace> = Vec::new();
    for layer in layers {
        let at = match out.iter().position(|n| n.namespace == layer.namespace) {
            Some(at) => at,
            None => {
                out.push(LayerNamespace {
                    namespace: layer.namespace.clone(),
                    layer: layer.layer.clone(),
                    outputs: Vec::new(),
                });
                out.len() - 1
            }
        };
        if let Some(output) = &layer.output {
            if !out[at].outputs.contains(output) {
                out[at].outputs.push(output.clone());
            }
        }
    }
    out.sort_by(|a, b| a.namespace.to_lowercase().cmp(&b.namespace.to_lowercase()));
    out
}

/// The app ids of the open windows, each once, sorted, with how many windows have it.
pub fn app_ids(windows: &[Window]) -> Vec<(String, usize)> {
    let mut ids: Vec<(String, usize)> = Vec::new();
    for window in windows.iter().filter(|w| !w.app_id.is_empty()) {
        match ids.iter_mut().find(|(id, _)| *id == window.app_id) {
            Some((_, count)) => *count += 1,
            None => ids.push((window.app_id.clone(), 1)),
        }
    }
    ids.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_and_outputs() {
        let windows = Json::parse(
            r#"{"ok":true,"windows":[{"id":3,"app_id":"foot","title":"a","output":"DP-1","workspace":1,"tag":null},{"id":4,"app_id":"foot","title":"b","output":null,"workspace":null,"tag":"t"},{"id":5,"app_id":"","title":"c"}]}"#,
        )
        .unwrap();
        let parsed = parse_windows(&windows);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[1].tag.as_deref(), Some("t"));
        assert_eq!(app_ids(&parsed), vec![("foot".to_string(), 2)]);
        let outputs =
            Json::parse(r#"{"ok":true,"outputs":[{"name":"DP-1","width":1920,"height":1080}]}"#)
                .unwrap();
        assert_eq!(parse_outputs(&outputs)[0].name, "DP-1");
    }

    #[test]
    fn reads_layers_and_groups_them_by_namespace() {
        let json = Json::parse(
            r#"{"ok":true,"layers":[
              {"id":1,"namespace":"jfbg","layer":"background","output":"DP-1","x":-1920,"y":0,"width":1920,"height":1080,"hidden":false},
              {"id":45,"namespace":"jfbg","layer":"background","output":"HDMI-A-2","x":-4480,"y":0,"width":2560,"height":1080,"hidden":false},
              {"id":77,"namespace":"JFShell-Top","layer":"top","output":"DP-1","x":-1920,"y":0,"width":1920,"height":32,"hidden":false},
              {"id":79,"namespace":"JFShell-JFRemote","layer":"top","output":"DP-1","hidden":false},
              {"id":80,"namespace":"","layer":"top","output":null}]}"#,
        )
        .unwrap();
        let layers = parse_layers(&json);
        assert_eq!(layers.len(), 4);
        let names = layer_namespaces(&layers);
        let list: Vec<&str> = names.iter().map(|n| n.namespace.as_str()).collect();
        assert_eq!(list, ["jfbg", "JFShell-JFRemote", "JFShell-Top"]);
        assert_eq!(names[0].outputs, ["DP-1", "HDMI-A-2"]);
        assert_eq!(names[0].layer, "background");
    }
}
