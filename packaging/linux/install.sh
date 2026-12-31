#!/bin/bash
# Installs the programs in dist/linux for this user only, with a menu entry.
# "install.sh remove" takes them away again and leaves the mail where it is.
set -e
cd "$(dirname "$0")/../.."
bin=~/.local/bin share=${XDG_DATA_HOME:-~/.local/share}
entry=$share/applications/denlomail.desktop icon=$share/icons/hicolor/256x256/apps/denlomail.png
if [ "$1" = remove ]; then
    rm -f "$bin"/{denlo-mail,denlo-mail-cli,denlo-mail-bridge} "$entry" "$icon"
else
    install -Dm755 -t "$bin" dist/linux/{denlo-mail,denlo-mail-cli,denlo-mail-bridge}
    install -Dm644 packaging/linux/denlomail.png "$icon"
    mkdir -p "$share/applications"
    # The menu doesn't always know ~/.local/bin, so it gets the whole path.
    sed "s|^Exec=.*|Exec=\"$bin/denlo-mail\"|" packaging/linux/denlomail.desktop > "$entry"
fi
update-desktop-database "$share/applications" 2> /dev/null || true
gtk-update-icon-cache -qtf "$share/icons/hicolor" 2> /dev/null || true
