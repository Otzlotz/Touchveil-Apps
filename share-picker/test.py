#!/usr/bin/env python3
"""Runs the picker with a real Touchveil overlay in a headless Sway.

    ./test.py /path/to/touchveil-overlay [folder for screenshots]

Needs sway, grim, pipewire, wireplumber and dbus. This script plays Touchveil's daemon
(sends the touches), the portal (starts the picker) and the portal's normal dialog. Sway
has no pictures of windows, so only monitors get a preview here. SIZE=2560x720 changes the
touchscreen."""
import os, signal, socket, subprocess, sys, tempfile, threading, time
from pathlib import Path

here = Path(__file__).resolve().parent
overlay_bin = Path(sys.argv[1]).resolve()
picker_bin = here / "target/debug/touchveil-share-picker"
shots = Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None
size = os.environ.get("SIZE", "1280x800")
W, H = map(int, size.split("x"))

tmp = tempfile.TemporaryDirectory()
work = Path(tmp.name)
run = work / "run"
run.mkdir(mode=0o700)
env = {k: v for k, v in os.environ.items()
       if k not in ("WAYLAND_DISPLAY", "DISPLAY", "SWAYSOCK", "HYPRLAND_INSTANCE_SIGNATURE")}
env |= {"XDG_RUNTIME_DIR": str(run), "XDG_CONFIG_HOME": str(work / "config"),
        "XDG_STATE_HOME": str(work / "state"), "DBUS_SESSION_BUS_ADDRESS": f"unix:path={run}/bus",
        "WLR_BACKENDS": "headless", "WLR_RENDERER": "pixman", "WLR_LIBINPUT_NO_DEVICES": "1",
        "TOUCHVEIL_SHARE_FALLBACK": str(work / "dialog")}
procs = []
daemon = None


def start(*cmd, log):
    p = subprocess.Popen(cmd, env=env, stdout=open(work / log, "w"), stderr=subprocess.STDOUT)
    procs.append(p)
    return p


def until(what, check, seconds=10):
    end = time.time() + seconds
    while time.time() < end:
        r = check()
        if r:
            return r
        time.sleep(0.05)
    shot("failed")
    raise SystemExit(f"FAIL: {what}\n--- sent by the overlay: {daemon and daemon.lines}\n--- overlay\n{(work / 'overlay.log').read_text()[-2000:]}"
                     f"\n--- picker\n{(work / 'picker.log').read_text()[-2000:]}")


class Daemon:
    """Opens and closes the overlay when it asks, and sends touches."""

    def __init__(self):
        self.lines, self.conn, self.obey = [], None, True
        self.is_open = False
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(str(run / "touchveil.sock"))
        self.listener.listen(1)
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            self.conn = self.listener.accept()[0]
            for line in self.conn.makefile():
                line = line.strip()
                self.lines.append(line)
                if line in ("open", "close") and self.obey:
                    self.send(line)

    def send(self, *lines):
        for line in lines:
            if line in ("open", "close"):
                self.is_open = line == "open"
        self.conn.sendall("".join(l + "\n" for l in lines).encode())

    def count(self, line):
        return self.lines.count(line)

    def tap(self, x, y):
        """A tap at a point in pixels."""
        self.send(f"down 0 {x / W} {y / H}")
        time.sleep(0.1)
        self.send("up 0")


def config(streams=""):
    d = work / "config/touchveil"
    d.mkdir(parents=True, exist_ok=True)
    (d / "config.toml").write_text(
        f'[overlay]\nmonitor = "HEADLESS-1"\nedge_hint = "off"\n[streams]\n{streams}\n')


def picker(*args):
    if "WAYLAND_DISPLAY" in env:
        until("the last question stays on the touchscreen", lambda: not visible())
    e = env | {
        "XDPH_OUTPUT_SHARING_LIST": f"10:HEADLESS-1:0:0:{W}:{H};10:HEADLESS-2:4000:0:1280:720;",
        "XDPH_WINDOW_SHARING_LIST": "".join(
            f"{i}[HC>]app[HT>]Window {i}[HE>]0[HA>]" for i in range(10, 30))}
    return subprocess.Popen([picker_bin, *args], env=e, stdout=subprocess.PIPE, text=True,
                            stderr=open(work / "picker.log", "w"))


def visible():
    """Is the question on the touchscreen? (the blue frame of the first tile)"""
    ppm = subprocess.run(["grim", "-t", "ppm", "-g", "20,200 3x3", "-"], env=env,
                         capture_output=True).stdout
    return len(ppm) >= 27 and abs(ppm[-27] - 0x4C) < 12 and ppm[-25] > 200


def shown(p):
    until("the question is not on the touchscreen", visible)
    assert p.poll() is None, "the picker ended: " + (work / "picker.log").read_text()
    time.sleep(0.6)


def answer(p, want):
    try:
        out = p.communicate(timeout=8)[0]
    except subprocess.TimeoutExpired:
        raise SystemExit(f"FAIL: no answer, expected {want!r}")
    if out != want:
        raise SystemExit(f"FAIL: {out!r} instead of {want!r}\n{(work / 'picker.log').read_text()}")


def shot(name):
    if shots:
        shots.mkdir(parents=True, exist_ok=True)
        subprocess.run(["grim", "-o", "HEADLESS-1", str(shots / f"{name}.png")], env=env)


def main():
    (work / "dialog").write_text('#!/bin/sh\necho "dialog $*"\n')
    (work / "dialog").chmod(0o755)
    (work / "picker.log").touch()
    wp = work / "config/wireplumber"
    (wp / "bluetooth.lua.d").mkdir(parents=True)
    (wp / "bluetooth.lua.d/80-off.lua").write_text("bluez_monitor.enabled = false\n")
    start("dbus-daemon", "--session", f"--address=unix:path={run}/bus", "--nofork", "--nopidfile", log="dbus.log")
    until("no session bus", (run / "bus").exists)
    start("pipewire", log="pipewire.log")
    until("no PipeWire", (run / "pipewire-0").exists)
    start("wireplumber", log="wireplumber.log")
    start("sway", "-c", "/dev/null", log="sway.log")
    sway = until("no Sway", lambda: next(run.glob("sway-ipc.*"), None))
    env["SWAYSOCK"] = str(sway)
    env["WAYLAND_DISPLAY"] = until("no display", lambda: next(
        (p.name for p in run.glob("wayland-*") if p.suffix != ".lock"), None))
    for c in ([f"output HEADLESS-1 resolution {size} position 0 0"], ["create_output"],
              ["output HEADLESS-2 resolution 1280x720 position 4000 0"],
              ["output HEADLESS-2 background #305080 solid_color"]):
        subprocess.run(["swaymsg", "-q", *c], env=env, check=True)

    config('always_show = ["Share screen"]')
    answer(picker("--allow-token"), "dialog --allow-token\n")
    print("ok: without Touchveil the normal dialog asks")

    global daemon
    daemon = d = Daemon()
    overlay = start(str(overlay_bin), log="overlay.log")
    until("the overlay does not connect", lambda: d.conn)
    # Where things are: three buttons of 220 pixels from the right, then the tiles.
    y = 53
    deny, dialog, remember = W - 130, W - 370, W - 610
    first = (100, 200)

    p = picker()
    shown(p)
    time.sleep(1)
    shot("question")
    d.tap(*first)
    answer(p, "[SELECTION]/screen:HEADLESS-1\n")
    until("the overlay stays open", lambda: not d.is_open)
    print("ok: it opens the overlay, a tap shares a monitor, the overlay closes")

    p = picker()
    shown(p)
    d.tap(remember, y)
    time.sleep(0.4)
    # Scroll all the way down (no tap), then the last row's first window.
    d.send(f"down 0 0.5 {(H - 60) / H}")
    for i in range(1, 25):
        d.send(f"move 0 0.5 {(H - 60 - i * 25) / H}")
        time.sleep(0.02)
    d.send("up 0")
    time.sleep(1.2)
    assert p.poll() is None, "scrolling answered"
    shot("scrolled")
    d.tap(W / 2, H / 2)
    out = p.communicate(timeout=8)[0]
    assert out.startswith("[SELECTION]r/window:"), out
    until("the overlay stays open", lambda: not d.is_open)
    print("ok: scrolling picks nothing, a tap shares a window, Remember allows a token")

    p = picker("--allow-token")
    shown(p)
    d.tap(remember, y)
    time.sleep(0.4)
    d.tap(*first)
    answer(p, "[SELECTION]/screen:HEADLESS-1\n")
    p = picker()
    shown(p)
    d.tap(deny, y)
    answer(p, "")
    p = picker()
    shown(p)
    d.send("close")
    answer(p, "")
    print("ok: \"Don't share\" and closing the overlay share nothing")

    p = picker("--allow-token")
    shown(p)
    d.tap(dialog, y)
    answer(p, "dialog --allow-token\n")
    time.sleep(0.5)
    d.obey = False
    answer(picker(), "dialog \n")
    d.obey = True
    # The overlay still waits for that open and would not ask for another one.
    d.send("open")
    time.sleep(0.5)
    d.send("close")
    print("ok: \"Normal dialog\", and it asks when the overlay does not open")

    p = picker()
    shown(p)
    overlay.send_signal(signal.SIGKILL)
    answer(p, "dialog \n")
    print("ok: when Touchveil dies the normal dialog asks")

    # Not in always_show: Touchveil's own box asks first.
    config()
    d.conn = None
    start(str(overlay_bin), log="overlay.log")
    until("the overlay does not connect", lambda: d.conn)
    n = d.count("open")
    p = picker()
    until("the overlay does not open", lambda: d.count("open") > n)
    time.sleep(1.5)
    shot("first-time")
    if size == "1280x800":
        d.tap(0.5 * W, 0.616 * H)  # Always show
        shown(p)
        d.tap(*first)
        answer(p, "[SELECTION]/screen:HEADLESS-1\n")
        assert "Share screen" in (work / "config/touchveil/config.toml").read_text()
        print("ok: \"Always show\" in Touchveil's box is kept")
    else:
        p.kill()
    print("all tests passed")


try:
    main()
finally:
    for p in reversed(procs):
        p.kill()
        p.wait()
