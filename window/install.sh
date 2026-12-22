#!/bin/sh
# Builds touchveil-window and installs it with touchveil-firefox.
#
#   ./install.sh              install or update
#   ./install.sh --uninstall  remove again (the Firefox profile is kept)
#
# PREFIX (default ~/.local) sets where it goes.
set -eu
cd "$(dirname "$0")"
PREFIX=${PREFIX:-$HOME/.local}
SHARE=$PREFIX/share/touchveil-firefox
if [ "${1:-}" = --uninstall ]; then
    rm -f "$PREFIX/bin/touchveil-window" "$PREFIX/bin/touchveil-firefox" "$SHARE/user.js" "$SHARE/userChrome.css" "$SHARE/userContent.css"
    exit
fi
cargo build --release --locked
install -Dm755 target/release/touchveil-window firefox/touchveil-firefox -t "$PREFIX/bin"
install -Dm644 firefox/user.js firefox/userChrome.css firefox/userContent.css -t "$SHARE"
echo "Installed. First: touchveil-firefox --setup, then: touchveil-firefox"
