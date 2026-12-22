# touchveil-share-picker

When Discord, OBS or a browser wants to share the screen under Hyprland,
xdg-desktop-portal-hyprland asks what to share. With this program the question comes up
on the touchscreen: tap a monitor or a window, or *Don't share*.

It needs a Touchveil version that knows the question. Without one, or when Touchveil is
not running, the portal's normal dialog appears as before.

## Install

```sh
./install.sh
```

This builds the program (Rust 1.92 or newer) and installs it to `~/.local/bin`
(`PREFIX=/usr/local ./install.sh` for another place). Then name it in
`~/.config/hypr/xdph.conf`, with its full path (no `~`):

```
screencopy {
    custom_picker_binary = /home/YOU/.local/bin/touchveil-share-picker
}
```

and restart the portal: `systemctl --user restart xdg-desktop-portal-hyprland`.

To undo it, remove the line and restart the portal again.

## How it works

The portal starts the picker with the windows and (version 1.5 and later) monitors in
`XDPH_*` variables and reads `[SELECTION]<flags>/screen:NAME` or `/window:ID` from its
output. The picker passes the lists on to Touchveil's overlay over a Unix socket next to
the one of Touchveil's daemon (see [protocol.rs](src/protocol.rs)) and prints the answer.
If the question is not on the touchscreen within 3 seconds, it starts
`hyprland-share-picker`, the portal's own dialog.

*Remember* on the touchscreen allows the program to share the same again without asking,
if it supports that. The portal does not say which program asks.

Tests: `cargo test`.
