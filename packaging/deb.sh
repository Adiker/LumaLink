#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')
cp -r packaging/debian debian
cp COPYING debian/copyright
cat >debian/changelog <<CHANGELOG
lumalink (${version/-/\~}) unstable; urgency=medium

  * Build LumaLink from revision $(cat REVISION).

 -- LumaLink contributors <Adiker@users.noreply.github.com>  $(date -R)
CHANGELOG
DEB_BUILD_OPTIONS="noautodbgsym" dpkg-buildpackage -us -uc -b
