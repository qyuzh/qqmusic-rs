#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PACKAGE="qqmusic-rs"
VERSION="$(awk -F '"' '/^version = / { print $2; exit }' Cargo.toml)"
ARCH="$(dpkg --print-architecture)"
MAINTAINER="${DEB_MAINTAINER:-qyuzh <qyuzh@localhost>}"
OUTPUT_DIR="${DEB_OUTPUT_DIR:-$ROOT_DIR/dist}"
DEB_PATH="$OUTPUT_DIR/${PACKAGE}_${VERSION}_${ARCH}.deb"

for required in dpkg-deb dpkg-shlibdeps desktop-file-validate gzip install; do
    if ! command -v "$required" >/dev/null 2>&1; then
        echo "error: required command not found: $required" >&2
        exit 1
    fi
done

echo "==> Building release binary"
cargo build --release --locked

BINARY="$ROOT_DIR/target/release/$PACKAGE"
if [[ ! -x "$BINARY" ]]; then
    echo "error: release binary not found at $BINARY" >&2
    exit 1
fi

desktop-file-validate packaging/qqmusic-rs.desktop
desktop-file-validate packaging/qqmusic-rs-autostart.desktop

STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/qqmusic-rs-deb.XXXXXX")"
trap 'rm -rf "$STAGE_DIR"' EXIT
PKG_ROOT="$STAGE_DIR/${PACKAGE}_${VERSION}_${ARCH}"

echo "==> Staging package files"
install -Dm755 "$BINARY" "$PKG_ROOT/usr/bin/$PACKAGE"
install -Dm644 packaging/qqmusic-rs.desktop "$PKG_ROOT/usr/share/applications/$PACKAGE.desktop"
install -Dm644 packaging/qqmusic-rs.metainfo.xml "$PKG_ROOT/usr/share/metainfo/$PACKAGE.metainfo.xml"
install -Dm644 packaging/copyright "$PKG_ROOT/usr/share/doc/$PACKAGE/copyright"
install -Dm644 README.md "$PKG_ROOT/usr/share/doc/$PACKAGE/README.md"
install -Dm644 packaging/qqmusic-rs-autostart.desktop \
    "$PKG_ROOT/usr/share/doc/$PACKAGE/examples/qqmusic-rs-autostart.desktop"
mkdir -p "$PKG_ROOT/usr/share/doc/$PACKAGE"
gzip -9n -c packaging/changelog > "$PKG_ROOT/usr/share/doc/$PACKAGE/changelog.Debian.gz"
chmod 0644 "$PKG_ROOT/usr/share/doc/$PACKAGE/changelog.Debian.gz"

install -Dm644 assets/icons/qqmusic-rs.svg \
    "$PKG_ROOT/usr/share/icons/hicolor/scalable/apps/$PACKAGE.svg"
for size in 16 24 32 48 64 128 256 512 1024; do
    source_png="assets/icons/png/${PACKAGE}-${size}.png"
    if [[ ! -f "$source_png" ]]; then
        echo "error: missing icon $source_png" >&2
        exit 1
    fi
    install -Dm644 "$source_png" \
        "$PKG_ROOT/usr/share/icons/hicolor/${size}x${size}/apps/$PACKAGE.png"
done

echo "==> Calculating shared-library dependencies"
SHLIB_DIR="$STAGE_DIR/shlibdeps"
mkdir -p "$SHLIB_DIR/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$PACKAGE" "$PACKAGE" \
    > "$SHLIB_DIR/debian/control"
SHLIBS_DEPS="$(cd "$SHLIB_DIR" && dpkg-shlibdeps -O "$BINARY" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')"
if [[ -z "$SHLIBS_DEPS" ]]; then
    echo "error: dpkg-shlibdeps did not produce dependencies" >&2
    exit 1
fi

INSTALLED_SIZE="$(du -sk "$PKG_ROOT" | awk '{ print $1 }')"
mkdir -p "$PKG_ROOT/DEBIAN"

cat > "$PKG_ROOT/DEBIAN/control" <<CONTROL
Package: $PACKAGE
Version: $VERSION
Section: sound
Priority: optional
Architecture: $ARCH
Maintainer: $MAINTAINER
Installed-Size: $INSTALLED_SIZE
Depends: $SHLIBS_DEPS, ca-certificates, libvulkan1 | libegl1
Recommends: fonts-noto-cjk | fonts-wqy-microhei, xdg-desktop-portal, gnome-shell-ubuntu-extensions | gnome-shell-extension-appindicator
Description: QQ Music desktop client built with Rust and GPUI
 QQ Music RS is a desktop music client prototype with search, playlists,
 lyrics, audio playback, volume control, and WeChat QR login with persistent
 session storage.
CONTROL

cat > "$PKG_ROOT/DEBIAN/postinst" <<'SCRIPT'
#!/bin/sh
set -e
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
fi
exit 0
SCRIPT
cat > "$PKG_ROOT/DEBIAN/postrm" <<'SCRIPT'
#!/bin/sh
set -e
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
fi
exit 0
SCRIPT
chmod 0755 "$PKG_ROOT/DEBIAN/postinst" "$PKG_ROOT/DEBIAN/postrm"
chmod 0644 "$PKG_ROOT/DEBIAN/control"

mkdir -p "$OUTPUT_DIR"
echo "==> Building $DEB_PATH"
dpkg-deb --root-owner-group --build "$PKG_ROOT" "$DEB_PATH" >/dev/null

echo "==> Package metadata"
dpkg-deb --info "$DEB_PATH"
echo
echo "==> Package contents"
dpkg-deb --contents "$DEB_PATH"
echo
echo "Built: $DEB_PATH"
