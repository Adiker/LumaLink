#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Run as an unprivileged Arch user with the two release assets in a fresh directory.
set -euo pipefail
version=$1
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
dir=$(realpath "$2")
archive=lumalink-$version-1-x86_64.pkg.tar.zst
(
    cd "$dir"
    digest=$(awk -v file="$archive" '$2 == file {print $1}' SHA256SUMS)
    [[ $digest =~ ^[0-9a-f]{64}$ ]]
    printf '%s  %s\n' "$digest" "$archive" | sha256sum -c -
    bsdtar -xOf "$archive" .PKGINFO > upstream.info
    grep -Fx 'pkgname = lumalink' upstream.info
    grep -Fx "pkgver = $version-1" upstream.info
    grep -Fx 'arch = x86_64' upstream.info
)
bash packaging/aur.sh "$dir/$archive" "$dir"
cd "$dir"
# Repackaging only needs base-devel. Runtime dependencies are declared in PKGBUILD.
makepkg --nodeps --noconfirm
bsdtar -xOf "lumalink-bin-$version-1-x86_64.pkg.tar.zst" usr/bin/lumalink |
    cmp - <(bsdtar -xOf "$archive" usr/bin/lumalink)
