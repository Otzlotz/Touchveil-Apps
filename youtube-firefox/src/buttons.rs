//! What a text field that waits for text gets: the desktop's keyboard, or one on the screen
//! where there is none. And Touchveil's buttons over the picture: that keyboard, the jumps beside a fullscreen video, and *Back*.

use crate::desk::{Desk, Input};
use crate::keys::{self, Action, Key, Layer};
use crate::media::{Command, Media};
use crate::state::State;
use std::os::fd::{AsFd, AsRawFd};
use std::time::{Duration, Instant};
use touchveil::{Button, Event, Surface};

/// How long a key must be held to repeat, and how fast it then does.
const REPEAT_AFTER: Duration = Duration::from_millis(450);
const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// The desktop's keyboard comes when a tap has put the focus into a text field, not when a
/// page does that by itself: someone may be typing or playing on the desktop. The program
/// needs a moment to say that the tap was beside the field.
const TAP: std::ops::Range<Duration> = Duration::from_millis(150)..Duration::from_secs(1);
/// It goes back when nobody types.
const IDLE: Duration = Duration::from_secs(20);
/// How far a finger may move for a tap, of the screen's width or height.
const TAP_MOVES: f32 = 0.02;

/// The buttons that are not keys, after the largest keyboard.
const DONE: u32 = 60;
const ON_SCREEN: u32 = 61;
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
    /// The desktop's keyboard, if there is one to be had.
    desk: Option<Desk>,
    /// It is ours since then, or since the last key.
    typing: Option<Instant>,
    /// The keyboard on the screen was asked for.
    on_screen: bool,
    /// The finger that may be a tap, and the last tap.
    finger: Option<(u32, f32, f32)>,
    tap: Option<Instant>,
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
            desk: Desk::connect()
                .map_err(|e| eprintln!("touchveil-window: no keyboard from the desktop: {e}"))
                .ok(),
            typing: None,
            on_screen: false,
            finger: None,
            tap: None,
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
            Event::ButtonUp { id: DONE } => self.typing = None,
            Event::ButtonUp { id: ON_SCREEN } => self.on_screen = true,
            Event::ButtonUp { id: BACK } => state.press(LEFT, &[ALT]),
            Event::ButtonDown { id } => {
                if let Some(action) = self.keys.get(id as usize - 1).map(|k| k.action) {
                    self.press(id, action, state);
                }
            }
            Event::ButtonUp { id } | Event::ButtonCancel { id } => {
                self.held = self.held.filter(|(held, ..)| *held != id);
            }
            Event::Down { id, x, y } => {
                self.finger = Some((id, x, y));
                return false;
            }
            Event::Move { id, x, y } => {
                self.finger = self
                    .finger
                    .filter(|f| f.0 != id || (f.1 - x).abs().max((f.2 - y).abs()) < TAP_MOVES);
                return false;
            }
            Event::Up { id } => {
                if self.finger.take_if(|f| f.0 == id).is_some() {
                    self.tap = Some(Instant::now());
                }
                return false;
            }
            Event::Cancel { .. } => {
                self.finger = None;
                return false;
            }
            _ => return false,
        }
        true
    }

    /// Whether something waits for its time: a held key, or what a tap turns out to be.
    pub fn waits(&self) -> bool {
        self.held.is_some() || self.tap.is_some_and(|t| t.elapsed() < TAP.end)
    }

    /// Where the desktop's keyboard is heard, -1 without one.
    pub fn desk_fd(&self) -> i32 {
        self.desk.as_ref().map_or(-1, |d| d.as_fd().as_raw_fd())
    }

    /// Hands on what is typed on the desktop's keyboard.
    pub fn type_from_desk(&mut self, state: &mut State) {
        let Some(desk) = &mut self.desk else {
            return;
        };
        let input = match desk.poll() {
            Ok(input) => input,
            Err(e) => {
                eprintln!("touchveil-window: the desktop's keyboard: {e}");
                self.desk = None;
                self.typing = None;
                vec![Input::Lost]
            }
        };
        for input in input {
            match input {
                Input::Lost => self.typing = None,
                Input::Key(..) => self.typing = self.typing.map(|_| Instant::now()),
                _ => {}
            }
            if state.type_input(input) {
                self.typing = None;
            }
        }
    }

    /// Takes the desktop's keyboard or gives it back. Whether that is the one to type on.
    fn update_desk(&mut self, active: bool, shown: bool) -> bool {
        let Some(desk) = self.desk.as_mut().filter(|d| d.has_keyboard()) else {
            return false;
        };
        if !active {
            self.on_screen = false;
        }
        let real = active && shown && !self.on_screen;
        if !real || self.typing.is_some_and(|t| t.elapsed() > IDLE) {
            self.typing = None;
        } else if self.tap.is_some_and(|t| TAP.contains(&t.elapsed())) {
            self.tap = None;
            self.typing = Some(Instant::now());
        }
        desk.take(self.typing.is_some());
        !self.on_screen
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
            Action::Hide => {
                self.hidden = true;
                self.on_screen = false;
            }
        }
    }

    /// Shows, changes or takes away what no longer fits.
    pub fn update(&mut self, surface: &Surface, state: &mut State) -> Result<(), touchveil::Error> {
        if let Some((id, key, at)) = self.held.filter(|(.., at)| Instant::now() >= *at) {
            state.press(key, &[]);
            self.held = Some((id, key, at + REPEAT_EVERY));
        }
        let active = state.text_input.active();
        let real = self.update_desk(active, surface.is_shown());
        self.media.watch(state.fullscreen && surface.is_shown());
        self.update_others(surface, state, active && real)?;
        if !active {
            self.hidden = false;
        }
        let wanted = (active && !real && !self.hidden).then_some(self.layer);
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

    fn update_others(
        &mut self,
        surface: &Surface,
        state: &State,
        real: bool,
    ) -> Result<(), touchveil::Error> {
        let [back, on] = jump_places((surface.width(), surface.height()));
        let typing = self.shown.is_some();
        let jumps = state.fullscreen && !typing && self.media.seekable();
        let typing_there = self.desk.as_ref().is_some_and(Desk::focused);
        let all = [
            (
                DONE,
                "Done typing",
                [0.89, 0.86, 0.106, 0.12],
                real && typing_there,
            ),
            (ON_SCREEN, "Keyboard here", [0.78, 0.86, 0.106, 0.12], real),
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
