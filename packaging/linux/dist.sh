#!/bin/sh
# Crea dist/*.tar.gz y dist/*.AppImage a partir de target/release. APPIMAGETOOL apunta a appimagetool.
set -eu
cd "$(dirname "$0")/../.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
N="ender-launcher-$V-linux-x86_64"
D="target/dist/$N"
rm -rf target/dist && mkdir -p "$D" dist
install -Dm755 "${BIN:-target/release/ender-launcher}" "$D/bin/ender-launcher"
install -Dm644 packaging/linux/ender-launcher.desktop -t "$D/share/applications"
install -Dm644 packaging/linux/ender-launcher.xml -t "$D/share/mime/packages"
for s in 16 32 48 64 128 256 512; do
  install -Dm644 "packaging/icons/$s.png" "$D/share/icons/hicolor/${s}x$s/apps/ender-launcher.png"
done
install -m755 packaging/linux/install.sh "$D/install.sh"
install -m644 README.md "$D/README.md"
tar -C target/dist --owner=0 --group=0 -czf "dist/$N.tar.gz" "$N"
echo "dist/$N.tar.gz"
if [ -n "${APPIMAGETOOL:-}" ]; then
  A=target/dist/AppDir
  mkdir -p "$A/usr" && cp -r "$D/bin" "$D/share" "$A/usr/"
  cp packaging/linux/ender-launcher.desktop "$A/"
  cp packaging/icons/256.png "$A/ender-launcher.png"
  ln -s ender-launcher.png "$A/.DirIcon"
  ln -s usr/bin/ender-launcher "$A/AppRun"
  ARCH=x86_64 "$APPIMAGETOOL" --no-appstream "$A" "dist/$N.AppImage"
fi
