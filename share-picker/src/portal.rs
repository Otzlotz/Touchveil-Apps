//! The lists of xdg-desktop-portal-hyprland: what can be shared, in `XDPH_*` variables.

use crate::protocol::{Screen, Window};

/// The portal's window list (`XDPH_WINDOW_SHARING_LIST`):
/// `ID[HC>]class[HT>]title[HE>]address[HA>]` one after the other.
pub fn parse_windows(list: &str) -> Vec<Window> {
    let mut out = Vec::new();
    let mut rest = list;
    let mut take = |sep: &str| {
        let (field, tail) = rest.split_once(sep)?;
        rest = tail;
        Some(field)
    };
    while let (Some(id), Some(class), Some(title), Some(address)) =
        (take("[HC>]"), take("[HT>]"), take("[HE>]"), take("[HA>]"))
    {
        if let Ok(id) = id.parse() {
            out.push(Window {
                id,
                address: address.parse().unwrap_or(0),
                class: class.into(),
                title: title.into(),
            });
        }
    }
    out
}

/// The portal's monitor list (`XDPH_OUTPUT_SHARING_LIST`, since 1.5):
/// `<length of name>:<name>:x:y:width:height;` one after the other.
pub fn parse_screens(list: &str) -> Vec<Screen> {
    fn one(list: &str) -> Option<(Screen, &str)> {
        let (len, rest) = list.split_once(':')?;
        let len: usize = len.parse().ok()?;
        let name = rest.get(..len)?;
        let (geometry, rest) = rest.get(len..)?.strip_prefix(':')?.split_once(';')?;
        let mut size = geometry.split(':').skip(2).map(|v| v.parse().ok());
        let size = (size.next()??, size.next()??);
        Some((
            Screen {
                name: name.into(),
                size,
            },
            rest,
        ))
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
    fn portal_lists() {
        let w = parse_windows(
            "12[HC>]firefox[HT>]A: tab\nB[HE>]93824[HA>]4294967295[HC>][HT>][HE>]0[HA>]",
        );
        assert_eq!(w.len(), 2);
        assert_eq!((w[0].id, w[0].address), (12, 93824));
        assert_eq!(w[0].title, "A: tab\nB");
        assert_eq!(w[1].id, u32::MAX);
        assert_eq!(parse_windows("").len(), 0);
        assert_eq!(parse_windows("1[HC>]cut off").len(), 0);

        let s = parse_screens("4:DP-1:0:0:2560:1440;5:a:b;c:-2560:0:1920:1080;");
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].name.as_str(), s[0].size), ("DP-1", (2560, 1440)));
        assert_eq!((s[1].name.as_str(), s[1].size), ("a:b;c", (1920, 1080)));
        assert_eq!(parse_screens("9:DP-1:0:0:1:1;"), []);
        assert_eq!(parse_screens(""), []);
    }
}
