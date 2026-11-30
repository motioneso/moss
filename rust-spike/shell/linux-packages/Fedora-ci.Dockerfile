# Disposable CI test machine only; no tool or runtime installation on the dev box.
FROM fedora:45
RUN dnf install -y systemd dbus-daemon dbus-tools dbus-x11 python3 shadow-utils util-linux \
    xorg-x11-server-Xvfb xdotool ImageMagick polkit firewalld gnome-keyring \
    && dnf clean all
CMD ["/sbin/init"]
