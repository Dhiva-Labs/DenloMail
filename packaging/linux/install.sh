#!/bin/bash
# Installs the programs in dist/linux for this user only, with a menu entry.
# "install.sh remove" takes them away again and leaves the mail where it is.
set -e
cd "$(dirname "$0")/../.."
bin=~/.local/bin share=${XDG_DATA_HOME:-~/.local/share}
entry=$share/applications/lightmail.desktop icon=$share/icons/hicolor/256x256/apps/lightmail.png
if [ "$1" = remove ]; then
    rm -f "$bin"/{light-mail,lightmail,lightmail-bridge} "$entry" "$icon"
else
    install -Dm755 -t "$bin" dist/linux/{light-mail,lightmail,lightmail-bridge}
    install -Dm644 packaging/linux/lightmail.png "$icon"
    mkdir -p "$share/applications"
    # The menu doesn't always know ~/.local/bin, so it gets the whole path.
    sed "s|^Exec=.*|Exec=\"$bin/light-mail\"|" packaging/linux/lightmail.desktop > "$entry"
fi
update-desktop-database "$share/applications" 2> /dev/null || true
gtk-update-icon-cache -qtf "$share/icons/hicolor" 2> /dev/null || true
