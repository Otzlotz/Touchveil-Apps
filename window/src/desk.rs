//! The desktop's keyboard. While a text field on the touchscreen waits for text, a window
//! of one invisible pixel on the desktop (layer shell, exclusive keyboard) has the keyboard
//! focus and hands every key on. When it closes, the desktop's compositor gives the focus
//! back to the window that had it.

use crate::Error;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_compositor::WlCompositor,
    wl_keyboard::{self, KeyState, WlKeyboard},
    wl_region::WlRegion,
    wl_registry::WlRegistry,
    wl_seat::{self, WlSeat},
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

/// What the desktop's keyboard did.
#[derive(Debug, PartialEq)]
pub enum Input {
    /// The keyboard's layout, as an XKB keymap.
    Keymap(String),
    /// Caps Lock, Num Lock and which layout of the keymap.
    Locks { caps: bool, num: bool, layout: u32 },
    /// An evdev code, and whether it went down.
    Key(u32, bool),
    /// The keyboard went elsewhere.
    Lost,
}

pub struct Desk {
    queue: EventQueue<Data>,
    data: Data,
}

struct Data {
    compositor: WlCompositor,
    layers: ZwlrLayerShellV1,
    buffer: WlBuffer,
    keyboard: Option<WlKeyboard>,
    window: Option<(WlSurface, ZwlrLayerSurfaceV1)>,
    focused: bool,
    input: Vec<Input>,
}

impl Desk {
    /// Fails without a desktop, or if its compositor has no layer shell (GNOME).
    pub fn connect() -> Result<Self, Error> {
        let connection = Connection::connect_to_env()?;
        let (globals, queue) = registry_queue_init::<Data>(&connection)?;
        let qh = queue.handle();
        let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
        let _seat: WlSeat = globals.bind(&qh, 4..=5, ())?;
        let data = Data {
            compositor: globals.bind(&qh, 1..=4, ())?,
            layers: globals.bind(&qh, 1..=4, ())?,
            buffer: pixel(&shm, &qh)?,
            keyboard: None,
            window: None,
            focused: false,
            input: Vec::new(),
        };
        let mut desk = Self { queue, data };
        // The seat's keyboard, then its keymap.
        desk.queue.roundtrip(&mut desk.data)?;
        desk.queue.roundtrip(&mut desk.data)?;
        Ok(desk)
    }

    /// Whether there is a keyboard to take.
    pub fn has_keyboard(&self) -> bool {
        self.data.keyboard.is_some()
    }

    /// Whether the keys come here now.
    pub fn focused(&self) -> bool {
        self.data.focused
    }

    /// Takes the keyboard, or gives it back.
    pub fn take(&mut self, take: bool) {
        if take == self.data.window.is_some() {
            return;
        }
        if let Some((surface, layer)) = self.data.window.take() {
            layer.destroy();
            surface.destroy();
            self.data.lose();
            return;
        }
        let qh = self.queue.handle();
        let surface = self.data.compositor.create_surface(&qh, ());
        let layer = self.data.layers.get_layer_surface(
            &surface,
            None,
            Layer::Overlay,
            "touchveil-keyboard".into(),
            &qh,
            (),
        );
        layer.set_size(1, 1);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        // Clicks go to what is below.
        let nothing = self.data.compositor.create_region(&qh, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        surface.commit();
        self.data.window = Some((surface, layer));
    }

    /// What happened since the last call. Does not wait.
    pub fn poll(&mut self) -> Result<Vec<Input>, Error> {
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                r => {
                    r?;
                }
            }
        }
        self.queue.dispatch_pending(&mut self.data)?;
        self.queue.flush()?;
        Ok(std::mem::take(&mut self.data.input))
    }
}

impl AsFd for Desk {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.queue.as_fd()
    }
}

/// One transparent pixel.
fn pixel(shm: &WlShm, qh: &QueueHandle<Data>) -> Result<WlBuffer, Error> {
    let fd = unsafe { libc::memfd_create(c"touchveil-pixel".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    file.write_all(&[0; 4])?;
    let pool = shm.create_pool(file.as_fd(), 4, qh, ());
    let buffer = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Argb8888, qh, ());
    pool.destroy();
    Ok(buffer)
}

/// The text of a keymap the compositor shares.
fn keymap(fd: &OwnedFd, size: usize) -> Option<String> {
    let map = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            size,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            fd.as_raw_fd(),
            0,
        )
    };
    if map == libc::MAP_FAILED {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(map.cast::<u8>(), size) };
    let text = std::ffi::CStr::from_bytes_until_nul(bytes)
        .ok()
        .and_then(|t| t.to_str().ok())
        .map(String::from);
    unsafe { libc::munmap(map, size) };
    text
}

impl Data {
    fn lose(&mut self) {
        if std::mem::take(&mut self.focused) {
            self.input.push(Input::Lost);
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Data {
    fn event(
        data: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                if let Some(text) = keymap(&fd, size as usize) {
                    data.input.push(Input::Keymap(text));
                }
            }
            wl_keyboard::Event::Enter { .. } => data.focused = data.window.is_some(),
            wl_keyboard::Event::Leave { .. } => data.lose(),
            wl_keyboard::Event::Modifiers {
                mods_locked, group, ..
            } if data.focused => data.input.push(Input::Locks {
                // The bits of XKB's real modifiers Lock and Mod2.
                caps: mods_locked & 2 != 0,
                num: mods_locked & 16 != 0,
                layout: group,
            }),
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(state),
                ..
            } if data.focused => data.input.push(Input::Key(key, state == KeyState::Pressed)),
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for Data {
    fn event(
        data: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
        {
            if !has.contains(wl_seat::Capability::Keyboard) {
                if let Some(keyboard) = data.keyboard.take() {
                    keyboard.release();
                    data.lose();
                }
            } else if data.keyboard.is_none() {
                data.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Data {
    fn event(
        data: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer.ack_configure(serial);
                if let Some((surface, _)) = data.window.as_ref().filter(|w| w.1 == *layer) {
                    surface.attach(Some(&data.buffer), 0, 0);
                    surface.damage(0, 0, 1, 1);
                    surface.commit();
                }
            }
            zwlr_layer_surface_v1::Event::Closed
                if data.window.as_ref().is_some_and(|w| w.1 == *layer) =>
            {
                if let Some((surface, layer)) = data.window.take() {
                    layer.destroy();
                    surface.destroy();
                }
                data.lose();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Data {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Data: WlCompositor);
delegate_noop!(Data: WlRegion);
delegate_noop!(Data: WlShmPool);
delegate_noop!(Data: ZwlrLayerShellV1);
delegate_noop!(Data: ignore WlShm);
delegate_noop!(Data: ignore WlBuffer);
delegate_noop!(Data: ignore WlSurface);
