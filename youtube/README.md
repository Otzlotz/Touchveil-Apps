# YouTube for Touchveil

[VacuumTube](https://github.com/shy1132/VacuumTube) (MIT), a desktop program around
YouTube's TV interface, as a Touchveil touch app: home, search, subscriptions, playlists
and sign-in come from YouTube itself. Tap tiles, drag lists. Touchveil draws buttons over
the picture on the right: *Back*, and while a video is open also *Play / Pause*, *- 10 s*
and *+ 10 s*. A screen wider than 16:9 then has *Home*, *Search*, *Subscriptions* and
*Library* on the left, because YouTube's own menu is missing in a video. Touchveil's
panel gesture leaves the app. That pauses the video; it plays on when you open the app
again from "Touch apps", unless you had paused it yourself.

Your own buttons can go over it too (`[[streams.overlay]]` in Touchveil's config); there
`send = 1` to `8` presses *+ 10 s*, *- 10 s*, *Play / Pause*, *Back*, *Home*, *Search*,
*Subscriptions* and *Library*.

## Install

Needs Touchveil 0.3 with touch apps, Rust, and PipeWire's headers and clang to build
(Arch: `pacman -S rust pipewire clang`). x86_64 only.

```sh
./install.sh              # to ~/.local, downloads VacuumTube (120 MB)
touchveil-youtube                    # Touchveil asks: Show, Always show, Not now
touchveil-youtube https://youtu.be/… # opens a video; also while the app is running
```

| Option | |
|---|---|
| `--size=2560x720` | the touchscreen's size in pixels |
| `--fps=60` | highest frame rate while shown |
| `--no-ask` | wait in Touchveil's list "Touch apps" instead of asking |

Settings and login are in `~/.config/touchveil-youtube`, apart from a VacuumTube you
installed yourself. VacuumTube's own settings are on YouTube's settings page; it blocks
ads and hides its on-screen arrows here (`touch_overlay`).

## How it works

`install.sh` unpacks a pinned VacuumTube release (checked by its SHA-256) and puts
`app/` where Electron looks first; VacuumTube's own code stays unchanged beside it.
`app/main.js` gives it an offscreen window in place of the normal one. Every `paint`
goes through the addon to Touchveil; fingers become `Input.dispatchTouchEvent`. The
buttons act on the page's `<video>` element, *Back* sends the gamepad's B key.

The picture is copied over the CPU. While the app is not shown it draws 2 frames a second.

To update VacuumTube, change `VERSION` and the checksum in `install.sh`, then run
`tests/app.sh`.

## Tests

`src/` is the addon, a small Node-API wrapper around the Touchveil SDK. The SDK is in a
private repository, so building needs access to it (`.cargo/config.toml` makes cargo use
git's own login), and CI only checks what needs no build.

```sh
cargo test && node --test tests/*.test.js
PREFIX=/tmp/yt ./install.sh
tests/app.sh path/to/touchveil-overlay /tmp/yt/bin/touchveil-youtube [screenshot dir]
```
