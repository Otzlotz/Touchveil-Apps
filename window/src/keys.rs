//! The on-screen keyboard: which keys there are and where. Touchveil draws them as
//! buttons over the picture.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Char(char),
    /// Upper case for one letter.
    Shift,
    Symbols,
    /// A key of the real keyboard (evdev code).
    Key(u32),
    Hide,
}

pub const BACKSPACE: u32 = 14;
pub const ENTER: u32 = 28;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layer {
    pub shift: bool,
    pub symbols: bool,
}

pub struct Key {
    pub label: String,
    /// x, y, width, height from 0 to 1.
    pub rect: [f32; 4],
    pub action: Action,
}

/// The keyboard starts here; above it the program stays usable.
pub const TOP: f32 = 0.42;
const GAP: (f32, f32) = (0.004, 0.012);

const QWERTY: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,."];
const QWERTZ: [&str; 4] = ["1234567890ß", "qwertzuiopü", "asdfghjklöä", "yxcvbnm,."];
const SYMBOLS: [&str; 4] = ["1234567890", "!\"§$%&/()=", "+*#~<>|\\{}", "[]?:;_€^°"];

pub fn keys(german: bool, layer: Layer) -> Vec<Key> {
    let letters = match (layer.symbols, german) {
        (true, _) => SYMBOLS,
        (false, true) => QWERTZ,
        (false, false) => QWERTY,
    };
    let mut rows: Vec<Vec<(String, f32, Action)>> = letters
        .iter()
        .map(|row| {
            row.chars()
                .map(|c| {
                    // ß has no single upper case letter.
                    let c = if layer.shift && c != 'ß' {
                        c.to_uppercase().next().unwrap_or(c)
                    } else {
                        c
                    };
                    (c.to_string(), 1.0, Action::Char(c))
                })
                .collect()
        })
        .collect();
    let shift = if layer.shift { "SHIFT" } else { "Shift" };
    rows[3].insert(0, (shift.into(), 1.0, Action::Shift));
    rows[3].push(("⌫".into(), 1.0, Action::Key(BACKSPACE)));
    let symbols = if layer.symbols { "abc" } else { "&!?" };
    rows.push(vec![
        (symbols.into(), 1.5, Action::Symbols),
        ("@".into(), 1.0, Action::Char('@')),
        ("-".into(), 1.0, Action::Char('-')),
        ("Space".into(), 4.5, Action::Char(' ')),
        ("Enter".into(), 2.0, Action::Key(ENTER)),
        ("Hide".into(), 1.0, Action::Hide),
    ]);

    let height = (1.0 - TOP) / rows.len() as f32;
    let mut keys = Vec::new();
    for (r, row) in rows.into_iter().enumerate() {
        let units: f32 = row.iter().map(|k| k.1).sum();
        let mut x = 0.0;
        for (label, unit, action) in row {
            let width = unit / units;
            keys.push(Key {
                label,
                rect: [
                    x + GAP.0 / 2.0,
                    TOP + r as f32 * height + GAP.1 / 2.0,
                    width - GAP.0,
                    height - GAP.1,
                ],
                action,
            });
            x += width;
        }
    }
    keys
}

/// From the language settings, as `LC_ALL`, `LC_CTYPE`, `LANG`.
pub fn is_german(vars: [Option<String>; 3]) -> bool {
    vars.into_iter()
        .flatten()
        .find(|v| !v.is_empty())
        .is_some_and(|v| v.starts_with("de"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_fill_the_lower_part_without_overlap() {
        for german in [false, true] {
            for (shift, symbols) in [(false, false), (true, false), (false, true)] {
                let keys = keys(german, Layer { shift, symbols });
                assert!(
                    keys.len() <= 60,
                    "Touchveil takes 64 buttons, some are for the program"
                );
                for (i, a) in keys.iter().enumerate() {
                    let [x, y, w, h] = a.rect;
                    assert!(
                        x >= 0.0 && y >= TOP && x + w <= 1.0 && y + h <= 1.0,
                        "{}",
                        a.label
                    );
                    for b in &keys[..i] {
                        let [bx, by, bw, bh] = b.rect;
                        assert!(
                            x >= bx + bw || bx >= x + w || y >= by + bh || by >= y + h,
                            "{} on {}",
                            a.label,
                            b.label
                        );
                    }
                }
            }
        }
        let has = |german, shift, c| {
            keys(
                german,
                Layer {
                    shift,
                    symbols: false,
                },
            )
            .iter()
            .any(|k| k.action == Action::Char(c))
        };
        assert!(
            has(true, false, 'ö')
                && has(true, true, 'Ö')
                && has(true, true, 'ß')
                && !has(false, false, 'ö')
        );
    }

    #[test]
    fn german_from_the_language() {
        let v = |s: &str| Some(s.to_string());
        assert!(is_german([None, None, v("de_DE.UTF-8")]));
        assert!(is_german([v(""), v("de_AT.UTF-8"), v("en_US.UTF-8")]));
        assert!(!is_german([v("en_US.UTF-8"), None, v("de_DE.UTF-8")]));
        assert!(!is_german([None, None, None]));
    }
}
