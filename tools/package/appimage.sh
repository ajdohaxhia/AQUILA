#!/usr/bin/env bash
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

# Packs a release build of Lemon Studio as an AppImage (the release workflow's Linux download):
#
#   tools/package/appimage.sh <lemonstudio program> <version> <out.AppImage> [nightly]
#
# The AppDir holds the program, its desktop entry (crates/os-app/assets/com.aquila.studio.desktop, with the version added)
# and its icon. A nightly's is named and looks its own (com.aquila.studio.nightly, as the program's app id says), so that it
# sits beside AQUILA on a desktop. No libraries go in: the program links only the C and C++ runtimes and ALSA, which every desktop
# distribution has, and loads X11, Wayland and JACK itself when they are there. It is built on an older Ubuntu than CI
# uses so that those runtimes are old enough for the distributions in use.
#
# Needs appimagetool: on the PATH, or named by APPIMAGETOOL (the workflow downloads it). The AppImage runtime it adds
# is the static one, which needs no FUSE library on the user's system.
# Optional environment variables:
#   APPIMAGE_PLUGINS_DIR  Included plug-in packs copied to usr/bin/Plugins (beside lemonstudio)
#   APPIMAGE_DOCS_DIR     Directory holding LICENSE, THIRD-PARTY-NOTICES.txt, CREDITS.md, README.md
#   APPIMAGE_ARCH         Override target architecture passed to appimagetool (defaults to uname -m)
set -euo pipefail

if [ $# -lt 3 ] || [ $# -gt 4 ]; then
    echo "usage: $0 <lemonstudio program> <version> <out.AppImage> [nightly]" >&2
    exit 2
fi
bin=$1
version=$2
out=$3
if [ "${4:-}" = nightly ]; then
    id=com.aquila.studio.nightly
    art=lemonstudio-nightly
    name="AQUILA Nightly"
else
    id=com.aquila.studio
    art=lemonstudio
    name="AQUILA"
fi
root=$(cd "$(dirname "$0")/../.." && pwd)
assets=$root/crates/os-app/assets

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
appdir=$work/AQUILA.AppDir
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"

install -m755 "$bin" "$appdir/usr/bin/lemonstudio"
if [ -n "${APPIMAGE_PLUGINS_DIR:-}" ] && [ -d "$APPIMAGE_PLUGINS_DIR" ]; then
    cp -R "$APPIMAGE_PLUGINS_DIR" "$appdir/usr/bin/Plugins"
fi
if [ -n "${APPIMAGE_DOCS_DIR:-}" ] && [ -d "$APPIMAGE_DOCS_DIR" ]; then
    mkdir -p "$appdir/usr/share/doc/aquila"
    for f in LICENSE THIRD-PARTY-NOTICES.txt CREDITS.md README.md; do
        [ ! -f "$APPIMAGE_DOCS_DIR/$f" ] || install -m644 "$APPIMAGE_DOCS_DIR/$f" "$appdir/usr/share/doc/aquila/$f"
    done
fi
install -m644 "$assets/$art.png" "$appdir/usr/share/icons/hicolor/256x256/apps/$id.png"
install -m644 "$assets/$art.png" "$appdir/$id.png"
ln -s "$id.png" "$appdir/.DirIcon"
awk -v v="$version" -v n="$name" -v i="$id" '
    /^Name=/ { print "Name=" n; next }
    /^Icon=/ { print "Icon=" i; next }
    /^StartupWMClass=/ { print "StartupWMClass=" i; next }
    { print }
    /^\[Desktop Entry\]$/ { print "X-AppImage-Version=" v }
' "$assets/com.aquila.studio.desktop" >"$appdir/$id.desktop"
cp "$appdir/$id.desktop" "$appdir/usr/share/applications/$id.desktop"

# The AppImage runtime sets APPIMAGE to the AppImage's own path, which is what AQUILA's updater replaces.
cat >"$appdir/AppRun" <<'APPRUN'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/lemonstudio" "$@"
APPRUN
chmod 755 "$appdir/AppRun"

arch=${APPIMAGE_ARCH:-$(uname -m)}
case "$arch" in arm64) arch=aarch64 ;; esac
ARCH="$arch" "${APPIMAGETOOL:-appimagetool}" --no-appstream "$appdir" "$out"
echo "$out"
