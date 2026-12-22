//! What the picker and Touchveil's overlay say to each other over the overlay's control
//! socket. Touchveil has the same code (`touchveil_common::share`): keep them equal.
//!
//! Request, one line each, fields separated by tabs (tab, newline and backslash in them
//! escaped with a backslash):
//!
//! ```text
//! share <0|1>                          1: the portal suggests a restore token
//! screen <name> <width> <height>       a monitor (logical size)
//! window <id> <address> <class> <title>
//! end
//! ```
//!
//! Answers: `shown` once the question is on the touchscreen, then one of `pick <0|1>
//! <screen:NAME | window:ID>` (1: allow a restore token), `deny` or `dialog` (use the
//! normal dialog). `error: ...` instead of any of them: the question cannot be shown.
//! Closing the connection withdraws the question.

use std::io::BufRead;
use std::path::{Path, PathBuf};

/// First word of a request.
const KEYWORD: &str = "share";

/// Most lines a request may have (monitors and windows).
const MAX_LINES: usize = 1000;

/// The overlay's control socket for the daemon socket `sock`.
pub fn control_path(sock: &Path) -> PathBuf {
    sock.with_extension("overlay.sock")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    /// Logical size, 0 if unknown.
    pub size: (u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The portal's number for it.
    pub id: u32,
    /// Hyprland's address, 0 if unknown.
    pub address: u64,
    pub class: String,
    pub title: String,
}

/// What can be shared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub allow_token: bool,
    /// Empty if the portal does not list them (before 1.5).
    pub screens: Vec<Screen>,
    pub windows: Vec<Window>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Screen(String),
    Window(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Shown,
    Pick { pick: Pick, token: bool },
    Deny,
    Dialog,
    Error(String),
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c) => c,
                None => '\\',
            },
            c => c,
        });
    }
    out
}

impl Request {
    /// The request as sent, `end` included.
    pub fn to_text(&self) -> String {
        let mut out = format!("{KEYWORD}\t{}\n", u8::from(self.allow_token));
        for s in &self.screens {
            let (w, h) = s.size;
            out += &format!("screen\t{}\t{w}\t{h}\n", escape(&s.name));
        }
        for w in &self.windows {
            out += &format!(
                "window\t{}\t{}\t{}\t{}\n",
                w.id,
                w.address,
                escape(&w.class),
                escape(&w.title)
            );
        }
        out + "end\n"
    }

    /// Reads the rest of a request whose first line is `first`.
    pub fn read(first: &str, from: &mut impl BufRead) -> Result<Self, String> {
        let mut req = Request {
            allow_token: match first.trim_end().split_once('\t') {
                Some((KEYWORD, "0")) => false,
                Some((KEYWORD, "1")) => true,
                _ => return Err(format!("bad share request \"{}\"", first.trim_end())),
            },
            ..Default::default()
        };
        for _ in 0..MAX_LINES {
            let mut line = String::new();
            let n = from.read_line(&mut line).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("share request ends early".into());
            }
            let line = line.trim_end_matches('\n');
            let fields: Vec<&str> = line.split('\t').collect();
            let bad = || format!("bad line in share request: \"{line}\"");
            match fields[..] {
                ["end"] => return Ok(req),
                ["screen", name, w, h] => req.screens.push(Screen {
                    name: unescape(name),
                    size: (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?),
                }),
                ["window", id, address, class, title] => req.windows.push(Window {
                    id: id.parse().map_err(|_| bad())?,
                    address: address.parse().map_err(|_| bad())?,
                    class: unescape(class),
                    title: unescape(title),
                }),
                _ => return Err(bad()),
            }
        }
        Err("share request is too long".into())
    }
}

impl Pick {
    /// As the portal wants it (`screen:DP-1`, `window:1234`).
    pub fn selection(&self) -> String {
        match self {
            Pick::Screen(name) => format!("screen:{name}"),
            Pick::Window(id) => format!("window:{id}"),
        }
    }
}

impl Answer {
    pub fn line(&self) -> String {
        match self {
            Answer::Shown => "shown".into(),
            Answer::Pick { pick, token } => {
                format!("pick {} {}", u8::from(*token), escape(&pick.selection()))
            }
            Answer::Deny => "deny".into(),
            Answer::Dialog => "dialog".into(),
            Answer::Error(e) => format!("error: {}", escape(e)),
        }
    }

    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim_end_matches('\n');
        Some(match line {
            "shown" => Answer::Shown,
            "deny" => Answer::Deny,
            "dialog" => Answer::Dialog,
            _ => {
                if let Some(e) = line.strip_prefix("error: ") {
                    return Some(Answer::Error(unescape(e)));
                }
                let (token, pick) = line.strip_prefix("pick ")?.split_once(' ')?;
                let pick = unescape(pick);
                let pick = match pick.split_once(':')? {
                    ("screen", name) if !name.is_empty() => Pick::Screen(name.into()),
                    ("window", id) => Pick::Window(id.parse().ok()?),
                    _ => return None,
                };
                Answer::Pick {
                    pick,
                    token: match token {
                        "0" => false,
                        "1" => true,
                        _ => return None,
                    },
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_answers_survive_the_socket() {
        let req = Request {
            allow_token: true,
            screens: vec![Screen {
                name: "DP-1".into(),
                size: (2560, 1440),
            }],
            windows: vec![Window {
                id: 7,
                address: 0x5a00,
                class: "foot".into(),
                title: "a\tb\\n\nend\n".into(),
            }],
        };
        let text = req.to_text();
        assert_eq!(text.lines().count(), 4);
        let (first, rest) = text.split_once('\n').unwrap();
        assert_eq!(Request::read(first, &mut rest.as_bytes()), Ok(req));
        assert!(Request::read("share\t0", &mut "screen\tDP-1\n".as_bytes()).is_err());
        assert!(Request::read("share\t0", &mut "".as_bytes()).is_err());
        assert!(Request::read("share", &mut "end\n".as_bytes()).is_err());

        for a in [
            Answer::Shown,
            Answer::Deny,
            Answer::Dialog,
            Answer::Error("no\ndaemon".into()),
            Answer::Pick {
                pick: Pick::Screen("my screen:1".into()),
                token: true,
            },
            Answer::Pick {
                pick: Pick::Window(7),
                token: false,
            },
        ] {
            assert_eq!(Answer::parse(&a.line()), Some(a));
        }
        assert_eq!(Answer::parse("pick 1 window:x"), None);
        assert_eq!(Answer::parse(""), None);
    }
}
