//! Runs the picker like the portal does, with a stand-in for Touchveil's overlay and for
//! the normal dialog.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

struct Setup {
    dir: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("share-picker-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("config/touchveil")).unwrap();
        let dialog = dir.join("dialog");
        std::fs::write(&dialog, "#!/bin/sh\necho \"dialog $*\"\n").unwrap();
        std::fs::set_permissions(&dialog, PermissionsExt::from_mode(0o755)).unwrap();
        Setup { dir }
    }

    fn overlay(&self, name: &str) -> UnixListener {
        UnixListener::bind(self.dir.join(name)).unwrap()
    }

    fn picker(&self, args: &[&str]) -> Child {
        Command::new(env!("CARGO_BIN_EXE_touchveil-share-picker"))
            .args(args)
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("XDG_CONFIG_HOME", self.dir.join("config"))
            .env("TOUCHVEIL_SHARE_FALLBACK", self.dir.join("dialog"))
            .env("XDPH_OUTPUT_SHARING_LIST", "4:DP-1:0:0:2560:1440;")
            .env(
                "XDPH_WINDOW_SHARING_LIST",
                "7[HC>]foot[HT>]a\tb\nc[HE>]23040[HA>]",
            )
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Takes the picker's connection and reads its request.
fn request(overlay: &UnixListener) -> (UnixStream, Vec<String>) {
    let stream = overlay.accept().unwrap().0;
    let mut lines = Vec::new();
    for line in BufReader::new(&stream).lines() {
        let line = line.unwrap();
        if line == "end" {
            break;
        }
        lines.push(line);
    }
    (stream, lines)
}

fn printed(picker: Child) -> String {
    let out = picker.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn passes_the_lists_on_and_prints_the_choice() {
    let s = Setup::new("choice");
    // The daemon's socket from Touchveil's config, the overlay's next to it.
    let config = format!(
        "socket = {:?}\n[overlay]\nsize = 0.5\n",
        s.dir.join("tv.sock")
    );
    std::fs::write(s.dir.join("config/touchveil/config.toml"), config).unwrap();
    let overlay = s.overlay("tv.overlay.sock");
    for (args, answer, want) in [
        (
            &["--allow-token"][..],
            "pick 1 screen:DP-1",
            "[SELECTION]r/screen:DP-1\n",
        ),
        (&[], "pick 0 window:7", "[SELECTION]/window:7\n"),
        (&[], "deny", ""),
    ] {
        let picker = s.picker(args);
        let (mut stream, lines) = request(&overlay);
        assert_eq!(
            lines,
            [
                format!("share\t{}", args.len()).as_str(),
                "screen\tDP-1\t2560\t1440",
                "window\t7\t23040\tfoot\ta\\tb\\nc",
            ]
        );
        write!(stream, "shown\n{answer}\n").unwrap();
        assert_eq!(printed(picker), want);
    }
}

#[test]
fn everything_else_leads_to_the_normal_dialog() {
    let s = Setup::new("dialog");
    // No overlay.
    assert_eq!(
        printed(s.picker(&["--allow-token"])),
        "dialog --allow-token\n"
    );
    let overlay = s.overlay("touchveil.overlay.sock");
    // Asked for, an error, an overlay that does not know the request or goes away.
    for answer in [
        "shown\ndialog\n",
        "error: no daemon\n",
        "what?\n",
        "shown\n",
        "",
    ] {
        let picker = s.picker(&[]);
        let (mut stream, _) = request(&overlay);
        stream.write_all(answer.as_bytes()).unwrap();
        drop(stream);
        assert_eq!(printed(picker), "dialog \n", "{answer:?}");
    }
    // The question does not appear in time.
    let picker = s.picker(&[]);
    let _open = request(&overlay);
    assert_eq!(printed(picker), "dialog \n");
}
