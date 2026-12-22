#!/bin/sh
# Builds the Touchveil addon, downloads VacuumTube and puts both together.
#
#   ./install.sh              install or update
#   ./install.sh --uninstall  remove again (settings and login are kept)
#
# PREFIX (default ~/.local) sets where it goes.
set -eu

VERSION=2.1.1
SHA256_x64=b1eb32589e33641defa39b06faaa908cc7b2f87ac149b8f343e4857dadd5dae4

cd "$(dirname "$0")"
PREFIX=${PREFIX:-$HOME/.local}
DIR=$PREFIX/share/touchveil-youtube
BIN=$PREFIX/bin/touchveil-youtube
DESKTOP=$PREFIX/share/applications/touchveil-youtube.desktop
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}/touchveil-youtube

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }

if [ "${1:-}" = "--uninstall" ]; then
    rm -rf "$DIR" "$CACHE"
    rm -f "$BIN" "$DESKTOP"
    say "Removed. Settings and login stay in ${XDG_CONFIG_HOME:-$HOME/.config}/touchveil-youtube."
    exit 0
fi

[ "$(uname -m)" = x86_64 ] || { echo "Only x86_64 so far." >&2; exit 1; }
for tool in cargo curl tar sha256sum; do
    command -v "$tool" >/dev/null || { echo "$tool is missing" >&2; exit 1; }
done
pkg-config --exists libpipewire-0.3 || {
    echo "PipeWire's headers are missing. Arch: pacman -S pipewire clang" >&2
    exit 1
}

say "Building the Touchveil addon"
cargo build --release --locked

ARCHIVE=$CACHE/VacuumTube-$VERSION-x64.tar.gz
if ! echo "$SHA256_x64  $ARCHIVE" | sha256sum --check --status 2>/dev/null; then
    say "Downloading VacuumTube $VERSION (about 120 MB)"
    mkdir -p "$CACHE"
    curl -fL --progress-bar -o "$ARCHIVE" \
        "https://github.com/shy1132/VacuumTube/releases/download/v$VERSION/VacuumTube-x64.tar.gz"
    echo "$SHA256_x64  $ARCHIVE" | sha256sum --check --quiet
fi

say "Installing to $DIR"
rm -rf "$DIR.new"
mkdir -p "$DIR.new" "$(dirname "$BIN")" "$(dirname "$DESKTOP")"
tar xzf "$ARCHIVE" -C "$DIR.new" --strip-components=1
# Electron starts resources/app when there is no app.asar.
mv "$DIR.new/resources/app.asar" "$DIR.new/resources/vacuumtube.asar"
mkdir "$DIR.new/resources/app"
cp app/*.js app/*.css app/*.html app/package.json "$DIR.new/resources/app/"
cp target/release/libtouchveil_electron.so "$DIR.new/resources/app/touchveil.node"
rm -rf "$DIR"
mv "$DIR.new" "$DIR"

printf '#!/bin/sh\nexec "%s/vacuumtube" "$@"\n' "$DIR" >"$BIN"
chmod 755 "$BIN"
cat >"$DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=YouTube (Touchveil)
Comment=YouTube on the touchscreen
Exec=$BIN %u
Icon=youtube
Terminal=false
Categories=AudioVideo;Video;
EOF

say "Done. Start it with: $BIN"
