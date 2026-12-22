//! What the picker needs to know about the running Touchveil: is it there, on which
//! monitor, and does it show touch apps without asking.

use std::os::unix::net::UnixStream;
use std::path::PathBuf;

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Config {
    socket: Option<PathBuf>,
    overlay: Overlay,
    streams: Streams,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Overlay {
    monitor: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(default)]
struct Streams {
    app_mode: bool,
    ask: bool,
    always_show: Vec<String>,
}

impl Default for Streams {
    fn default() -> Self {
        Streams {
            app_mode: true,
            ask: true,
            always_show: Vec::new(),
        }
    }
}

pub struct Touchveil(Config);

impl Touchveil {
    /// Reads Touchveil's config (defaults without one).
    pub fn load() -> Self {
        let user = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
        let text = user
            .into_iter()
            .chain([PathBuf::from("/etc")])
            .find_map(|d| std::fs::read_to_string(d.join("touchveil/config.toml")).ok());
        Self::parse(&text.unwrap_or_default())
    }

    fn parse(text: &str) -> Self {
        Touchveil(toml::from_str(text).unwrap_or_default())
    }

    /// The overlay runs: its control socket (next to the daemon's) answers.
    pub fn running(&self) -> bool {
        let daemon = self.0.socket.clone().unwrap_or_else(|| {
            let dir = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
            PathBuf::from(dir).join("touchveil.sock")
        });
        UnixStream::connect(daemon.with_extension("overlay.sock")).is_ok()
    }

    /// Touch apps may ask to be shown.
    pub fn shows_apps(&self) -> bool {
        self.0.streams.app_mode && self.0.streams.ask
    }

    /// `title` is shown without a box asking first.
    pub fn always_shows(&self, title: &str) -> bool {
        self.0.streams.always_show.iter().any(|t| t == title)
    }

    /// The touchscreen's monitor, if the config names it.
    pub fn monitor(&self) -> Option<&str> {
        self.0.overlay.monitor.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config() {
        let t = Touchveil::parse("");
        assert!(t.shows_apps() && !t.always_shows("Share screen"));
        let t = Touchveil::parse(
            "[overlay]\nmonitor = \"DP-3\"\nsize = 0.5\n[streams]\nalways_show = [\"Share screen\"]\n",
        );
        assert!(t.shows_apps() && t.always_shows("Share screen"));
        assert_eq!(t.monitor(), Some("DP-3"));
        assert!(!Touchveil::parse("[streams]\nask = false\n").shows_apps());
    }
}
