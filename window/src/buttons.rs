//! Touchveil's buttons over the picture: the on-screen keyboard while a text field waits
//! for text, the jumps beside a fullscreen video, and *Back*.

use crate::keys::{self, Action, Key, Layer};
use crate::media::{Command, Media};
use crate::state::State;
use std::time::{Duration, Instant};
use touchveil::{Button, Event, Surface};

/// How long a key must be held to repeat, and how fast it then does.
const REPEAT_AFTER: Duration = Duration::from_millis(450);
const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// The buttons that are not keys, after the largest keyboard.
const BACK: u32 = 62;
const JUMP_BACK: u32 = 63;
const JUMP_ON: u32 = 64;
const JUMP: i64 = 10;
const ALT: u32 = 56;
const LEFT: u32 = 105;

/// Beside a centered 16:9 video, or over its edges if there is no room.
fn jump_places((width, height): (u32, u32)) -> [[f32; 4]; 2] {
    let side = (width as f32 - height as f32 * 16.0 / 9.0) / 2.0 / width as f32;
    let w = (side * 0.7).max(0.09);
    let left = ((side - w) / 2.0).max(0.01);
    [[left, 0.2, w, 0.6], [1.0 - left - w, 0.2, w, 0.6]]
}

pub struct Buttons {
    pub media: Media,
    /// The buttons that are not keys and on screen now.
    others: Vec<u32>,
    german: bool,
    layer: Layer,
    /// The keys on screen; key `i` is button `i + 1`.
    keys: Vec<Key>,
    shown: Option<Layer>,
    /// Hidden by hand, until the text field loses the focus.
    hidden: bool,
    held: Option<(u32, u32, Instant)>,
}

impl Buttons {
    pub fn new(media: Media) -> Self {
        Self {
            media,
            others: Vec::new(),
            german: keys::is_german(["LC_ALL", "LC_CTYPE", "LANG"].map(|v| std::env::var(v).ok())),
            layer: Layer::default(),
            keys: Vec::new(),
            shown: None,
            hidden: false,
            held: None,
        }
    }

    /// Whether the event was for a button.
    pub fn handle(&mut self, event: Event, state: &mut State) -> bool {
        match event {
            // Keys act when the finger comes down: typing is faster that way.
            Event::ButtonDown { id: JUMP_BACK } => self.media.send(Command::Seek(-JUMP)),
            Event::ButtonDown { id: JUMP_ON } => self.media.send(Command::Seek(JUMP)),
            Event::ButtonUp { id: BACK } => state.press(LEFT, &[ALT]),
            Event::ButtonDown { id } => {
                if let Some(action) = self.keys.get(id as usize - 1).map(|k| k.action) {
                    self.press(id, action, state);
                }
            }
            Event::ButtonUp { id } | Event::ButtonCancel { id } => {
                self.held = self.held.filter(|(held, ..)| *held != id);
            }
            _ => return false,
        }
        true
    }

    fn press(&mut self, id: u32, action: Action, state: &mut State) {
        match action {
            Action::Char(c) => {
                state.text_input.commit(c.encode_utf8(&mut [0; 4]));
                self.layer.shift = false;
            }
            Action::Shift => self.layer.shift = !self.layer.shift,
            Action::Symbols => {
                self.layer = Layer {
                    symbols: !self.layer.symbols,
                    shift: false,
                };
            }
            Action::Key(key) => {
                state.press(key, &[]);
                if key == keys::BACKSPACE {
                    self.held = Some((id, key, Instant::now() + REPEAT_AFTER));
                }
            }
            Action::Hide => self.hidden = true,
        }
    }

    /// Shows, changes or takes away what no longer fits.
    pub fn update(&mut self, surface: &Surface, state: &mut State) -> Result<(), touchveil::Error> {
        if let Some((id, key, at)) = self.held.filter(|(.., at)| Instant::now() >= *at) {
            state.press(key, &[]);
            self.held = Some((id, key, at + REPEAT_EVERY));
        }
        self.update_others(surface, state)?;
        let active = state.text_input.active();
        if !active {
            self.hidden = false;
        }
        let wanted = (active && !self.hidden).then_some(self.layer);
        if wanted == self.shown {
            return Ok(());
        }
        let old = std::mem::take(&mut self.keys);
        if let Some(layer) = wanted {
            self.keys = keys::keys(self.german, layer);
        } else {
            self.layer = Layer::default();
            self.held = None;
        }
        for (i, key) in self.keys.iter().enumerate() {
            let same = old
                .get(i)
                .is_some_and(|o| o.label == key.label && o.rect == key.rect);
            if self.shown.is_none() || !same {
                surface.set_button(i as u32 + 1, &Button::new(&key.label, key.rect))?;
            }
        }
        for i in self.keys.len()..old.len() {
            surface.remove_button(i as u32 + 1)?;
        }
        self.shown = wanted;
        state.dirty = true;
        state.covered = wanted.map(|_| keys::TOP);
        Ok(())
    }

    fn update_others(&mut self, surface: &Surface, state: &State) -> Result<(), touchveil::Error> {
        let [back, on] = jump_places((surface.width(), surface.height()));
        let typing = self.shown.is_some();
        let jumps = state.fullscreen && !typing && self.media.seekable();
        let all = [
            (
                BACK,
                "Back",
                [0.004, 0.86, 0.05, 0.12],
                !state.fullscreen && !typing,
            ),
            (JUMP_BACK, "- 10 s", back, jumps),
            (JUMP_ON, "+ 10 s", on, jumps),
        ];
        for (id, label, rect, wanted) in all {
            let there = self.others.contains(&id);
            if wanted && !there {
                surface.set_button(id, &Button::new(label, rect))?;
                self.others.push(id);
            } else if !wanted && there {
                surface.remove_button(id)?;
                self.others.retain(|o| *o != id);
            }
        }
        Ok(())
    }
}
