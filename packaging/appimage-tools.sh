#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
dest=$(realpath -m "$1")
mkdir -p "$dest"
fetch() {
    local endpoint="repos/AppImage/$1/releases/assets/$2"
    if [[ -n ${GH_TOKEN:-} ]]; then
        gh api -H 'Accept: application/octet-stream' "$endpoint" >"$dest/$1"
    else
        curl -fsSL --retry 3 -H 'Accept: application/octet-stream' \
            "https://api.github.com/$endpoint" -o "$dest/$1"
    fi
    echo "$3  $dest/$1" | sha256sum -c
}
fetch appimagetool 715388534 e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03
fetch type2-runtime 657374641 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
chmod +x "$dest/appimagetool"
