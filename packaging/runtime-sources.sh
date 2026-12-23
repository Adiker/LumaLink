#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Retain pristine inputs together with the runtime's patch and build scripts.
set -euo pipefail
out=$1
mkdir -p "$out"
fetch() {
    curl -fsSL --retry 3 "$1" -o "$out/$2"
    echo "$3  $out/$2" | sha256sum -c
}
fetch https://codeload.github.com/AppImage/type2-runtime/tar.gz/fedfad51acc2860b2916a1eef32ba4a500ff31ef \
    type2-runtime-fedfad51.tar.gz e27ea3c837e9c660e1a9a2993b673ae93bbb53077330efba8654031e302d4e8e
fetch https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz \
    fuse-3.15.0.tar.xz 70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0
fetch https://codeload.github.com/vasi/squashfuse/tar.gz/0.5.2 \
    squashfuse-0.5.2.tar.gz db0238c5981dabbd80ee09ae15387f390091668ca060a7bc38047912491443d3
