#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Run only inside disposable test systems with a private Xvfb server.
set -euo pipefail
channel=$1
elevate=""
if [[ $EUID -ne 0 ]];then elevate=sudo;fi
shift
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config SLINT_SCALE_FACTOR=1
mkdir -p "$XDG_CONFIG_HOME/lumalink" "$tmp/bin"
config=$XDG_CONFIG_HOME/lumalink/config.json
cp packaging/test-config.json "$config"
app=/usr/bin/lumalink
licenses=/usr/share/licenses/lumalink
if [[ $channel == appimage ]]; then
    app=$tmp/bin/LumaLink.AppImage
    licenses=$tmp/squashfs-root/usr/share/licenses/lumalink
    export APPIMAGE_EXTRACT_AND_RUN=1
fi
[[ ! -e $app ]]
for artifact in "$@"; do
    case $channel in
        aur) pacman -U --noconfirm "$artifact" ;;
        deb) $elevate env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$(realpath "$artifact")" ;;
        appimage)
            install -m755 "$artifact" "$app.next"
            mv -f "$app.next" "$app"
            (cd "$tmp"; rm -rf squashfs-root; env -u APPIMAGE_EXTRACT_AND_RUN "$app" --appimage-extract >/dev/null)
            ;;
        *) exit 1 ;;
    esac
    cmp packaging/test-config.json "$config"
    for file in COPYING LICENSES/LED_UNION-MIT.txt THIRD_PARTY_NOTICES.md COMPONENTS.tsv DEPENDENCIES.txt;do
        test -s "$licenses/$file"
    done
    version=$(awk -F '\t' 'NR==2 {print $2}' "$licenses/COMPONENTS.tsv")
    [[ $("$app" --version) == "LumaLink $version" ]]
    [[ -z ${previous:-} || $previous == "$version-rc.1" ]]
    previous=$version
    if [[ $channel != appimage ]];then
        desktop-file-validate /usr/share/applications/lumalink.desktop
        test -s /usr/share/icons/hicolor/scalable/apps/lumalink.svg
    fi
    "$app" &
    pid=$!
    win=$(timeout 25 xdotool search --onlyvisible --sync --name LumaLink | head -1)
    kill -0 "$pid"
    xdotool windowfocus "$win"
    xdotool getwindowgeometry "$win"
    # Xvfb has no window manager. Use the application's own Close button.
    sleep .5
    xdotool mousemove --window "$win" 1130 752 click 1
    for _ in {1..50};do kill -0 "$pid" 2>/dev/null || break; sleep .1;done
    if kill -0 "$pid" 2>/dev/null;then kill "$pid";exit 1;fi
    wait "$pid"
    cmp packaging/test-config.json "$config"
    echo "Verified $channel $version"
done
test "$#" = 2
case $channel in
    aur) pacman -R --noconfirm lumalink ;;
    deb) $elevate dpkg -r lumalink ;;
    appimage) rm "$app"; rm -rf "$tmp/squashfs-root" ;;
esac
[[ ! -e $app && ! -e $licenses/COPYING ]]
cmp packaging/test-config.json "$config"
echo "Verified uninstall and retained settings for $channel"
