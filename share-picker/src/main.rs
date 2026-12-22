//! The share picker of xdg-desktop-portal-hyprland (`screencopy:custom_picker_binary`),
//! asked on the touchscreen.
//!
//! The portal starts it whenever a program wants to share the screen, lists what there is
//! in `XDPH_*` variables and waits for `[SELECTION]<flags>/<what>` on stdout; anything
//! else means no. It hands the question to Touchveil's running overlay (`protocol`).
//! Whenever that does not work (no overlay, no daemon, no
//! question on the screen in time, the overlay went away), it turns into the portal's
//! normal dialog, so sharing never depends on Touchveil.

mod portal;
// Both sides of the protocol, the same file as in Touchveil; the picker uses only one.
#[allow(dead_code)]
mod protocol;

use protocol::{Answer, Request};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;

/// How long the overlay gets to put the question on the screen.
const SHOW_WITHIN: Duration = Duration::from_secs(3);

/// The portal's normal dialog (`TOUCHVEIL_SHARE_FALLBACK` names another, for tests).
const DIALOG: &str = "hyprland-share-picker";

fn main() {
    match ask() {
        Ok(Answer::Pick { pick, token }) => {
            let flags = if token { "r" } else { "" };
            println!("[SELECTION]{flags}/{}", pick.selection());
        }
        Ok(Answer::Deny) => {}
        Ok(_) => dialog(),
        Err(e) => {
            eprintln!("touchveil-share-picker: {e}, using the normal dialog");
            dialog()
        }
    }
}

/// Becomes the normal dialog: same arguments, variables and stdout.
fn dialog() -> ! {
    let program = std::env::var_os("TOUCHVEIL_SHARE_FALLBACK").unwrap_or_else(|| DIALOG.into());
    let err = std::process::Command::new(&program)
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("touchveil-share-picker: {}: {err}", program.display());
    std::process::exit(1);
}

/// Asks the overlay and waits for the answer.
fn ask() -> Result<Answer, String> {
    let list = |name: &str| {
        std::env::var_os(name).map_or(String::new(), |v| v.to_string_lossy().into_owned())
    };
    let req = Request {
        allow_token: std::env::args_os().any(|a| a == "--allow-token"),
        screens: portal::parse_screens(&list("XDPH_OUTPUT_SHARING_LIST")),
        windows: portal::parse_windows(&list("XDPH_WINDOW_SHARING_LIST")),
    };
    let path = protocol::control_path(&socket());
    let mut stream =
        UnixStream::connect(&path).map_err(|e| format!("no overlay ({}: {e})", path.display()))?;
    let io = |e: std::io::Error| format!("overlay: {e}");
    stream.set_write_timeout(Some(SHOW_WITHIN)).map_err(io)?;
    stream.set_read_timeout(Some(SHOW_WITHIN)).map_err(io)?;
    stream.write_all(req.to_text().as_bytes()).map_err(io)?;
    let mut reader = BufReader::new(&stream);
    match answer(&mut reader)? {
        Answer::Shown => {}
        a => return Ok(a),
    }
    // On the screen: now it takes as long as it takes.
    stream.set_read_timeout(None).map_err(io)?;
    answer(&mut reader)
}

fn answer(from: &mut impl BufRead) -> Result<Answer, String> {
    let mut line = String::new();
    from.read_line(&mut line)
        .map_err(|e| format!("no answer from the overlay ({e})"))?;
    match Answer::parse(&line) {
        Some(Answer::Error(e)) => Err(format!("overlay: {e}")),
        Some(a) => Ok(a),
        None if line.is_empty() => Err("the overlay went away".into()),
        None => Err(format!("unexpected answer \"{}\"", line.trim_end())),
    }
}

/// The daemon's socket, from the config like the overlay and the daemon.
fn socket() -> PathBuf {
    #[derive(Default, serde::Deserialize)]
    struct Config {
        socket: Option<PathBuf>,
    }
    let user = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
    user.into_iter()
        .map(|d| d.join("touchveil"))
        .chain([PathBuf::from("/etc/touchveil")])
        .find_map(|d| std::fs::read_to_string(d.join("config.toml")).ok())
        .and_then(|s| toml::from_str::<Config>(&s).ok())
        .and_then(|c| c.socket)
        .unwrap_or_else(|| {
            let dir = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
            PathBuf::from(dir).join("touchveil.sock")
        })
}
