#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
dest=$(realpath -m "$1")
mkdir -p "$dest"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
tools=${APPIMAGE_TOOLS_DIR:-$temp}
if [[ -z ${APPIMAGE_TOOLS_DIR:-} ]]; then
    bash packaging/appimage-tools.sh "$tools"
fi
cargo build --frozen --release
dir=$temp/LumaLink.AppDir
bash packaging/install.sh appimage "$dir"
cp packaging/lumalink.desktop "$dir/"
rsvg-convert -w 256 -h 256 packaging/lumalink.svg -o "$dir/lumalink.png"
ln -s usr/bin/lumalink "$dir/AppRun"
ln -s lumalink.png "$dir/.DirIcon"
version=$("$dir/AppRun" --version | cut -d' ' -f2)
ARCH=x86_64 "$tools/appimagetool" --appimage-extract-and-run --runtime-file "$tools/type2-runtime" \
    --mksquashfs-opt=-processors --mksquashfs-opt=2 "$dir" "$dest/LumaLink-$version-x86_64.AppImage"
