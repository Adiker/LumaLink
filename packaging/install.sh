#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
channel=$1
root=$2/usr
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/lumalink" "$root/bin/lumalink"
install -Dm644 packaging/lumalink.desktop "$root/share/applications/lumalink.desktop"
install -Dm644 packaging/lumalink.svg "$root/share/icons/hicolor/scalable/apps/lumalink.svg"
python3 packaging/components.py "$channel" "$root/share/licenses/lumalink"
