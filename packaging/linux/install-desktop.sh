#!/bin/sh
set -eu

folder=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
data_home=${XDG_DATA_HOME:-"$HOME/.local/share"}
applications=$data_home/applications
mime=$data_home/mime
icons=$data_home/icons/hicolor/256x256/apps

if [ ! -x "$folder/ml-studio" ]; then
    printf '%s\n' 'Extract the Linux archive before running this script.' >&2
    exit 1
fi
if ! command -v update-mime-database >/dev/null || ! command -v xdg-mime >/dev/null; then
    printf '%s\n' 'Install shared-mime-info and xdg-utils to register ML Studio with your desktop.' >&2
    exit 1
fi

mkdir -p "$applications" "$mime/packages" "$icons"
cp "$folder/ml-studio.xml" "$mime/packages/ml-studio.xml"
cp "$folder/ml-studio.png" "$icons/ml-studio.png"
# Keep the executable path in a positional argument so the desktop launcher
# can validate /bin/sh before expanding a literal percent in the app path.
desktop_argument() {
    printf '%s' "$1" | sed 's/\\/\\\\\\\\/g; s/["`$]/\\\\&/g; s/%/%%/g'
}
command=$(desktop_argument 'exec "$0" "$@"')
executable=$(desktop_argument "$folder/ml-studio")
launcher=$(mktemp "$applications/.ml-studio.XXXXXX")
trap 'rm -f -- "$launcher"' EXIT
{
    sed '/^Exec=/d' "$folder/ml-studio.desktop"
    printf 'Exec=/bin/sh -c "%s" "%s" %%f\n' "$command" "$executable"
} > "$launcher"
chmod 644 "$launcher"
mv -f -- "$launcher" "$applications/ml-studio.desktop"

update-mime-database "$mime"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$applications"
fi
if [ -z "$(xdg-mime query default application/x-mlstudio-project)" ]; then
    xdg-mime default ml-studio.desktop application/x-mlstudio-project
fi
printf '%s\n' 'ML Studio is registered for this account. Run this script again if you move the extracted folder.'
