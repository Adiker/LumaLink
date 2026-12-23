FROM archlinux:base-devel
RUN pacman -Syu --noconfirm --needed rust python python-xlib dbus fontconfig libxkbcommon-x11 libxcursor libxi libxrandr wayland ttf-dejavu xorg-server-xvfb xorg-xauth xdotool desktop-file-utils bluez && useradd -m builder
