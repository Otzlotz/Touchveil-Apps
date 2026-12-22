//! Touchveil SDK for Electron, as a Node-API addon: a touch app whose picture comes from
//! an offscreen `BrowserWindow` (its `paint` event gives BGRA bitmaps).
//!
//! ```js
//! const { Surface } = require('./touchveil.node')
//! const surface = new Surface('My app', 1280, 720, true)
//! win.webContents.on('paint', (e, dirty, image) => {
//!     const { width, height } = image.getSize()
//!     surface.drawBgra(image.toBitmap(), width, height, 0, 0, dirty)
//!     surface.submit()
//! })
//! setInterval(() => { for (const ev of surface.pollEvents()) console.log(ev) }, 8)
//! ```

mod picture;

use napi::bindgen_prelude::{Error, Result, Uint8Array};
use napi_derive::napi;
use picture::{Picture, Rect};
use touchveil::{Button, Event, Options};

fn js_error(e: impl std::fmt::Display) -> Error {
    Error::from_reason(e.to_string())
}

/// Part of a bitmap in pixels (Electron's `Rectangle`).
#[napi(object)]
pub struct Dirty {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// What happened on the touchscreen. `kind` is `hello`, `shown`, `hidden`, `down`,
/// `move`, `up`, `cancel`, `button-down`, `button-up`, `button-cancel` or
/// `button-toggle`; `x` and `y` go from 0 to 1 across the picture.
#[napi(object)]
#[derive(Default)]
pub struct TouchEvent {
    pub kind: String,
    pub id: Option<u32>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub on: Option<bool>,
}

/// A picture on Touchveil's touchscreen.
#[napi]
pub struct Surface {
    surface: touchveil::Surface,
    picture: Picture,
}

#[napi]
impl Surface {
    /// Fails if PipeWire is not running. `ask`: ask to be shown right away.
    #[napi(constructor)]
    pub fn new(title: String, width: u32, height: u32, ask: bool) -> Result<Self> {
        let surface = touchveil::Surface::open(
            &Options::new(&title, width, height)
                .app_name(&title)
                .ask(ask),
        )
        .map_err(js_error)?;
        Ok(Self {
            surface,
            picture: Picture::new(width, height),
        })
    }

    /// Fills a rectangle with one color.
    #[napi]
    pub fn fill(&mut self, rect: Dirty, r: u8, g: u8, b: u8) {
        self.picture.fill(rect.into(), [r, g, b]);
    }

    /// Copies the `dirty` part of a `width` × `height` BGRA bitmap into the picture; the
    /// bitmap's top left corner lies at `left`, `top`. What does not fit is cut off.
    #[napi]
    pub fn draw_bgra(
        &mut self,
        bitmap: Uint8Array,
        width: u32,
        height: u32,
        left: u32,
        top: u32,
        dirty: Dirty,
    ) -> Result<()> {
        self.picture
            .draw_bgra(&bitmap, (width, height), (left, top), dirty.into())
            .map_err(js_error)
    }

    /// Sends the picture to Touchveil.
    #[napi]
    pub fn submit(&self) -> Result<()> {
        self.surface
            .submit_rgba(self.picture.pixels(), self.picture.stride())
            .map_err(js_error)
    }

    /// Puts button `id` (1 or more) over the picture; `x`, `y`, `w`, `h` from 0 to 1.
    #[napi]
    pub fn set_button(&self, id: u32, label: String, x: f64, y: f64, w: f64, h: f64) -> Result<()> {
        let rect = [x as f32, y as f32, w as f32, h as f32];
        self.surface
            .set_button(id, &Button::new(&label, rect))
            .map_err(js_error)
    }

    /// Everything that happened since the last call.
    #[napi]
    pub fn poll_events(&self) -> Vec<TouchEvent> {
        std::iter::from_fn(|| self.surface.poll_event())
            .filter_map(convert)
            .collect()
    }
}

impl From<Dirty> for Rect {
    fn from(d: Dirty) -> Self {
        Rect {
            x: d.x,
            y: d.y,
            w: d.width,
            h: d.height,
        }
    }
}

fn convert(ev: Event) -> Option<TouchEvent> {
    let plain = |kind: &str| TouchEvent {
        kind: kind.into(),
        ..Default::default()
    };
    let with_id = |kind: &str, id| TouchEvent {
        id: Some(id),
        ..plain(kind)
    };
    let at = |kind: &str, id, x: f32, y: f32| TouchEvent {
        x: Some(x.into()),
        y: Some(y.into()),
        ..with_id(kind, id)
    };
    Some(match ev {
        Event::Hello { width, height } => TouchEvent {
            width: Some(width),
            height: Some(height),
            ..plain("hello")
        },
        Event::Shown => plain("shown"),
        Event::Hidden => plain("hidden"),
        Event::Down { id, x, y } => at("down", id, x, y),
        Event::Move { id, x, y } => at("move", id, x, y),
        Event::Up { id } => with_id("up", id),
        Event::Cancel { id } => with_id("cancel", id),
        Event::ButtonDown { id } => with_id("button-down", id),
        Event::ButtonUp { id } => with_id("button-up", id),
        Event::ButtonCancel { id } => with_id("button-cancel", id),
        Event::ButtonToggle { id, on } => TouchEvent {
            on: Some(on),
            ..with_id("button-toggle", id)
        },
        _ => return None,
    })
}
