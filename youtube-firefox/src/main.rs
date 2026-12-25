//! Runs a Wayland program in a compositor of its own that has no screen: the program's
//! picture goes to the touchscreen through the Touchveil SDK, the fingers come back as
//! `wl_touch`. Nothing passes through the desktop's compositor, so a game that grabs the
//! pointer there does not get in the way.
//!
//!   touchveil-window [--title=NAME] [--size=2560x720] [--fps=60] [--no-ask] PROGRAM [ARGS]

mod buttons;
mod desk;
mod keys;
mod media;
mod options;
mod render;
mod state;
mod text_input;

use media::Command;
use options::Options;
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use state::State;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::ExitCode;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};
use touchveil::{Event, Surface};

type Error = Box<dyn std::error::Error>;

/// Frames a second while Touchveil does not show the picture; enough for the preview in
/// its list.
const HIDDEN_FPS: u32 = 2;

fn main() -> ExitCode {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .try_init();
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("touchveil-window: {e}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("touchveil-window: {e}");
            ExitCode::FAILURE
        }
    }
}

/// How long nothing at all may happen: the media player's state and the end of the program
/// are only looked at.
const LOOK: Duration = Duration::from_millis(100);
const LOOK_HIDDEN: Duration = Duration::from_millis(500);
/// While something of ours waits for its time (a held key, a finger at the edge).
const SOON: Duration = Duration::from_millis(8);

/// Hands on Touchveil's events, and wakes the main loop for each through the returned
/// descriptor.
fn events(surface: Arc<Surface>) -> Result<(Receiver<Event>, Arc<OwnedFd>), Error> {
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
    let (sender, receiver) = std::sync::mpsc::channel();
    let waker = wake.clone();
    std::thread::spawn(move || {
        while let Some(event) = surface.wait_event(None) {
            if sender.send(event).is_err() {
                return;
            }
            unsafe { libc::eventfd_write(waker.as_raw_fd(), 1) };
        }
    });
    Ok((receiver, wake))
}

fn run(options: &Options) -> Result<ExitCode, Error> {
    let (width, height) = options.size;
    let open = |gpu| {
        Surface::open(
            &touchveil::Options::new(&options.title, width, height)
                .app_name(&options.title)
                .ask(options.ask)
                .gpu(gpu),
        )
    };
    let copy = std::env::var_os("TOUCHVEIL_WINDOW_COPY").is_some();
    let (surface, memory) = match (!copy).then(|| open(true)) {
        Some(Ok(surface)) => (surface, None),
        Some(Err(touchveil::Error::Gpu(e))) => {
            eprintln!("touchveil-window: {e}; the picture goes through memory instead");
            (open(false)?, Some(options.size))
        }
        Some(Err(e)) => return Err(e.into()),
        None => (open(false)?, Some(options.size)),
    };
    if memory.is_some() {
        // Touchveil may look before there is a picture.
        let black = [0, 0, 0, 255].repeat((width * height) as usize);
        surface.submit_rgba(&black, width as usize * 4)?;
    }
    let surface = Arc::new(surface);
    let (events, wake) = events(surface.clone())?;
    let mut display: Display<State> = Display::new()?;
    let mut renderer = render::Renderer::new(memory)?;
    let mut state = State::new(&display.handle(), &mut renderer, options)?;
    let listener = ListeningSocket::bind_auto("touchveil", 0..64)?;
    let socket = listener.socket_name().ok_or("no socket name")?.to_owned();

    let mut child = std::process::Command::new(&options.program[0]);
    child
        .args(&options.program[1..])
        .env("WAYLAND_DISPLAY", &socket)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_SOCKET");
    // The program ends with us, also if we are killed.
    unsafe {
        child.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = child
        .spawn()
        .map_err(|e| format!("{}: {e}", options.program[0]))?;

    let mut buttons = buttons::Buttons::new(media::Media::new(child.id()));
    let stats = std::env::var_os("TOUCHVEIL_WINDOW_STATS").is_some();
    let (mut frames, mut second) = (0, Instant::now());
    let mut next = Instant::now();
    loop {
        while let Some(stream) = listener.accept()? {
            display
                .handle()
                .insert_client(stream, Arc::new(state::ClientState::default()))?;
        }
        display.dispatch_clients(&mut state)?;
        let mut count = 0;
        unsafe { libc::eventfd_read(wake.as_raw_fd(), &mut count) };
        while let Ok(event) = events.try_recv() {
            match event {
                Event::Shown => {
                    state.suspend(false);
                    state.dirty = true;
                    next = Instant::now();
                    buttons.media.send(Command::Return);
                }
                Event::Hidden => {
                    buttons.media.send(Command::Leave);
                    state.suspend(true);
                }
                _ => {}
            }
            if !buttons.handle(event, &mut state) {
                state.touch(event);
            }
        }
        state.release_held();
        state.end_hover();
        buttons.type_from_desk(&mut state);
        buttons.update(&surface, &mut state)?;

        // Only a commit of the program brings a new picture, or asks for the next one.
        let now = Instant::now();
        if state.dirty && now >= next {
            let fps = if surface.is_shown() {
                options.fps
            } else {
                HIDDEN_FPS
            };
            let step = Duration::from_secs(1) / fps;
            next = (next + step).max(now);
            if renderer.send(&state, &surface)? {
                state.dirty = false;
                frames += 1;
            }
            state.send_frames();
        }
        display.flush_clients()?;
        if stats && second.elapsed() >= Duration::from_secs(1) {
            println!("frames {frames}");
            (frames, second) = (0, Instant::now());
        }
        if let Some(status) = child.try_wait()? {
            return Ok(ExitCode::from(status.code().unwrap_or(1) as u8));
        }

        let mut wait = if surface.is_shown() {
            LOOK
        } else {
            LOOK_HIDDEN
        };
        if state.dirty {
            wait = wait.min(next.saturating_duration_since(Instant::now()));
        }
        if state.waits() || buttons.waits() {
            wait = wait.min(SOON);
        }
        let poll_fd = |fd: i32| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut fds = [
            poll_fd(display.as_fd().as_raw_fd()),
            poll_fd(listener.as_fd().as_raw_fd()),
            poll_fd(wake.as_raw_fd()),
            // Negative: not looked at.
            poll_fd(buttons.desk_fd()),
        ];
        unsafe {
            libc::poll(
                fds.as_mut_ptr(),
                fds.len() as libc::nfds_t,
                wait.as_micros().div_ceil(1000) as i32,
            )
        };
    }
}
