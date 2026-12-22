//! The share picker of xdg-desktop-portal-hyprland (`screencopy:custom_picker_binary`)
//! as a Touchveil app.
//!
//! The portal starts it whenever a program wants to share the screen and waits for
//! `[SELECTION]<flags>/<what>` on stdout; anything else means no. For that time it is a
//! touch app (Touchveil SDK): monitors and windows as tiles with live previews, a tap
//! answers. Whenever that does not work (no Touchveil, not shown in time, Touchveil gone)
//! it turns into the portal's normal dialog, so sharing never depends on Touchveil.

mod hyprland;
mod portal;
mod preview;
mod touchveil;

use ::touchveil::{Event, Options, Surface};
use portal::Source;
use preview::Previews;
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, PhysicalSize, VecModel};
use std::cell::RefCell;
use std::os::unix::process::CommandExt;
use std::rc::Rc;
use std::time::{Duration, Instant};
use touchveil::Touchveil;

slint::include_modules!();

/// Touchveil's name for the app, also what `[streams] always_show` lists.
const TITLE: &str = "Share screen";

/// The portal's normal dialog (`TOUCHVEIL_SHARE_FALLBACK` names another, for tests).
const DIALOG: &str = "hyprland-share-picker";

/// How long Touchveil gets to show the app: on its own, or after a tap on Show.
const SHOW_WITHIN: Duration = Duration::from_secs(4);
const TAP_WITHIN: Duration = Duration::from_secs(20);

/// A finger that comes down this soon after the app appeared was meant for what was
/// there before.
const GUARD: Duration = Duration::from_millis(400);

/// A still picture is sent again this often, so that Touchveil has one whenever it looks.
const RESEND: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq)]
enum Answer {
    Pick(usize, bool),
    Deny,
    Dialog,
}

fn main() {
    let list = |name: &str| {
        std::env::var_os(name).map_or(String::new(), |v| v.to_string_lossy().into_owned())
    };
    let previews = Previews::connect();
    let mut sources = portal::screens(&list("XDPH_OUTPUT_SHARING_LIST"));
    if sources.is_empty() {
        // Before 1.5 the portal does not list the monitors.
        let outputs = previews.as_ref().map_or(Vec::new(), Previews::outputs);
        sources.extend(outputs.into_iter().map(|o| Source::Screen {
            name: o.name,
            size: (0, 0),
        }));
    }
    let info = hyprland::windows();
    let mut windows = portal::windows(&list("XDPH_WINDOW_SHARING_LIST"));
    windows.sort_by_key(|w| match w {
        Source::Window { address, .. } => info.get(address).map_or(u32::MAX, |i| i.recent),
        Source::Screen { .. } => 0,
    });
    sources.extend(windows);
    let tiles = sources.iter().map(|s| tile(s, &info)).collect();

    match ask(&sources, tiles, previews) {
        Ok(Answer::Pick(i, token)) => println!("{}", sources[i].selection(token)),
        Ok(Answer::Deny) => {}
        Ok(Answer::Dialog) => dialog(),
        Err(e) => {
            eprintln!("touchveil-share-picker: {e}, using the normal dialog");
            dialog()
        }
    }
}

/// Becomes the normal dialog: same arguments, variables and stdout.
fn dialog() -> ! {
    let program = std::env::var_os("TOUCHVEIL_SHARE_FALLBACK").unwrap_or_else(|| DIALOG.into());
    let err = std::process::Command::new(&program)
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("touchveil-share-picker: {}: {err}", program.display());
    std::process::exit(1);
}

fn tile(s: &Source, info: &std::collections::HashMap<u64, hyprland::Info>) -> Tile {
    let (title, sub, monitor) = match s {
        Source::Screen { name, size: (0, _) } => (name, "Monitor".into(), true),
        Source::Screen { name, size: (w, h) } => (name, format!("Monitor, {w}×{h}"), true),
        Source::Window {
            address,
            class,
            title,
            ..
        } => (
            if title.is_empty() { class } else { title },
            info.get(address)
                .map_or(String::new(), |i| format!("Workspace {}", i.workspace)),
            false,
        ),
    };
    Tile {
        title: title.into(),
        sub: sub.into(),
        monitor,
        ..Default::default()
    }
}

/// Size of the picture in pixels and its scale: the touchscreen's, if it is known.
fn touchscreen(tv: &Touchveil, sources: &[Source], outputs: &[preview::Output]) -> (u32, u32, f32) {
    let output = match tv.monitor() {
        Some(name) => outputs.iter().find(|o| o.name == name),
        None if outputs.len() == 1 => outputs.first(),
        None => None,
    };
    let Some(o) = output.filter(|o| o.size.0 >= 320 && o.size.1 >= 320) else {
        return (1280, 720, 1.0);
    };
    let logical = sources.iter().find_map(|s| match s {
        Source::Screen { name, size } if *name == o.name && size.0 > 0 => Some(size.0),
        _ => None,
    });
    let scale = logical.map_or(1.0, |w| o.size.0 as f32 / w as f32);
    (o.size.0, o.size.1, scale.clamp(1.0, 4.0))
}

/// Slint without a window system: it draws into memory.
struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

/// Shows the question on the touchscreen and waits for the answer.
fn ask(sources: &[Source], tiles: Vec<Tile>, previews: Option<Previews>) -> Result<Answer, String> {
    let tv = Touchveil::load();
    if !tv.running() {
        return Err("Touchveil is not running".into());
    }
    if !tv.shows_apps() {
        return Err("Touchveil's config turns touch apps that ask off".into());
    }
    let outputs = previews.as_ref().map_or(Vec::new(), Previews::outputs);
    let (w, h, scale) = touchscreen(&tv, sources, &outputs);

    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone()))).map_err(|e| e.to_string())?;
    let ui = Picker::new().map_err(|e| e.to_string())?;
    window
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    window.set_size(PhysicalSize::new(w, h));
    let model = Rc::new(VecModel::from(tiles));
    ui.set_tiles(model.clone().into());
    ui.set_remember(std::env::args_os().any(|a| a == "--allow-token"));
    let answer: Rc<RefCell<Option<Answer>>> = Rc::default();
    let set = |a: Answer| {
        let answer = answer.clone();
        move || *answer.borrow_mut() = Some(a.clone())
    };
    ui.on_deny(set(Answer::Deny));
    ui.on_dialog(set(Answer::Dialog));
    let (picked, weak) = (answer.clone(), ui.as_weak());
    ui.on_picked(move |i| {
        let token = weak.upgrade().is_some_and(|ui| ui.get_remember());
        *picked.borrow_mut() = Some(Answer::Pick(i as usize, token));
    });
    ui.show().map_err(|e| e.to_string())?;

    let (tx, pictures) = std::sync::mpsc::channel();
    if let Some(p) = previews {
        let sources = sources.to_vec();
        std::thread::spawn(move || p.run(&sources, &tx));
    }

    let surface = Surface::open(&Options::new(TITLE, w, h).ask(true)).map_err(|e| e.to_string())?;
    let within = if tv.always_shows(TITLE) {
        SHOW_WITHIN
    } else {
        TAP_WITHIN
    };
    let opened = Instant::now();
    let mut shown: Option<Instant> = None;
    // The finger that taps and scrolls; others are ignored.
    let mut finger: Option<(u32, LogicalPosition)> = None;
    let mut pixels = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
    let mut bytes = vec![0u8; pixels.len() * 4];
    let mut sent: Option<Instant> = None;
    loop {
        let mut next = surface.wait_event(Some(Duration::from_millis(16)));
        while let Some(ev) = next {
            let at =
                |x: f32, y: f32| LogicalPosition::new(x * w as f32 / scale, y * h as f32 / scale);
            let button = PointerEventButton::Left;
            let send = |e: WindowEvent| window.window().dispatch_event(e);
            match ev {
                Event::Shown => shown = Some(Instant::now()),
                Event::Hidden => {
                    // Closed by hand means no; if Touchveil itself is gone, ask elsewhere.
                    return Ok(if tv.running() {
                        Answer::Deny
                    } else {
                        Answer::Dialog
                    });
                }
                Event::Down { id, x, y } => {
                    if finger.is_none() && shown.is_some_and(|t| t.elapsed() >= GUARD) {
                        let position = at(x, y);
                        finger = Some((id, position));
                        send(WindowEvent::PointerMoved { position });
                        send(WindowEvent::PointerPressed { position, button });
                    }
                }
                Event::Move { id, x, y } if finger.is_some_and(|f| f.0 == id) => {
                    let position = at(x, y);
                    finger = Some((id, position));
                    send(WindowEvent::PointerMoved { position });
                }
                Event::Up { id } => {
                    if let Some((_, position)) = finger.take_if(|f| f.0 == id) {
                        send(WindowEvent::PointerReleased { position, button });
                        send(WindowEvent::PointerExited);
                    }
                }
                Event::Cancel { id } if finger.is_some_and(|f| f.0 == id) => {
                    finger = None;
                    send(WindowEvent::PointerExited);
                }
                _ => {}
            }
            next = surface.poll_event();
        }
        slint::platform::update_timers_and_animations();
        if let Some(a) = answer.borrow_mut().take() {
            return Ok(a);
        }
        if shown.is_none() && opened.elapsed() > within {
            return Err("Touchveil did not show the question in time".into());
        }
        for (i, p) in pictures.try_iter() {
            if let Some(mut t) = model.row_data(i) {
                t.image = slint::Image::from_rgba8(p);
                t.has_image = true;
                model.set_row_data(i, t);
            }
        }
        let drawn = window.draw_if_needed(|r| {
            r.render(&mut pixels, w as usize);
        });
        if drawn {
            for (b, p) in bytes.chunks_exact_mut(4).zip(&pixels) {
                b.copy_from_slice(&[p.red, p.green, p.blue, 255]);
            }
        }
        if drawn || sent.is_none_or(|t| t.elapsed() > RESEND) {
            surface
                .submit_rgba(&bytes, w as usize * 4)
                .map_err(|e| e.to_string())?;
            sent = Some(Instant::now());
        }
    }
}
