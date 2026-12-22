# YouTube and other programs on the touchscreen

`touchveil-window PROGRAM` runs a Wayland program as a Touchveil app, in a compositor of
its own that has no screen. The picture goes to the touchscreen through the Touchveil SDK
as GPU buffers (through memory where the driver cannot make them, as with NVIDIA), the
fingers arrive as real Wayland touches. The desktop's compositor is
not involved, so a game that grabs the pointer there does not matter.

`touchveil-firefox` uses it for YouTube in Firefox, with a profile of its own and without
tabs or an address bar:

- A tap on a text field brings the desktop's keyboard there: an invisible window on the
  desktop takes the focus (layer shell, as in Hyprland and Sway). It goes back to the
  window that had it on Enter in the search, Escape, *Done typing*, a tap beside the
  field, on leaving the app, or after 20 seconds without a key. *Keyboard here* shows one
  on the touchscreen instead, as does a desktop without a layer shell or a keyboard.
- YouTube gets a slim top bar and uses the width of the screen (`firefox/userContent.css`;
  `layout.css.devPixelsPerPx` in `firefox/user.js` is the zoom).
- Beside a fullscreen video there are large buttons for 10 seconds back and on.
- Leaving the app pauses what plays, coming back plays on.

```sh
./install.sh                 # to ~/.local
touchveil-firefox --setup    # once, on the desktop: sign in, install an ad blocker
touchveil-firefox            # on the touchscreen, also in the menu as "YouTube (Touchveil)"
touchveil-firefox https://youtu.be/…   # a video, also while the app is running
```

`TOUCHVEIL_FIREFOX` names another Firefox, `TOUCHVEIL_RENDER_NODE` another GPU,
`TOUCHVEIL_WINDOW_COPY=1` always takes the way through memory, `TOUCHVEIL_WINDOW_STATS=1` prints the frames of every second.
