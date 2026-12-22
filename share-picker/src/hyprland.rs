//! Order and workspace of the windows, from Hyprland's command socket.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub workspace: String,
    /// 0: focused now, 1: before that, ...
    pub recent: u32,
}

#[derive(serde::Deserialize)]
struct Client {
    address: String,
    workspace: Workspace,
    #[serde(rename = "focusHistoryID")]
    recent: i64,
}

#[derive(serde::Deserialize)]
struct Workspace {
    name: String,
}

/// All windows by address; empty if Hyprland does not answer.
pub fn windows() -> HashMap<u64, Info> {
    ask().map_or_else(HashMap::new, |json| parse(&json))
}

fn ask() -> Option<String> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?);
    let mut s = UnixStream::connect(dir.join(".socket.sock")).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    s.write_all(b"j/clients").ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

fn parse(json: &str) -> HashMap<u64, Info> {
    let clients: Vec<Client> = serde_json::from_str(json).unwrap_or_default();
    clients
        .into_iter()
        .filter_map(|c| {
            let address = u64::from_str_radix(c.address.strip_prefix("0x")?, 16).ok()?;
            let info = Info {
                workspace: c.workspace.name,
                recent: u32::try_from(c.recent).unwrap_or(u32::MAX),
            };
            Some((address, info))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn clients() {
        let c = super::parse(
            r#"[{"address": "0x5a00", "workspace": {"id": 2, "name": "2"}, "focusHistoryID": 1, "title": "x"}]"#,
        );
        assert_eq!(c[&0x5a00].workspace, "2");
        assert_eq!(c[&0x5a00].recent, 1);
        assert!(super::parse("unknown request").is_empty());
    }
}
