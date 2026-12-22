#!/usr/bin/env bash
# YouTube app test: the installed app (install.sh) with a test page in
# YouTube's place, as a touch app in front of the real touchveil-overlay. A private
# PipeWire, the overlay in a headless Sway (2560x720, no GPU, no input devices); a small
# Python daemon on Touchveil's socket sends the touches.
#
#   tests/app.sh path/to/touchveil-overlay path/to/touchveil-youtube [screenshot dir]
#
# Needs sway, grim, pipewire, wireplumber, dbus-daemon, ffmpeg, wtype and python3.
# Checks that
#   1. the app asks to be shown and Show shows the page,
#   2. a tap clicks, two fingers arrive as two, a drag scrolls,
#   3. the bar plays, pauses, seeks, goes back and opens the subscriptions, its fingers never
#      reach the page; Search takes the real keyboard,
#   4. the panel gesture cancels the fingers and pauses the video, opening the app again
#      plays on, but not a video that was paused by hand,
#   5. the playing video arrives at a usable frame rate (printed).
set -euo pipefail
cd "$(dirname "$0")"
OVERLAY=$(realpath "$1") APP=$(realpath "$2") SHOTS=${3:-}
[ -n "$SHOTS" ] && mkdir -p "$SHOTS" && SHOTS=$(realpath "$SHOTS")

WORK=$(mktemp -d)
export XDG_RUNTIME_DIR="$WORK/run" XDG_STATE_HOME="$WORK/state" XDG_CONFIG_HOME="$WORK/config"
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY DISPLAY SWAYSOCK HYPRLAND_INSTANCE_SIGNATURE DBUS_SESSION_BUS_ADDRESS
cleanup() {
    jobs -p | xargs -r kill 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT

fail() {
    echo "FAIL: $*"
    for f in app web overlay; do echo "--- $f"; tail -25 "$WORK/$f.log" 2>/dev/null || true; done
    [ -n "$SHOTS" ] && grim "$SHOTS/fail.png"
    exit 1
}
# Waits up to 15 s until file $1 has a line with $2.
expect() {
    for _ in $(seq 150); do
        grep -q -- "$2" "$WORK/$1.log" 2>/dev/null && return 0
        sleep 0.1
    done
    fail "expected \"$2\" in $1.log"
}
wait_socket() {
    for _ in $(seq 100); do [ -S "$1" ] && return 0; sleep 0.1; done
    fail "no socket $1"
}
send() { printf '%s\n' "$@" >"$WORK/commands"; sleep 0.15; }
tap() { send "down 0 $1 $2"; send "up 0"; sleep 0.4; }
shot() { if [ -n "$SHOTS" ]; then grim "$SHOTS/$1.png"; fi; }

ffmpeg -nostdin -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=60 -t 30 -c:v libvpx -deadline realtime \
    -cpu-used 8 -b:v 4M "$WORK/video.webm"
cp page.html "$WORK/index.html"
# Serves the page (with byte ranges, for seeking); /log/... only lands in the log.
python3 -I -c '
import http.server, os, re, sys
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def do_GET(self):
        path = os.path.join(sys.argv[1], os.path.basename(self.path) or "index.html")
        data = b"" if self.path.startswith("/log/") or not os.path.isfile(path) else open(path, "rb").read()
        r = re.match(r"bytes=(\d+)-", self.headers.get("Range", ""))
        start = int(r[1]) if r else 0
        self.send_response(206 if r else 200)
        if r: self.send_header("Content-Range", f"bytes {start}-{len(data)-1}/{len(data)}")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Type", "video/webm" if path.endswith("webm") else "text/html")
        self.send_header("Content-Length", str(len(data) - start))
        self.end_headers()
        self.wfile.write(data[start:])
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
open(sys.argv[2], "w").write(str(s.server_port))
s.serve_forever()
' "$WORK" "$WORK/port" >/dev/null 2>"$WORK/web.log" &

dbus-daemon --session --address="unix:path=$XDG_RUNTIME_DIR/bus" --nofork --nopidfile >/dev/null 2>&1 &
wait_socket "$XDG_RUNTIME_DIR/bus"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
pipewire >"$WORK/pipewire.log" 2>&1 &
wait_socket "$XDG_RUNTIME_DIR/pipewire-0"
# Without systemd, WirePlumber's Bluetooth monitor stops it (0.4 reads Lua, 0.5 conf).
mkdir -p "$XDG_CONFIG_HOME/wireplumber/bluetooth.lua.d" "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d"
echo 'bluez_monitor.enabled = false' >"$XDG_CONFIG_HOME/wireplumber/bluetooth.lua.d/80-off.lua"
echo 'wireplumber.profiles = { main = { monitor.bluez = disabled, monitor.bluez-midi = disabled } }' \
    >"$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d/90-off.conf"
wireplumber >"$WORK/wireplumber.log" 2>&1 &

WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c /dev/null >"$WORK/sway.log" 2>&1 &
for _ in $(seq 100); do
    SWAYSOCK=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'sway-ipc.*' | head -n1)
    [ -n "$SWAYSOCK" ] && swaymsg -s "$SWAYSOCK" -t get_version >/dev/null 2>&1 && break
    sleep 0.1
done
export SWAYSOCK
WAYLAND_DISPLAY=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -printf '%f\n' | head -n1)
export WAYLAND_DISPLAY
swaymsg -q output HEADLESS-1 resolution 2560x720

# Stand-in for the daemon: passes the lines of the command pipe on to the overlay.
mkfifo "$WORK/commands"
python3 -I -c '
import socket, sys, threading
s = socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); s.listen(1)
log = open(sys.argv[3], "w", buffering=1)
conn = s.accept()[0]
threading.Thread(target=lambda: [log.write(l) for l in conn.makefile()], daemon=True).start()
while True:
    with open(sys.argv[2]) as cmds:
        for line in cmds: conn.sendall(line.encode())
' "$XDG_RUNTIME_DIR/touchveil.sock" "$WORK/commands" "$WORK/daemon.log" &
wait_socket "$XDG_RUNTIME_DIR/touchveil.sock"
cat >"$WORK/overlay.toml" <<'EOF'
[gesture]
edge = "right"
fingers = 2
[overlay]
monitor = "HEADLESS-1"
edge_hint = "off"
[grid]
columns = 1
rows = 1
[[widget]]
type = "touchapps"
label = "Touch apps"
col = 1
row = 1
EOF
"$OVERLAY" --socket "$XDG_RUNTIME_DIR/touchveil.sock" --config "$WORK/overlay.toml" >"$WORK/overlay.log" 2>&1 &
expect overlay "^connected:"

SANDBOX=()
[ "$(id -u)" = 0 ] && SANDBOX=(--no-sandbox)
TOUCHVEIL_YOUTUBE_TEST_PAGE="http://127.0.0.1:$(cat "$WORK/port")/" TOUCHVEIL_YOUTUBE_STATS=1 \
    "$APP" "${SANDBOX[@]}" --ozone-platform=wayland >"$WORK/app.log" 2>&1 &
expect web "/log/ready/"
expect daemon "^open$"
send open
# The box is there once the screen is no longer one plain color.
for _ in $(seq 50); do
    [ "$(grim -t png - | wc -c)" -gt 30000 ] && break
    sleep 0.2
done
sleep 0.5
shot 1-box
tap "${SHOW_X:-0.596}" "${SHOW_Y:-0.629}"
sleep 1
shot 2-page

# The bar (bar.html) on the left, 112 pixels wide, from top to bottom.
BX=0.02 SEARCH=0.19 SUBSCRIPTIONS=0.31 BACK=0.56 PLAY=0.69 PLUS=0.94

tap 0.33 0.28
expect web "/log/touchstart/1/733/202"
expect web "/log/click"
sleep 0.5
send "down 1 0.5 0.8" "down 2 0.6 0.8"
send "up 1" "up 2"
expect web "/log/touchstart/2/1424/576"
send "down 3 0.2 0.8"
for y in 0.7 0.6 0.5 0.4 0.3; do send "move 3 0.2 $y"; done
send "up 3"
expect web "/log/scrolled/true"
echo "ok: a tap clicks, two fingers arrive, a drag scrolls"

touches=$(grep -c /log/touchstart "$WORK/web.log")
tap $BX $PLAY
expect web "/log/play"
sleep 6
shot 3-playing
fps=$(grep '^frames' "$WORK/app.log" | tail -4 | awk '{ n += $2 } END { print n / NR }')
tap $BX $PLUS
expect web "/log/seeked/1[5-9]"
tap $BX $PLAY
expect web "/log/pause"
tap $BX $BACK
expect web "/log/key/32769"
[ "$(grep -c /log/touchstart "$WORK/web.log")" = "$touches" ] || fail "a finger on a button reached the page"
# From the video straight to the subscriptions.
tap 0.33 0.28
sleep 0.5
tap $BX $SUBSCRIPTIONS
expect web "/log/open/FEsubscriptions"
plays=$(grep -c "/log/play " "$WORK/web.log")
tap $BX $PLAY
[ "$(grep -c "/log/play " "$WORK/web.log")" = "$plays" ] || fail "Play did something without a video"
echo "ok: the bar plays, seeks, pauses, goes back and opens the subscriptions"

tap $BX $SEARCH
expect web "/log/search/ "
sleep 1.5
shot 4-search
wtype -s 300 "big buck" # its first keys get lost without a pause
wtype -s 300 -k Return
expect web "/log/search/big%20buck"
sleep 0.5
swaymsg -t get_tree | grep -q '"Search YouTube"' && fail "the search window stayed"
echo "ok: the search takes the real keyboard"

# Leaves the app with the panel gesture.
leave() {
    send "down 4 0.995 0.4" "down 5 0.995 0.6"
    for x in 0.97 0.94 0.91 0.88 0.85; do send "move 4 $x 0.4" "move 5 $x 0.6"; done
    send "up 4" "up 5"
    sleep 1
}
# Opens it again: the panel's widget, then the only app in the list.
come_back() {
    tap 0.77 0.55
    sleep 1
    shot "$1"
    tap 0.25 0.4
    sleep 1.5
}
count() { grep -c "GET /log/$1 " "$WORK/web.log" || true; }

tap 0.33 0.28
sleep 0.5
tap $BX $PLAY
sleep 0.5
plays=$(count play) pauses=$(count pause)
leave
shot 5-panel
expect web "/log/touchcancel/"
[ "$(count pause)" = $((pauses + 1)) ] || fail "leaving did not pause the video"
come_back 6-list
shot 7-back
[ "$(count play)" = $((plays + 1)) ] || fail "the video did not play on"
tap $BX $PLAY
leave
come_back 8-list
[ "$(count play)" = $((plays + 1)) ] || fail "a video paused by hand played on"
echo "ok: the panel gesture takes the fingers back and pauses, coming back plays on"
echo "ok: the video arrived with $fps frames a second (2560x720, no GPU)"
