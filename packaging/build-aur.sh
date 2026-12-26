#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Run as an unprivileged Arch user. Inputs are read-only release assets.
set -euo pipefail
version=$1
archive=$2
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
case "$archive" in
    "lumalink-$version.tar.gz") package=lumalink ;;
    "lumalink-$version-1-x86_64.pkg.tar.zst") package=lumalink-bin ;;
    *) exit 1 ;;
esac
digest=$(awk -v file="$archive" '$2 == file {print $1}' assets/SHA256SUMS)
[[ $digest =~ ^[0-9a-f]{64}$ ]]
printf '%s  assets/%s\n' "$digest" "$archive" | sha256sum -c -

check_package() {
    bsdtar -xOf "$1" .PKGINFO > "$HOME/package.info"
    grep -Fx "pkgname = $2" "$HOME/package.info"
    grep -Fx "pkgver = $version-1" "$HOME/package.info"
    grep -Fx 'arch = x86_64' "$HOME/package.info"
}

if [[ $package == lumalink-bin ]]; then
    check_package "assets/$archive" lumalink
fi
mkdir "$HOME/build"
cp "$HOME/recipe/PKGBUILD" "assets/$archive" "$HOME/build/"
cd "$HOME/build"
if [[ $package == lumalink ]]; then
    makepkg --noconfirm
else
    # Repackaging only needs base-devel.
    makepkg --nodeps --noconfirm
fi
result=$package-$version-1-x86_64.pkg.tar.zst
check_package "$result" "$package"
bsdtar -xOf "$result" usr/bin/lumalink > executable
test -s executable
if [[ $package == lumalink-bin ]]; then
    bsdtar -xOf "$archive" usr/bin/lumalink | cmp - executable
else
    bsdtar -xOf "$result" usr/share/licenses/lumalink/REVISION |
        cmp - <(bsdtar -xOf "$archive" "lumalink-$version/REVISION")
fi
