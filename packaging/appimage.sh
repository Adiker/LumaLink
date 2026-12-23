#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
dest=$(realpath -m "$1")
mkdir -p "$dest"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
fetch() {
    curl -fsSL --retry 3 -H 'Accept: application/octet-stream' \
        "https://api.github.com/repos/AppImage/$1/releases/assets/$2" -o "$temp/$1"
    echo "$3  $temp/$1" | sha256sum -c
}
fetch appimagetool 715388534 e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03
fetch type2-runtime 657374641 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
chmod +x "$temp/appimagetool"
cargo build --frozen --release
dir=$temp/LumaLink.AppDir
bash packaging/install.sh appimage "$dir"
cp packaging/lumalink.desktop "$dir/"
rsvg-convert -w 256 -h 256 packaging/lumalink.svg -o "$dir/lumalink.png"
ln -s usr/bin/lumalink "$dir/AppRun"
ln -s lumalink.png "$dir/.DirIcon"
version=$("$dir/AppRun" --version | cut -d' ' -f2)
ARCH=x86_64 "$temp/appimagetool" --appimage-extract-and-run --runtime-file "$temp/type2-runtime" \
    --mksquashfs-opt=-processors --mksquashfs-opt=2 "$dir" "$dest/LumaLink-$version-x86_64.AppImage"
