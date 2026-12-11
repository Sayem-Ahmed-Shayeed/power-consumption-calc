#!/bin/sh
# Usage: sudo ./install.sh
set -e
[ "$(id -u)" = 0 ] && [ -n "$SUDO_USER" ] || { echo "run with: sudo ./install.sh"; exit 1; }
cd "$(dirname "$0")"
sudo -u "$SUDO_USER" sh -lc 'PATH="$HOME/.cargo/bin:$PATH" cargo build --release'
install -m 755 target/release/powercalc /usr/local/bin/powercalc
install -m 644 powercalc.service /etc/systemd/system/powercalc.service
[ -f /etc/powercalc.conf ] || echo 8.93 > /etc/powercalc.conf
systemctl daemon-reload
systemctl enable powercalc
systemctl restart powercalc
ext="$(getent passwd "$SUDO_USER" | cut -d: -f6)/.local/share/gnome-shell/extensions/powercalc@local"
sudo -u "$SUDO_USER" mkdir -p "$ext"
sudo -u "$SUDO_USER" cp extension/metadata.json extension/extension.js "$ext/"
echo "Done. Log out and back in, then run: gnome-extensions enable powercalc@local"
echo "Set your Tk/kWh rate in /etc/powercalc.conf"
