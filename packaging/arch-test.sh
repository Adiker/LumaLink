#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
archive=$(realpath "$1")
out=$(realpath "$2")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chown builder "$work"
cp "$archive" "$work/"
cd "$work"
file=$(basename "$archive")
folder=${file%.tar.gz}
tar xzf "$file" "$folder/packaging"
cp -r "$folder/packaging" .
cp "$folder/packaging/PKGBUILD-git" PKGBUILD
runuser -u builder -- makepkg --printsrcinfo >git.SRCINFO
grep -q "^pkgname = lumalink-git$" git.SRCINFO
rm -r "$folder"
runuser -u builder -- env CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" CARGO_TARGET_DIR="$work/build" bash -ec '
    folder=$1
    tar xzf "$folder.tar.gz"
    (cd "$folder"; python packaging/fixture.py rc)
    mv "$folder" "$folder-rc.1"
    tar czf "$folder-rc.1.tar.gz" "$folder-rc.1"
    for variant in "$folder-rc.1" "$folder"; do
        bash packaging/aur.sh "$variant.tar.gz" "$variant-recipe"
        cp "$variant.tar.gz" "$variant-recipe/"
        (cd "$variant-recipe"; makepkg --clean --noconfirm)
    done
    binary=$(realpath "$folder-recipe"/lumalink-[0-9]*.pkg.tar.zst)
    bash packaging/aur.sh "$binary" bin-recipe
    cp "$binary" bin-recipe/
    (cd bin-recipe; makepkg --clean --noconfirm)
    mkdir original repacked
    bsdtar -xf "$binary" -C original usr
    bsdtar -xf bin-recipe/lumalink-bin-*.pkg.tar.zst -C repacked usr
    diff -r original repacked
' bash "$folder"
xvfb-run -a bash packaging/test-linux.sh aur "$folder-rc.1-recipe"/lumalink-[0-9]*.pkg.tar.zst "$folder-recipe"/lumalink-[0-9]*.pkg.tar.zst
cp "$folder-recipe"/{PKGBUILD,.SRCINFO,lumalink-[0-9]*.pkg.tar.zst} "$out/"
bsdtar -xOf "$out"/lumalink-[0-9]*.pkg.tar.zst usr/share/licenses/lumalink/COMPONENTS.tsv >"$out/COMPONENTS.tsv"
bsdtar -xOf "$out"/lumalink-[0-9]*.pkg.tar.zst usr/share/licenses/lumalink/ASSETS.tsv >"$out/ASSETS.tsv"
