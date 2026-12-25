//! Command line.

pub const USAGE: &str =
    "usage: touchveil-window [--title=NAME] [--size=2560x720] [--fps=60] [--no-ask] PROGRAM [ARGS]";

#[derive(Debug, PartialEq)]
pub struct Options {
    pub title: String,
    pub size: (u32, u32),
    pub fps: u32,
    pub ask: bool,
    pub program: Vec<String>,
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut o = Options {
            title: String::new(),
            size: (2560, 720),
            fps: 60,
            ask: true,
            program: Vec::new(),
        };
        let mut args = args.peekable();
        while let Some(arg) = args.next_if(|a| a.starts_with("--")) {
            let bad = || format!("{arg}?\n{USAGE}");
            match arg.split_once('=') {
                None if arg == "--" => break,
                None if arg == "--no-ask" => o.ask = false,
                Some(("--title", v)) => o.title = v.into(),
                Some(("--size", v)) => {
                    let (w, h) = v.split_once('x').ok_or_else(bad)?;
                    o.size = (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?);
                }
                Some(("--fps", v)) => o.fps = v.parse().map_err(|_| bad())?,
                _ => return Err(bad()),
            }
        }
        o.program = args.collect();
        let Some(program) = o.program.first() else {
            return Err(USAGE.into());
        };
        if o.title.is_empty() {
            o.title = program.rsplit('/').next().unwrap_or(program).into();
        }
        let side = 64..=touchveil::MAX_SIDE;
        if !side.contains(&o.size.0) || !side.contains(&o.size.1) {
            return Err(format!("--size: 64x64 to {0}x{0}", touchveil::MAX_SIDE));
        }
        if !(1..=240).contains(&o.fps) {
            return Err("--fps: 1 to 240".into());
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        Options::parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn command_line() {
        let o = parse("/usr/bin/firefox --kiosk").unwrap();
        assert_eq!(
            (o.title.as_str(), o.size, o.fps, o.ask),
            ("firefox", (2560, 720), 60, true)
        );
        assert_eq!(o.program, ["/usr/bin/firefox", "--kiosk"]);
        let o = parse("--title=Web --size=1280x800 --fps=30 --no-ask -- --odd").unwrap();
        assert_eq!(
            (o.title.as_str(), o.size, o.fps, o.ask),
            ("Web", (1280, 800), 30, false)
        );
        assert_eq!(o.program, ["--odd"]);
        for bad in [
            "",
            "--size=1x1 a",
            "--size=9 a",
            "--fps=0 a",
            "--what a",
            "--no-ask",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
