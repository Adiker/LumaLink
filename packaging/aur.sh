#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
source_file=$(realpath "$1")
dest=$2
version=$(basename "$source_file" .tar.gz)
version=${version#lumalink-}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.1)?$ ]]
mkdir -p "$dest"
sed -e "s/@VERSION@/${version/-rc.1/rc1}/g" -e "s/@UPSTREAM@/$version/g" \
    -e "s/@SHA256@/$(sha256sum "$source_file" | cut -d' ' -f1)/g" \
    packaging/PKGBUILD.in >"$dest/PKGBUILD"
(cd "$dest"; makepkg --printsrcinfo >.SRCINFO)
