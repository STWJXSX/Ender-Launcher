#!/bin/sh
# Instala para tu usuario, sin root. PREFIX=/usr/local ./install.sh para todo el equipo.
set -eu
P="${PREFIX:-$HOME/.local}"
cd "$(dirname "$0")"
install -Dm755 bin/ender-launcher "$P/bin/ender-launcher"
(cd share && find . -type f) | while read -r f; do install -Dm644 "share/$f" "$P/share/$f"; done
# Ruta completa: el menú puede no tener esta carpeta en su PATH.
sed -i "s|^Exec=ender-launcher|Exec=\"$P/bin/ender-launcher\"|" "$P/share/applications/ender-launcher.desktop"
update-desktop-database "$P/share/applications" 2>/dev/null || true
update-mime-database "$P/share/mime" 2>/dev/null || true
echo "Instalado en $P/bin/ender-launcher"
