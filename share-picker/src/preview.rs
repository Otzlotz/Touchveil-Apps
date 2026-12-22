//! Small live pictures of monitors (wlr-screencopy) and windows (Hyprland's toplevel
//! export), taken one after another in a thread of their own.

use crate::portal::Source;
use rustix::fs::{ftruncate, memfd_create, MemfdFlags};
use rustix::mm::{mmap, munmap, MapFlags, ProtFlags};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::mpsc::Sender;
use std::time::Duration;
use wayland_client::protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as screen_frame, zwlr_screencopy_manager_v1 as screen_manager,
};

#[allow(dead_code, non_camel_case_types, unused_imports, clippy::all)]
mod export {
    use wayland_client;
    use wayland_client::protocol::*;
    use wayland_protocols_wlr::foreign_toplevel::v1::client::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        use wayland_protocols_wlr::foreign_toplevel::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/hyprland-toplevel-export-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/hyprland-toplevel-export-v1.xml");
}
use export::{
    hyprland_toplevel_export_frame_v1 as window_frame,
    hyprland_toplevel_export_manager_v1 as window_manager,
};

pub type Picture = SharedPixelBuffer<Rgba8Pixel>;

/// Widest preview in pixels.
const MAX_WIDTH: u32 = 640;

/// Time between two rounds of pictures.
const PAUSE: Duration = Duration::from_millis(700);

/// A monitor as the compositor names it.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub name: String,
    /// Size in pixels as seen (turned monitors are turned).
    pub size: (u32, u32),
    turned: bool,
}

#[derive(Clone, Copy)]
struct Format {
    format: wl_shm::Format,
    width: u32,
    height: u32,
    stride: u32,
}

#[derive(Default)]
struct State {
    outputs: Vec<(wl_output::WlOutput, Output)>,
    shm: Option<wl_shm::WlShm>,
    screens: Option<screen_manager::ZwlrScreencopyManagerV1>,
    windows: Option<window_manager::HyprlandToplevelExportManagerV1>,
    // The picture being taken.
    format: Option<Format>,
    flipped: bool,
    done: Option<bool>,
}

/// The connection to the compositor.
pub struct Previews {
    queue: EventQueue<State>,
    state: State,
}

enum Frame {
    Screen(screen_frame::ZwlrScreencopyFrameV1),
    Window(window_frame::HyprlandToplevelExportFrameV1),
}

impl Previews {
    pub fn connect() -> Option<Self> {
        let conn = Connection::connect_to_env().ok()?;
        let mut queue = conn.new_event_queue();
        conn.display().get_registry(&queue.handle(), ());
        let mut state = State::default();
        // The globals, then the monitors' names and sizes.
        queue.roundtrip(&mut state).ok()?;
        queue.roundtrip(&mut state).ok()?;
        Some(Previews { queue, state })
    }

    pub fn outputs(&self) -> Vec<Output> {
        self.state.outputs.iter().map(|(_, o)| o.clone()).collect()
    }

    /// Keeps sending pictures of `sources` (with their place in it) until nobody listens.
    pub fn run(mut self, sources: &[Source], tx: &Sender<(usize, Picture)>) {
        loop {
            for (i, s) in sources.iter().enumerate() {
                match self.take(s) {
                    Ok(Some(p)) => {
                        if tx.send((i, p)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!("touchveil-share-picker: previews: {e}");
                        return;
                    }
                }
            }
            std::thread::sleep(PAUSE);
        }
    }

    /// One picture; `None` if there is none of this source, `Err` if there will be none
    /// at all any more.
    fn take(&mut self, source: &Source) -> Result<Option<Picture>, String> {
        let qh = self.queue.handle();
        let st = &self.state;
        let Some(shm) = st.shm.clone() else {
            return Err("no shared memory".into());
        };
        let frame = match source {
            Source::Screen { name, .. } => {
                let output = st.outputs.iter().find(|(_, o)| o.name == *name);
                match (&st.screens, output) {
                    (Some(m), Some((o, _))) => Frame::Screen(m.capture_output(0, o, &qh, ())),
                    _ => return Ok(None),
                }
            }
            Source::Window { address, .. } => match &st.windows {
                // Hyprland's handle of a window is the lower half of its address.
                Some(m) if *address != 0 => {
                    Frame::Window(m.capture_toplevel(0, *address as u32, &qh, ()))
                }
                _ => return Ok(None),
            },
        };
        self.state.format = None;
        self.state.flipped = false;
        self.state.done = None;
        let picture = self.copy(&frame, &shm, &qh);
        match &frame {
            Frame::Screen(f) => f.destroy(),
            Frame::Window(f) => f.destroy(),
        }
        picture
    }

    fn copy(
        &mut self,
        frame: &Frame,
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<State>,
    ) -> Result<Option<Picture>, String> {
        let err = |e: &dyn std::fmt::Display| e.to_string();
        while self.state.format.is_none() && self.state.done.is_none() {
            self.queue
                .blocking_dispatch(&mut self.state)
                .map_err(|e| err(&e))?;
        }
        let Some(f) = self.state.format else {
            return Ok(None);
        };
        let len = f.stride as usize * f.height as usize;
        if len == 0 || i32::try_from(len).is_err() {
            return Ok(None);
        }
        let memory = Memory::new(len).map_err(|e| err(&e))?;
        let pool = shm.create_pool(memory.fd.as_fd(), len as i32, qh, ());
        let (w, h, stride) = (f.width as i32, f.height as i32, f.stride as i32);
        let buffer = pool.create_buffer(0, w, h, stride, f.format, qh, ());
        pool.destroy();
        match frame {
            Frame::Screen(fr) => fr.copy(&buffer),
            // 1: now, not only after the window changed.
            Frame::Window(fr) => fr.copy(&buffer, 1),
        }
        while self.state.done.is_none() {
            self.queue
                .blocking_dispatch(&mut self.state)
                .map_err(|e| err(&e))?;
        }
        buffer.destroy();
        if self.state.done != Some(true) {
            return Ok(None);
        }
        Ok(shrink(memory.bytes(), f, self.state.flipped))
    }
}

/// Shared memory that the compositor writes a picture into.
struct Memory {
    fd: OwnedFd,
    ptr: *mut std::ffi::c_void,
    len: usize,
}

impl Memory {
    fn new(len: usize) -> rustix::io::Result<Self> {
        let fd = memfd_create("share-picker", MemfdFlags::CLOEXEC)?;
        ftruncate(&fd, len as u64)?;
        // SAFETY: a new mapping of a file of this length.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                ProtFlags::READ,
                MapFlags::SHARED,
                &fd,
                0,
            )?
        };
        Ok(Memory { fd, ptr, len })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: mapped for `len` bytes until drop; the compositor is done writing.
        unsafe { std::slice::from_raw_parts(self.ptr.cast(), self.len) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: mapped in `new`, `bytes` borrows self.
        let _ = unsafe { munmap(self.ptr, self.len) };
    }
}

/// Converts to RGBA, at most `MAX_WIDTH` wide (averaging up to 3x3 points per pixel).
fn shrink(data: &[u8], f: Format, flipped: bool) -> Option<Picture> {
    use wl_shm::Format as F;
    // Bit positions of red, green, blue and bits per color.
    let (r, g, b, bits) = match f.format {
        F::Argb8888 | F::Xrgb8888 => (16, 8, 0, 8),
        F::Abgr8888 | F::Xbgr8888 => (0, 8, 16, 8),
        F::Argb2101010 | F::Xrgb2101010 => (20, 10, 0, 10),
        F::Abgr2101010 | F::Xbgr2101010 => (0, 10, 20, 10),
        _ => return None,
    };
    if f.stride < f.width * 4 {
        return None;
    }
    let w = f.width.min(MAX_WIDTH);
    let h = (f.height as u64 * w as u64 / f.width as u64).max(1) as u32;
    let mut out = Picture::new(w, h);
    let steps = (f.width / w).clamp(1, 3);
    let source = |v: u32, step: u32, from: u32, to: u32| {
        ((v as u64 * steps as u64 + step as u64) * from as u64 / (to as u64 * steps as u64)) as u32
    };
    for (i, px) in out.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let mut sum = [0u32; 3];
        for sy in 0..steps {
            let mut row = source(y, sy, f.height, h);
            if flipped {
                row = f.height - 1 - row;
            }
            for sx in 0..steps {
                let at = (row * f.stride + source(x, sx, f.width, w) * 4) as usize;
                let v = u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
                for (s, shift) in sum.iter_mut().zip([r, g, b]) {
                    *s += ((v >> shift) & ((1 << bits) - 1)) >> (bits - 8);
                }
            }
        }
        let [r, g, b] = sum.map(|s| (s / (steps * steps)) as u8);
        *px = Rgba8Pixel { r, g, b, a: 255 };
    }
    Some(out)
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        st: &mut Self,
        reg: &wl_registry::WlRegistry,
        ev: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = ev
        else {
            return;
        };
        if interface == wl_output::WlOutput::interface().name && version >= 4 {
            let o = reg.bind(name, 4, qh, ());
            st.outputs.push((o, Output::default()));
        } else if interface == wl_shm::WlShm::interface().name {
            st.shm = Some(reg.bind(name, 1, qh, ()));
        } else if interface == screen_manager::ZwlrScreencopyManagerV1::interface().name {
            // Version 1: one buffer event, then copy.
            st.screens = Some(reg.bind(name, 1, qh, ()));
        } else if interface == window_manager::HyprlandToplevelExportManagerV1::interface().name {
            st.windows = Some(reg.bind(name, 1, qh, ()));
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        st: &mut Self,
        output: &wl_output::WlOutput,
        ev: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, o)) = st.outputs.iter_mut().find(|(p, _)| p == output) else {
            return;
        };
        match ev {
            wl_output::Event::Name { name } => o.name = name,
            wl_output::Event::Geometry {
                transform: WEnum::Value(t),
                ..
            } => {
                use wl_output::Transform as T;
                o.turned = matches!(t, T::_90 | T::_270 | T::Flipped90 | T::Flipped270);
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => {
                let (w, h) = (width.max(0) as u32, height.max(0) as u32);
                o.size = if o.turned { (h, w) } else { (w, h) };
            }
            _ => {}
        }
    }
}

macro_rules! frame_events {
    ($module:ident, $frame:ident) => {
        impl Dispatch<$module::$frame, ()> for State {
            fn event(
                st: &mut Self,
                _: &$module::$frame,
                ev: $module::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match ev {
                    $module::Event::Buffer {
                        format: WEnum::Value(format),
                        width,
                        height,
                        stride,
                    } => {
                        st.format = Some(Format {
                            format,
                            width,
                            height,
                            stride,
                        })
                    }
                    $module::Event::Flags {
                        flags: WEnum::Value(f),
                    } => st.flipped = f.contains($module::Flags::YInvert),
                    $module::Event::Ready { .. } => st.done = Some(true),
                    // An unknown format counts as failed too.
                    $module::Event::Failed | $module::Event::Buffer { .. } => st.done = Some(false),
                    _ => {}
                }
            }
        }
    };
}
frame_events!(screen_frame, ZwlrScreencopyFrameV1);
frame_events!(window_frame, HyprlandToplevelExportFrameV1);

delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: wl_shm_pool::WlShmPool);
delegate_noop!(State: screen_manager::ZwlrScreencopyManagerV1);
delegate_noop!(State: window_manager::HyprlandToplevelExportManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_and_converts() {
        // Upper half red, lower half blue, 1280x4.
        let mut data = Vec::new();
        for y in 0..4 {
            let v: u32 = if y < 2 { 0x00ff_0000 } else { 0x0000_00ff };
            data.extend((0..1280).flat_map(|_| v.to_le_bytes()));
        }
        let mut f = Format {
            format: wl_shm::Format::Xrgb8888,
            width: 1280,
            height: 4,
            stride: 5120,
        };
        let colors = |f, flipped| {
            let p = shrink(&data, f, flipped).unwrap();
            assert_eq!((p.width(), p.height()), (640, 2));
            let s = p.as_slice();
            [s[0], s[640]].map(|c| (c.r, c.g, c.b))
        };
        assert_eq!(colors(f, false), [(255, 0, 0), (0, 0, 255)]);
        assert_eq!(colors(f, true), [(0, 0, 255), (255, 0, 0)]);
        f.format = wl_shm::Format::Xbgr8888;
        assert_eq!(colors(f, false), [(0, 0, 255), (255, 0, 0)]);
        f.format = wl_shm::Format::Nv12;
        assert!(shrink(&data, f, false).is_none());
    }
}
