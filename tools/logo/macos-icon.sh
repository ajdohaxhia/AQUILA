#!/bin/sh
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

# Generate the app bundle icon with macOS's built-in tools.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
assets="$root/crates/os-app/assets"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The stable icon and the nightly builds' one, both drawn by tools/logo/aquila.py.
for channel in "" -nightly; do
    iconset="$work/lemonstudio$channel.iconset"
    mkdir "$iconset"
    for points in 16 32 128 256 512; do
        # The small sizes have a drawing of their own: a thinner rim, a larger mark.
        source="$assets/logo/macos-icon$channel.png"
        [ "$points" -gt 32 ] || source="$assets/logo/macos-icon$channel-small.png"
        sips -z "$points" "$points" "$source" --out "$iconset/icon_${points}x${points}.png" >/dev/null
        pixels=$((points * 2))
        sips -z "$pixels" "$pixels" "$source" --out "$iconset/icon_${points}x${points}@2x.png" >/dev/null
    done
    iconutil -c icns -o "$assets/lemonstudio$channel.icns" "$iconset"
    echo "$assets/lemonstudio$channel.icns"
done
