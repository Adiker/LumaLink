#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
source_file=$(realpath "$1")
test -s "$source_file"
dest=$2
case ${source_file##*/} in
    lumalink-*.tar.gz)
        template=packaging/PKGBUILD.in
        version=${source_file##*/lumalink-}
        version=${version%.tar.gz}
        [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.1)?$ ]]
        ;;
    lumalink-*-1-x86_64.pkg.tar.zst)
        template=packaging/PKGBUILD-bin.in
        version=${source_file##*/lumalink-}
        version=${version%-1-x86_64.pkg.tar.zst}
        [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
        ;;
    *) exit 1 ;;
esac
mkdir -p "$dest"
sed -e "s/@VERSION@/${version/-rc.1/rc1}/g" -e "s/@UPSTREAM@/$version/g" \
    -e "s/@SHA256@/$(sha256sum "$source_file" | cut -d' ' -f1)/g" \
    "$template" >"$dest/PKGBUILD"
(cd "$dest"; makepkg --printsrcinfo >.SRCINFO)
