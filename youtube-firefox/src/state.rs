//! The Wayland side: one screen, one seat with a touchscreen and a keyboard, every window
//! as large as the screen.

use crate::desk::Input;
use crate::options::Options;
use crate::render::Renderer;
use crate::text_input::TextInput;
use crate::Error;
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::input::KeyState;
use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::backend::renderer::ImportDma;
use smithay::desktop::{
    find_popup_root_surface, PopupKind, PopupManager, Window, WindowSurfaceType,
};
use smithay::input::pointer::{MotionEvent as PointerMotion, PointerHandle};
use smithay::input::touch::{DownEvent, MotionEvent, TouchHandle, UpEvent};
use smithay::input::{
    keyboard::{FilterResult, KeyboardHandle, Keysym, Layout},
    pointer::CursorImageStatus,
    Seat, SeatHandler, SeatState,
};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::{
    wl_buffer::WlBuffer, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface,
};
use smithay::reexports::wayland_server::{Client, DisplayHandle};
use smithay::utils::{Logical, Point, Rectangle, Serial, Size, Transform, SERIAL_COUNTER};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    get_parent, is_sync_subsurface, with_states, CompositorClientState, CompositorHandler,
    CompositorState,
};
use smithay::wayland::dmabuf::{
    DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
};
use smithay::wayland::output::{OutputHandler, OutputManagerState};
use smithay::wayland::selection::data_device::{
    ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
};
use smithay::wayland::selection::SelectionHandler;
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
    XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::viewporter::ViewporterState;
use std::time::{Duration, Instant};
use touchveil::Event;

/// evdev codes.
const CAPS_LOCK: u32 = 58;
const NUM_LOCK: u32 = 69;

/// Touchveil's gestures start this close to an edge of the screen (its `strip_width` and a
/// bit). A finger there may be taken back, so the program hears of it later.
const EDGE: f32 = 0.05;
/// A finger that rests at the edge, that moves along it or this far away from it is the
/// program's after all.
const RESTS: Duration = Duration::from_millis(200);
const ALONG: f32 = 0.02;
const AWAY: f32 = 0.2;

/// How long after the last touch the mouse pointer leaves the program.
const HOVER: Duration = Duration::from_secs(3);

/// A finger at the edge that the program does not know of yet.
struct Held {
    id: u32,
    start: (f32, f32),
    now: (f32, f32),
    since: Instant,
}

impl Held {
    fn is_gesture(&self) -> bool {
        let (dx, dy) = (
            (self.now.0 - self.start.0).abs(),
            (self.now.1 - self.start.1).abs(),
        );
        let near = |v: f32| v.min(1.0 - v) < EDGE;
        // Away from the edge and along it; in a corner, both are away.
        let (away, along) = match (near(self.start.0), near(self.start.1)) {
            (true, true) => (dx.max(dy), 0.0),
            (true, false) => (dx, dy),
            _ => (dy, dx),
        };
        let rests = dx.max(dy) < ALONG / 2.0 && self.since.elapsed() > RESTS;
        !rests && away < AWAY && (along < ALONG || along < away)
    }
}

pub struct State {
    compositor: CompositorState,
    xdg_shell: XdgShellState,
    shm: ShmState,
    dmabuf: DmabufState,
    seats: SeatState<Self>,
    data_device: DataDeviceState,
    popups: PopupManager,
    touch: TouchHandle<Self>,
    pointer: PointerHandle<Self>,
    keyboard: KeyboardHandle<Self>,
    output: Output,
    size: Size<i32, Logical>,
    start: Instant,
    pub text_input: TextInput,
    /// Fingers below this height (0 to 1) are not the program's: the keyboard is there.
    pub covered: Option<f32>,
    held: Vec<Held>,
    /// When the last finger lifted and where, until the mouse pointer has left.
    lifted: Option<(Instant, Point<f64, Logical>)>,
    /// The program's fingers and where they were last.
    fingers: Vec<(u32, Point<f64, Logical>)>,
    /// A window asked for the whole screen (a video in a browser).
    pub fullscreen: bool,
    pub windows: Vec<Window>,
    /// Something changed since the last picture.
    pub dirty: bool,
}

impl State {
    pub fn new(
        dh: &DisplayHandle,
        renderer: &mut Renderer,
        options: &Options,
    ) -> Result<Self, Error> {
        let (w, h) = (options.size.0 as i32, options.size.1 as i32);
        let output = Output::new(
            "TOUCHVEIL-1".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Touchveil".into(),
                model: "Touchscreen".into(),
            },
        );
        let mode = Mode {
            size: (w, h).into(),
            refresh: options.fps as i32 * 1000,
        };
        output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            None,
            Some((0, 0).into()),
        );
        output.set_preferred(mode);
        output.create_global::<Self>(dh);
        OutputManagerState::new_with_xdg_output::<Self>(dh);
        ViewporterState::new::<Self>(dh);
        TextInput::create_global(dh);

        let mut dmabuf = DmabufState::new();
        let formats = renderer.gles.dmabuf_formats();
        // Without a GPU (tests), programs send shared memory.
        if let Some(node) = renderer.node {
            let feedback = DmabufFeedbackBuilder::new(node.dev_id(), formats).build()?;
            dmabuf.create_global_with_default_feedback::<Self>(dh, &feedback);
        }

        let mut seats = SeatState::new();
        let mut seat: Seat<Self> = seats.new_wl_seat(dh, "touchveil");
        let keyboard = seat.add_keyboard(Default::default(), 400, 30)?;
        let touch = seat.add_touch();
        let pointer = seat.add_pointer();
        Ok(Self {
            compositor: CompositorState::new::<Self>(dh),
            xdg_shell: XdgShellState::new::<Self>(dh),
            shm: ShmState::new::<Self>(dh, []),
            dmabuf,
            seats,
            data_device: DataDeviceState::new::<Self>(dh),
            popups: PopupManager::default(),
            touch,
            pointer,
            keyboard,
            output,
            size: (w, h).into(),
            start: Instant::now(),
            text_input: TextInput::default(),
            covered: None,
            held: Vec::new(),
            lifted: None,
            fingers: Vec::new(),
            fullscreen: false,
            windows: Vec::new(),
            dirty: true,
        })
    }

    /// Where a window's top left corner is: fullscreen ones at 0, 0, smaller ones (dialogs
    /// that insist on their size) in the middle.
    pub fn place(&self, window: &Window) -> Point<i32, Logical> {
        let size = window.geometry().size;
        (
            ((self.size.w - size.w) / 2).max(0),
            ((self.size.h - size.h) / 2).max(0),
        )
            .into()
    }

    fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// The surface under a finger and where that surface is.
    fn under(&self, at: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.windows.iter().rev().find_map(|w| {
            let origin = self.place(w) - w.geometry().loc;
            w.surface_under(at - origin.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, loc)| (surface, (loc + origin).to_f64()))
        })
    }

    /// A finger's event from Touchveil. Fingers at the edge wait until it is clear that
    /// they are no gesture of Touchveil's.
    pub fn touch(&mut self, event: Event) {
        match event {
            Event::Down { id, x, y } if [x, y].iter().any(|v| v.min(1.0 - v) < EDGE) => {
                self.held.push(Held {
                    id,
                    start: (x, y),
                    now: (x, y),
                    since: Instant::now(),
                });
            }
            Event::Move { id, x, y } if self.held.iter().any(|h| h.id == id) => {
                for held in self.held.iter_mut().filter(|h| h.id == id) {
                    held.now = (x, y);
                }
                self.release_held();
            }
            Event::Up { id } => {
                self.release(|h| h.id == id);
                self.deliver(event);
            }
            Event::Cancel { id } => {
                self.held.retain(|h| h.id != id);
                self.take_back(id);
            }
            _ => self.deliver(event),
        }
    }

    /// Whether a finger waits for its time.
    pub fn waits(&self) -> bool {
        !self.held.is_empty()
    }

    /// Nobody sees the windows (or somebody does again): browsers then stop drawing and
    /// slow down their pages' timers.
    pub fn suspend(&mut self, suspend: bool) {
        for toplevel in self.windows.iter().filter_map(|w| w.toplevel()) {
            toplevel.with_pending_state(|s| {
                if suspend {
                    s.states.set(xdg_toplevel::State::Suspended);
                } else {
                    s.states.unset(xdg_toplevel::State::Suspended);
                }
            });
            toplevel.send_pending_configure();
        }
    }

    /// Hands on the fingers that are no gesture.
    pub fn release_held(&mut self) {
        self.release(|h| !h.is_gesture());
    }

    fn release(&mut self, which: impl Fn(&Held) -> bool) {
        let (go, stay) = std::mem::take(&mut self.held).into_iter().partition(which);
        self.held = stay;
        for Held { id, start, now, .. } in go {
            let (x, y) = start;
            self.deliver(Event::Down { id, x, y });
            if now != start {
                let (x, y) = now;
                self.deliver(Event::Move { id, x, y });
            }
        }
    }

    /// Touchveil took a finger back. Pages often forget about `touchcancel` (YouTube's
    /// player then shows its controls forever), so the finger lifts instead, after a
    /// movement that keeps it from being a tap.
    fn take_back(&mut self, id: u32) {
        let Some((_, at)) = self.fingers.iter().find(|f| f.0 == id).copied() else {
            return;
        };
        let (x, y) = (
            (at.x / self.size.w as f64) as f32,
            (at.y / self.size.h as f64) as f32,
        );
        let inward = |v: f32| if v < 0.5 { v + 0.05 } else { v - 0.05 };
        self.deliver(Event::Move {
            id,
            x: inward(x),
            y: inward(y),
        });
        self.deliver(Event::Up { id });
    }

    /// A browser leaves the mouse pointer where the last tap was, and what is under it
    /// stays highlighted or open. This takes it away a while later.
    pub fn end_hover(&mut self) {
        let Some((_, location)) = self
            .lifted
            .filter(|(at, _)| self.fingers.is_empty() && at.elapsed() > HOVER)
        else {
            return;
        };
        self.lifted = None;
        let pointer = self.pointer.clone();
        for focus in [self.under(location), None] {
            let event = PointerMotion {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time: self.time(),
            };
            pointer.motion(self, focus, &event);
            pointer.frame(self);
        }
    }

    fn deliver(&mut self, event: Event) {
        let touch = self.touch.clone();
        let time = self.time();
        let at = |s: &Self, x: f32, y: f32| {
            Point::from((x as f64 * s.size.w as f64, y as f64 * s.size.h as f64))
        };
        match event {
            Event::Down { id, x, y } => {
                if self.covered.is_some_and(|top| y >= top) {
                    return;
                }
                let location = at(self, x, y);
                self.fingers.push((id, location));
                let focus = self.under(location);
                let serial = SERIAL_COUNTER.next_serial();
                touch.down(
                    self,
                    focus,
                    &DownEvent {
                        slot: Some(id).into(),
                        location,
                        serial,
                        time,
                    },
                );
            }
            Event::Move { id, x, y } => {
                let location = at(self, x, y);
                let Some(finger) = self.fingers.iter_mut().find(|f| f.0 == id) else {
                    return;
                };
                finger.1 = location;
                let focus = self.under(location);
                touch.motion(
                    self,
                    focus,
                    &MotionEvent {
                        slot: Some(id).into(),
                        location,
                        time,
                    },
                );
            }
            Event::Up { id } => {
                let Some(i) = self.fingers.iter().position(|f| f.0 == id) else {
                    return;
                };
                self.lifted = Some((Instant::now(), self.fingers.remove(i).1));
                let serial = SERIAL_COUNTER.next_serial();
                touch.up(
                    self,
                    &UpEvent {
                        slot: Some(id).into(),
                        serial,
                        time,
                    },
                );
            }
            _ => return,
        }
        touch.frame(self);
    }

    /// Presses and releases a key of the keyboard (evdev code) with `modifiers` held.
    pub fn press(&mut self, key: u32, modifiers: &[u32]) {
        let down = modifiers
            .iter()
            .chain([&key])
            .map(|k| (*k, KeyState::Pressed));
        let up = [&key]
            .into_iter()
            .chain(modifiers.iter().rev())
            .map(|k| (*k, KeyState::Released));
        for (key, state) in down.chain(up) {
            self.key(key, state);
        }
    }

    /// Presses or releases one key. What it means in the keyboard's layout.
    fn key(&mut self, key: u32, state: KeyState) -> Keysym {
        let mut meaning = Keysym::NoSymbol;
        let (serial, time) = (SERIAL_COUNTER.next_serial(), self.time());
        // xkb counts from 8.
        self.keyboard.clone().input::<(), _>(
            self,
            (key + 8).into(),
            state,
            serial,
            time,
            |_, _, sym| {
                meaning = sym.modified_sym();
                FilterResult::Forward
            },
        );
        meaning
    }

    /// One thing the desktop's keyboard did. Whether it was Escape.
    pub fn type_input(&mut self, input: Input) -> bool {
        let keyboard = self.keyboard.clone();
        match input {
            Input::Keymap(text) => {
                if let Err(e) = keyboard.set_keymap_from_string(self, text) {
                    eprintln!("touchveil-window: the desktop's keyboard layout: {e}");
                }
            }
            Input::Locks { caps, num, layout } => {
                let now = keyboard.modifier_state();
                if now.caps_lock != caps {
                    self.press(CAPS_LOCK, &[]);
                }
                if now.num_lock != num {
                    self.press(NUM_LOCK, &[]);
                }
                keyboard.with_xkb_state(self, |mut xkb| {
                    if xkb.xkb().lock().unwrap().active_layout() != Layout(layout) {
                        xkb.set_layout(Layout(layout));
                    }
                });
            }
            Input::Key(key, true) => {
                self.key(key, KeyState::Pressed);
            }
            Input::Key(key, false) => {
                // Not the end of a key that was pressed before the keyboard came here.
                if keyboard.pressed_keys().contains(&(key + 8).into()) {
                    return self.key(key, KeyState::Released) == Keysym::Escape;
                }
            }
            Input::Lost => {
                for key in keyboard.pressed_keys() {
                    self.key(key.raw() - 8, KeyState::Released);
                }
            }
        }
        false
    }

    /// Tells the windows that a picture was shown: they may draw the next one.
    pub fn send_frames(&mut self) {
        let now: Duration = self.start.elapsed();
        for window in &self.windows {
            window.send_frame(&self.output, now, Some(Duration::ZERO), |_, _| {
                Some(self.output.clone())
            });
        }
        self.popups.cleanup();
    }

    fn focus_top(&mut self) {
        let surface = self
            .windows
            .last()
            .and_then(|w| w.toplevel())
            .map(|t| t.wl_surface().clone());
        self.keyboard
            .clone()
            .set_focus(self, surface, SERIAL_COUNTER.next_serial());
    }

    fn unconstrain(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };
        let Some(window) = self
            .windows
            .iter()
            .find(|w| w.toplevel().is_some_and(|t| *t.wl_surface() == root))
        else {
            return;
        };
        // The screen, seen from the popup's parent.
        let mut screen = Rectangle::from_size(self.size);
        screen.loc -= self.place(window)
            + smithay::desktop::get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        popup.with_pending_state(|s| s.geometry = s.positioner.get_unconstrained_geometry(screen));
    }
}

#[derive(Default)]
pub struct ClientState {
    compositor: CompositorClientState,
}
impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("our own client data")
            .compositor
    }
    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.dirty = true;
        if is_sync_subsurface(surface) {
            return;
        }
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(window) = self
            .windows
            .iter()
            .find(|w| w.toplevel().is_some_and(|t| *t.wl_surface() == root))
        {
            window.on_commit();
            if let Some(toplevel) = window.toplevel().filter(|t| t.wl_surface() == surface) {
                let configured = with_states(surface, |s| {
                    s.data_map
                        .get::<XdgToplevelSurfaceData>()
                        .is_none_or(|d| d.lock().unwrap().initial_configure_sent)
                });
                if !configured {
                    toplevel.send_configure();
                }
            }
        }
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                let _ = popup.send_configure();
            }
        }
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell
    }
    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let dialog = surface.parent().is_some();
        surface.with_pending_state(|s| {
            s.states.set(xdg_toplevel::State::Activated);
            if !dialog {
                s.states.set(xdg_toplevel::State::Maximized);
                s.size = Some(self.size);
            }
        });
        self.output.enter(surface.wl_surface());
        self.windows.push(Window::new_wayland_window(surface));
        self.focus_top();
    }
    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.windows.retain(|w| w.toplevel() != Some(&surface));
        self.dirty = true;
        self.focus_top();
    }
    fn fullscreen_request(&mut self, surface: ToplevelSurface, _: Option<WlOutput>) {
        self.fullscreen = true;
        surface.with_pending_state(|s| {
            s.states.set(xdg_toplevel::State::Fullscreen);
            s.size = Some(self.size);
        });
        surface.send_configure();
    }
    // A video that leaves its fullscreen view still fills the screen.
    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.fullscreen = false;
        surface.with_pending_state(|s| {
            s.states.unset(xdg_toplevel::State::Fullscreen);
            s.states.set(xdg_toplevel::State::Maximized);
            s.size = Some(self.size);
        });
        surface.send_configure();
    }
    fn new_popup(&mut self, surface: PopupSurface, _: PositionerState) {
        self.unconstrain(&surface);
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
    }
    fn grab(&mut self, _: PopupSurface, _: WlSeat, _: Serial) {}
    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|s| {
            s.geometry = positioner.get_geometry();
            s.positioner = positioner;
        });
        self.unconstrain(&surface);
        surface.send_repositioned(token);
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;
    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }
    fn focus_changed(&mut self, _: &Seat<Self>, surface: Option<&WlSurface>) {
        self.text_input.set_focus(surface);
    }
    fn cursor_image(&mut self, _: &Seat<Self>, _: CursorImageStatus) {}
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf
    }
    // Whether the renderer can read it shows when it is drawn; the formats offered are
    // the renderer's own.
    fn dmabuf_imported(&mut self, _: &DmabufGlobal, _: Dmabuf, notifier: ImportNotifier) {
        let _ = notifier.successful::<Self>();
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}
impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}
impl OutputHandler for State {}
impl SelectionHandler for State {
    type SelectionUserData = ();
}
impl DataDeviceHandler for State {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}
impl ClientDndGrabHandler for State {}
impl ServerDndGrabHandler for State {}

smithay::delegate_compositor!(State);
smithay::delegate_xdg_shell!(State);
smithay::delegate_shm!(State);
smithay::delegate_dmabuf!(State);
smithay::delegate_seat!(State);
smithay::delegate_data_device!(State);
smithay::delegate_output!(State);
smithay::delegate_viewporter!(State);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingers_at_the_edge() {
        let held = |start, now| Held {
            id: 0,
            start,
            now,
            since: Instant::now(),
        };
        // Up from the bottom, but not along it, nor far across the screen.
        assert!(held((0.5, 0.98), (0.5, 0.98)).is_gesture());
        assert!(held((0.5, 0.98), (0.52, 0.85)).is_gesture());
        assert!(!held((0.5, 0.98), (0.55, 0.97)).is_gesture());
        assert!(!held((0.5, 0.98), (0.5, 0.7)).is_gesture());
        // From the right, and a list scrolled at the right edge.
        assert!(held((0.98, 0.5), (0.9, 0.51)).is_gesture());
        assert!(!held((0.98, 0.5), (0.98, 0.4)).is_gesture());
        // A finger that rests.
        let mut rests = held((0.5, 0.98), (0.5, 0.98));
        rests.since -= RESTS * 2;
        assert!(!rests.is_gesture());
    }
}
