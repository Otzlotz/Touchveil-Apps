//! What xdg-desktop-portal-hyprland offers in `XDPH_*` variables, and its answer format.

/// Something that can be shared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Screen {
        name: String,
        /// Logical size, 0 if unknown.
        size: (u32, u32),
    },
    Window {
        /// The portal's number for it.
        id: u32,
        /// Hyprland's address, 0 if unknown.
        address: u64,
        class: String,
        title: String,
    },
}

impl Source {
    /// The line the portal waits for. `token`: the program may share the same again
    /// without asking.
    pub fn selection(&self, token: bool) -> String {
        let flags = if token { "r" } else { "" };
        match self {
            Source::Screen { name, .. } => format!("[SELECTION]{flags}/screen:{name}"),
            Source::Window { id, .. } => format!("[SELECTION]{flags}/window:{id}"),
        }
    }
}

/// `XDPH_WINDOW_SHARING_LIST`: `ID[HC>]class[HT>]title[HE>]address[HA>]`, repeated.
pub fn windows(list: &str) -> Vec<Source> {
    let mut rest = list;
    let mut take = |end: &str| {
        let (field, tail) = rest.split_once(end)?;
        rest = tail;
        Some(field)
    };
    let mut out = Vec::new();
    while let (Some(id), Some(class), Some(title), Some(address)) =
        (take("[HC>]"), take("[HT>]"), take("[HE>]"), take("[HA>]"))
    {
        if let Ok(id) = id.parse() {
            out.push(Source::Window {
                id,
                address: address.parse().unwrap_or(0),
                class: class.into(),
                title: title.into(),
            });
        }
    }
    out
}

/// `XDPH_OUTPUT_SHARING_LIST` (portal 1.5 and later):
/// `<bytes of name>:<name>:x:y:width:height;`, repeated.
pub fn screens(list: &str) -> Vec<Source> {
    fn one(list: &str) -> Option<(Source, &str)> {
        let (len, rest) = list.split_once(':')?;
        let len: usize = len.parse().ok()?;
        let name = rest.get(..len)?.to_string();
        let (geometry, rest) = rest.get(len..)?.strip_prefix(':')?.split_once(';')?;
        let mut size = geometry.split(':').skip(2).map(|v| v.parse().ok());
        let size = (size.next()??, size.next()??);
        Some((Source::Screen { name, size }, rest))
    }
    let mut out = Vec::new();
    let mut rest = list;
    while let Some((screen, tail)) = one(rest) {
        out.push(screen);
        rest = tail;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_answers() {
        let w = windows("12[HC>]foot[HT>]a: b\nc[HE>]93824[HA>]4294967295[HC>][HT>][HE>]0[HA>]");
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].selection(true), "[SELECTION]r/window:12");
        assert_eq!(w[1].selection(false), "[SELECTION]/window:4294967295");
        assert_eq!(windows("1[HC>]cut off"), []);

        let s = screens("4:DP-1:0:0:2560:1440;5:a:b;c:-2560:0:1920:1080;");
        let screen = |name: &str, size| Source::Screen {
            name: name.into(),
            size,
        };
        assert_eq!(
            s,
            [screen("DP-1", (2560, 1440)), screen("a:b;c", (1920, 1080))]
        );
        assert_eq!(s[0].selection(false), "[SELECTION]/screen:DP-1");
        assert_eq!(screens("9:DP-1:0:0:1:1;"), []);
    }
}
