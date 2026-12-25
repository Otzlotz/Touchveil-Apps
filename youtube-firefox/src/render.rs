//! Draws the program's windows and hands the picture to Touchveil: in its GPU buffers, or
//! read back into memory where the driver cannot make those (NVIDIA).

use crate::state::State;
use crate::Error;
use smithay::backend::allocator::dmabuf::{Dmabuf, DmabufFlags};
use smithay::backend::allocator::{Fourcc, Modifier};
use smithay::backend::drm::DrmNode;
use smithay::backend::egl::{EGLContext, EGLDevice, EGLDisplay};
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::AsRenderElements;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTarget, GlesTexture};
use smithay::backend::renderer::utils::draw_render_elements;
use smithay::backend::renderer::{Bind, Color32F, ExportMem, Frame, Offscreen, Renderer as _};
use smithay::utils::{Rectangle, Size, Transform};
use std::os::fd::BorrowedFd;
use touchveil::{GpuBuffer, Surface};

/// Where the picture goes.
enum Output {
    Buffers,
    /// Drawn here, then read back.
    Memory(GlesTexture),
}

pub struct Renderer {
    pub gles: GlesRenderer,
    /// The GPU, `None` with Mesa's software renderer (tests).
    pub node: Option<DrmNode>,
    output: Output,
    /// Touchveil's buffers, imported once.
    targets: Vec<(u32, Dmabuf)>,
}

impl Renderer {
    /// `memory`: the picture's size, if it goes out in memory instead of GPU buffers.
    pub fn new(memory: Option<(u32, u32)>) -> Result<Self, Error> {
        // The same GPU as the SDK's buffers: TOUCHVEIL_RENDER_NODE or the first one.
        let wanted = std::env::var("TOUCHVEIL_RENDER_NODE").ok();
        let mut devices: Vec<(String, EGLDevice)> = EGLDevice::enumerate()?
            .map(|d| {
                let path = d.render_device_path().map(|p| p.display().to_string());
                // Software renderers last.
                (path.unwrap_or_else(|_| "~".into()), d)
            })
            .filter(|(path, _)| wanted.as_ref().is_none_or(|w| w == path))
            .collect();
        devices.sort_by(|a, b| a.0.cmp(&b.0));
        let (_, device) = devices.into_iter().next().ok_or("no GPU for OpenGL ES")?;
        let node = device.try_get_render_node().ok().flatten();
        let display = unsafe { EGLDisplay::new(device)? };
        let mut gles = unsafe { GlesRenderer::new(EGLContext::new(&display)?)? };
        let output = match memory {
            Some((w, h)) => {
                Output::Memory(gles.create_buffer(Fourcc::Abgr8888, (w as i32, h as i32).into())?)
            }
            None => Output::Buffers,
        };
        Ok(Self {
            gles,
            node,
            output,
            targets: Vec::new(),
        })
    }

    fn target(&mut self, buffer: &GpuBuffer) -> Result<Dmabuf, Error> {
        if let Some((_, dmabuf)) = self.targets.iter().find(|(id, _)| *id == buffer.id) {
            return Ok(dmabuf.clone());
        }
        let mut builder = Dmabuf::builder(
            (buffer.width as i32, buffer.height as i32),
            Fourcc::try_from(buffer.fourcc)?,
            Modifier::from(buffer.modifier),
            DmabufFlags::empty(),
        );
        // The SDK keeps the descriptor open as long as the surface lives.
        let fd = unsafe { BorrowedFd::borrow_raw(buffer.fd) }.try_clone_to_owned()?;
        builder.add_plane(fd, 0, buffer.offset, buffer.stride);
        let dmabuf = builder.build().ok_or("empty buffer")?;
        self.targets.push((buffer.id, dmabuf.clone()));
        Ok(dmabuf)
    }

    /// Draws a frame and sends it. `false` if Touchveil has no buffer free.
    pub fn send(&mut self, state: &State, surface: &Surface) -> Result<bool, Error> {
        match &self.output {
            Output::Buffers => {
                let Some(buffer) = surface.acquire_buffer()? else {
                    return Ok(false);
                };
                let mut target = self.target(&buffer)?;
                let mut framebuffer = self.gles.bind(&mut target)?;
                draw(&mut self.gles, state, &mut framebuffer, surface)?;
                surface.submit_buffer(buffer.id)?;
            }
            Output::Memory(texture) => {
                let mut texture = texture.clone();
                let mut framebuffer = self.gles.bind(&mut texture)?;
                draw(&mut self.gles, state, &mut framebuffer, surface)?;
                let size = Size::from((surface.width() as i32, surface.height() as i32));
                let mapping = self.gles.copy_framebuffer(
                    &framebuffer,
                    Rectangle::from_size(size),
                    Fourcc::Abgr8888,
                )?;
                let pixels = self.gles.map_texture(&mapping)?;
                surface.submit_rgba(pixels, surface.width() as usize * 4)?;
            }
        }
        Ok(true)
    }
}

fn draw(
    gles: &mut GlesRenderer,
    state: &State,
    framebuffer: &mut GlesTarget<'_>,
    surface: &Surface,
) -> Result<(), Error> {
    let size = Size::from((surface.width() as i32, surface.height() as i32));
    let all = Rectangle::from_size(size);
    // Front to back, as draw_render_elements wants them.
    let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = state
        .windows
        .iter()
        .rev()
        .flat_map(|w| {
            let at = state.place(w) - w.geometry().loc;
            w.render_elements(gles, at.to_physical(1), 1.0.into(), 1.0)
        })
        .collect();
    let mut frame = gles.render(framebuffer, size, Transform::Normal)?;
    frame.clear(Color32F::BLACK, &[all])?;
    draw_render_elements(&mut frame, 1.0, &elements, &[all])?;
    if let Some(top) = state.covered {
        // Something calm under the on-screen keyboard.
        let y = (top * size.h as f32) as i32;
        let below = Rectangle::new((0, y).into(), (size.w, size.h - y).into());
        frame.draw_solid(
            below,
            &[Rectangle::from_size(below.size)],
            Color32F::new(0.06, 0.06, 0.07, 1.0),
        )?;
    }
    // Touchveil's buffers have no fence, so the GPU must be done before they go out.
    frame.finish()?.wait()?;
    Ok(())
}
