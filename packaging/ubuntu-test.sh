#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
channel=$1
out=$(realpath "$2")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for kind in rc release;do
    version=$(python3 packaging/fixture.py "$kind")
    if [[ $channel == deb ]];then
        bash packaging/deb.sh
        mv "../lumalink_${version/-/\~}_amd64.deb" "$tmp/"
        rm -r debian
    else
        bash packaging/appimage.sh "$tmp"
    fi
done
if [[ $channel == deb ]];then
    xvfb-run -a bash packaging/test-linux.sh deb "$tmp"/*~rc.1_amd64.deb "$tmp/lumalink_${version}_amd64.deb"
    cp "$tmp/lumalink_${version}_amd64.deb" "$out/"
else
    xvfb-run -a bash packaging/test-linux.sh appimage "$tmp"/*-rc.1-x86_64.AppImage "$tmp/LumaLink-$version-x86_64.AppImage"
    cp "$tmp/LumaLink-$version-x86_64.AppImage" "$out/"
    bash packaging/runtime-sources.sh "$out"
fi
python3 packaging/components.py "$channel" "$tmp/info"
cp "$tmp/info/COMPONENTS.tsv" "$out/"
cp "$tmp/info/ASSETS.tsv" "$out/"
