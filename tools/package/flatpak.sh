#!/usr/bin/env bash
# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

# Packs a release build of AQUILA as a Flatpak in one file (the release workflow's other Linux download), the twin of
# appimage.sh: the same program, desktop entry, icon, documents and plug-in packs.
#
#   tools/package/flatpak.sh <lemonstudio program> <version> <out.flatpak>
#
# It is installed with `flatpak install --user ./AQUILA-<version>-linux-x86_64.flatpak`, which fetches the runtime from
# Flathub. Nothing is compiled here, so neither the SDK nor flatpak-builder is needed: only `flatpak`.
# Optional environment variables, as for appimage.sh:
#   FLATPAK_PLUGINS_DIR  Included plug-in packs, copied beside the program
#   FLATPAK_DOCS_DIR     Directory holding LICENSE, THIRD-PARTY-NOTICES.txt, CREDITS.md, README.md
#   FLATPAK_RUNTIME      Version of org.freedesktop.Platform (26.08: glibc newer than the 2.39 the program is built
#                        with, and looked after until the summer of 2028)
set -euo pipefail

if [ $# -ne 3 ]; then
    echo "usage: $0 <lemonstudio program> <version> <out.flatpak>" >&2
    exit 2
fi
bin=$1
version=$2
out=$3
id=com.aquila.studio
runtime=${FLATPAK_RUNTIME:-26.08}
assets=$(cd "$(dirname "$0")/../.." && pwd)/crates/os-app/assets

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build=$work/build

# The plug-ins a user installs from Flathub come in through an extension point, in the folders where AQUILA looks for
# them (`standard_dirs` in os-clap, os-vst3 and os-vst2).
plugins=org.freedesktop.LinuxAudio.Plugins
flatpak build-init "$build" "$id" org.freedesktop.Sdk org.freedesktop.Platform "$runtime" \
    --extension=$plugins=directory=extensions/Plugins \
    --extension=$plugins=version="$runtime" \
    --extension=$plugins=add-ld-path=lib \
    --extension=$plugins=merge-dirs="clap;vst3;vst" \
    --extension=$plugins=subdirectories=true \
    --extension=$plugins=no-autodownload=true

files=$build/files
install -Dm755 "$bin" "$files/bin/lemonstudio"
install -d "$files/extensions/Plugins"
if [ -n "${FLATPAK_PLUGINS_DIR:-}" ] && [ -d "$FLATPAK_PLUGINS_DIR" ]; then
    cp -R "$FLATPAK_PLUGINS_DIR" "$files/bin/Plugins"
fi
if [ -n "${FLATPAK_DOCS_DIR:-}" ] && [ -d "$FLATPAK_DOCS_DIR" ]; then
    for f in LICENSE THIRD-PARTY-NOTICES.txt CREDITS.md README.md; do
        [ ! -f "$FLATPAK_DOCS_DIR/$f" ] || install -Dm644 "$FLATPAK_DOCS_DIR/$f" "$files/share/doc/aquila/$f"
    done
fi
install -Dm644 "$assets/lemonstudio.png" "$files/share/icons/hicolor/256x256/apps/$id.png"
install -Dm644 "$assets/$id.desktop" "$files/share/applications/$id.desktop"
install -d "$files/share/metainfo"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date -u +%Y-%m-%d)/" "$assets/$id.metainfo.xml" >"$files/share/metainfo/$id.metainfo.xml"

# What it may reach, and why:
#   x11, ipc      its window, and those of plug-ins, which are X11 windows on every desktop; ipc is X11's shared memory
#   wayland       its window on a Wayland desktop
#   pulseaudio    sound on every desktop; PipeWire's own socket carries JACK and low latency
#   device=all    audio interfaces and MIDI keyboards (/dev/snd), and the graphics card
#   network       the models and engines it downloads when asked, and Check for updates
#   home, media   songs and samples are anywhere in the home folder and on other disks
flatpak build-finish "$build" --command=lemonstudio --require-version=1.12.0 \
    --share=ipc --socket=x11 --socket=wayland \
    --socket=pulseaudio --filesystem=xdg-run/pipewire-0 \
    --device=all \
    --share=network \
    --filesystem=home --filesystem=/media --filesystem=/run/media --filesystem=/mnt

flatpak build-export --no-update-summary "$work/repo" "$build" stable
flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo "$work/repo" "$out" "$id" stable
echo "$out"
