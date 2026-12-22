#!/bin/sh
# Builds touchveil-share-picker and installs it for the current user.
# PREFIX (default ~/.local) sets where it goes.
set -eu

cd "$(dirname "$0")"
BIN=${PREFIX:-$HOME/.local}/bin
cargo build --release --locked
install -Dm755 target/release/touchveil-share-picker "$BIN/touchveil-share-picker"
echo "Installed. To use it, add to ~/.config/hypr/xdph.conf:"
echo "    screencopy {"
echo "        custom_picker_binary = $BIN/touchveil-share-picker"
echo "    }"
echo "and run:  systemctl --user restart xdg-desktop-portal-hyprland"
echo "When Touchveil asks to show \"Share screen\", tap Always show."
