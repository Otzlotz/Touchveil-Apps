//! What the program plays, over MPRIS on the session bus: browsers offer it for every
//! page with sound. Runs in a thread, so a slow program does not hold up the picture.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};
use zbus::zvariant::OwnedValue;

const LOOK_EVERY: Duration = Duration::from_millis(500);
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Clone, Copy, Debug)]
pub enum Command {
    /// Seconds, back if negative.
    Seek(i64),
    /// Pauses what plays, until `Resume`.
    Leave,
    /// Plays on, but only what `Leave` had paused.
    Return,
    /// Whether `seekable` is wanted; looking for it costs a little.
    Watch(bool),
}

pub struct Media {
    commands: Sender<Command>,
    seekable: Arc<Mutex<bool>>,
    watched: bool,
}

impl Media {
    /// `pid`: the program; only players of it and its children count.
    pub fn new(pid: u32) -> Self {
        let (commands, rx) = std::sync::mpsc::channel();
        let seekable = Arc::new(Mutex::new(false));
        let shared = seekable.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(pid, rx, &shared) {
                eprintln!("touchveil-window: no media controls: {e}");
            }
            *shared.lock().unwrap() = false;
        });
        Self {
            commands,
            seekable,
            watched: false,
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Keeps `seekable` up to date, or stops that.
    pub fn watch(&mut self, watch: bool) {
        if watch != self.watched {
            self.watched = watch;
            self.send(Command::Watch(watch));
        }
    }

    /// Something with a length is open, playing or paused. Only while watched.
    pub fn seekable(&self) -> bool {
        *self.seekable.lock().unwrap()
    }
}

fn run(pid: u32, commands: Receiver<Command>, seekable: &Mutex<bool>) -> zbus::Result<()> {
    let bus = Connection::session()?;
    let dbus = DBusProxy::new(&bus)?;
    let mut paused = false;
    let mut every = Duration::MAX;
    loop {
        let command = match commands.recv_timeout(every) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if let Some(Command::Watch(watch)) = command {
            every = if watch { LOOK_EVERY } else { Duration::MAX };
            if !watch {
                *seekable.lock().unwrap() = false;
                continue;
            }
        }
        let player = find(&bus, &dbus, pid);
        *seekable.lock().unwrap() = player.as_ref().is_some_and(has_length);
        let (Some(player), Some(command)) = (player, command) else {
            continue;
        };
        let playing = || {
            player
                .get_property::<String>("PlaybackStatus")
                .is_ok_and(|s| s == "Playing")
        };
        // The program may refuse; there is nothing to do about it then.
        let _ = match command {
            Command::Seek(seconds) => player.call_method("Seek", &(seconds * 1_000_000)).map(drop),
            Command::Leave if playing() => {
                paused = true;
                player.call_method("Pause", &()).map(drop)
            }
            Command::Return if std::mem::take(&mut paused) => {
                player.call_method("Play", &()).map(drop)
            }
            Command::Leave | Command::Return | Command::Watch(_) => Ok(()),
        };
    }
}

fn find<'a>(bus: &Connection, dbus: &DBusProxy, pid: u32) -> Option<Proxy<'a>> {
    let names = dbus.list_names().ok()?;
    let name = names.into_iter().find(|n| {
        n.starts_with("org.mpris.MediaPlayer2.")
            && dbus
                .get_connection_unix_process_id((**n).clone())
                .is_ok_and(|p| descends(p, pid))
    })?;
    // Not cached: the position and the length change without a signal.
    zbus::blocking::proxy::Builder::new(bus)
        .destination(name)
        .and_then(|b| b.path("/org/mpris/MediaPlayer2"))
        .and_then(|b| b.interface(PLAYER))
        .and_then(|b| b.cache_properties(zbus::proxy::CacheProperties::No).build())
        .ok()
}

fn has_length(player: &Proxy) -> bool {
    player
        .get_property::<HashMap<String, OwnedValue>>("Metadata")
        .ok()
        .and_then(|m| i64::try_from(m.get("mpris:length")?).ok())
        .is_some_and(|length| length > 0)
}

/// Whether process `pid` is `ancestor` or was started by it.
fn descends(mut pid: u32, ancestor: u32) -> bool {
    while pid > 1 {
        if pid == ancestor {
            return true;
        }
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        // "pid (name) state parent ..."; the name may hold spaces and brackets.
        let Some(parent) = stat
            .rsplit(')')
            .next()
            .and_then(|s| s.split_whitespace().nth(1)?.parse().ok())
        else {
            return false;
        };
        pid = parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestors() {
        let me = std::process::id();
        assert!(descends(me, me));
        assert!(descends(me, std::os::unix::process::parent_id()));
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        assert!(descends(child.id(), me) && !descends(me, child.id()));
        let _ = child.kill();
        let _ = child.wait();
    }
}
