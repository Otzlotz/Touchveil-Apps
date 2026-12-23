# touchveil-share-picker

When Discord, OBS or a browser wants to share the screen under Hyprland,
xdg-desktop-portal-hyprland asks what to share. With this program the question comes up
on the touchscreen, as a Touchveil app: monitors and windows with a small live picture,
tap one to share it, or *Don't share*.

It needs a Touchveil with touch apps (`[streams] always_show` in its
`config.example.toml`); update an older one first. With an older one the normal dialog
appears after 20 seconds, and without Touchveil right away.

## Install

```sh
./install.sh
```

This builds the program (Rust 1.96 or newer) and installs it to `~/.local/bin`
(`PREFIX=/usr/local ./install.sh` for another place). Cargo fetches the Touchveil SDK
from [Touchveil's repository](https://github.com/Otzlotz/Touchveil).

Then name the program in `~/.config/hypr/xdph.conf`, with its full path (no `~`):

```
screencopy {
    custom_picker_binary = /home/YOU/.local/bin/touchveil-share-picker
}
```

and restart the portal: `systemctl --user restart xdg-desktop-portal-hyprland`. To undo
it, remove the line and restart the portal again.

Touchveil asks once whether it may show "Share screen": tap *Always show*. Or allow it
beforehand in `~/.config/touchveil/config.toml`:

```toml
[streams]
always_show = ["Share screen"]
```

## Use

- A tap on a monitor or window shares it. Monitors come first, then the windows, the last
  used one first. Swipe up for more.
- *Remember* allows the program to share the same again without asking, if it supports
  that.
- *Don't share*, or closing the overlay, shares nothing.
- *Normal dialog* opens the portal's own dialog (`hyprland-share-picker`), for example to
  share a region. It also opens when Touchveil is not running, or does not show the
  question within 4 seconds (20 seconds as long as Touchveil's box asks first).

The portal does not tell which program asks, so the question cannot name it.

## Tests

`cargo test`, and with a real Touchveil overlay in a headless Sway:

```sh
cargo build && ./test.py /path/to/touchveil-overlay
```
