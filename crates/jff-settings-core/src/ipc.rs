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
}

/// A monitor as `outputs` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub width: i64,
    pub height: i64,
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
    stream.read_to_string(&mut reply).map_err(|e| e.to_string())?;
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
        let outputs = Json::parse(r#"{"ok":true,"outputs":[{"name":"DP-1","width":1920,"height":1080}]}"#).unwrap();
        assert_eq!(parse_outputs(&outputs)[0].name, "DP-1");
    }
}
