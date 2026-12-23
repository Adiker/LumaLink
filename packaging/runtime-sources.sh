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
fetch https://musl.libc.org/releases/musl-1.2.5.tar.gz \
    musl-1.2.5.tar.gz a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4
fetch https://codeload.github.com/madler/zlib/tar.gz/refs/tags/v1.3.2 \
    zlib-1.3.2.tar.gz b99a0b86c0ba9360ec7e78c4f1e43b1cbdf1e6936c8fa0f6835c0cd694a495a1
fetch https://codeload.github.com/microsoft/mimalloc/tar.gz/refs/tags/v2.1.7 \
    mimalloc-2.1.7.tar.gz 0eed39319f139afde8515010ff59baf24de9e47ea316a315398e8027d198202d
fetch https://codeload.github.com/facebook/zstd/tar.gz/refs/tags/v1.5.6 \
    zstd-1.5.6.tar.gz 30f35f71c1203369dc979ecde0400ffea93c27391bfd2ac5a9715d2173d92ff7
