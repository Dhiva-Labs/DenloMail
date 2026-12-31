#!/bin/bash
# Makes the source packages that Launchpad builds for the PPA, in dist/ppa:
#   packaging/linux/source.sh noble resolute          # not signed, for a test
#   KEY=<GPG key> packaging/linux/source.sh noble     # signed, for the upload
# Launchpad builds without a network, so every crate goes along.
set -e
cd "$(dirname "$0")/../.."
[ $# -gt 0 ] || { echo "Which Ubuntu versions? For example: noble resolute" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=$PWD/dist/ppa folder=denlo-mail-$version
rm -rf "$out"
mkdir -p "$out/$folder"
git archive HEAD -- . ':!design' ':!store' ':!docs/pictures' | tar -x -C "$out/$folder"
python3 packaging/linux/vendor.py "$out/$folder"
python3 packaging/licences.py
cp dist/LICENCES.txt "$out/$folder"
cd "$out"
mv "$folder/debian" debian
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(git log -1 --format=%ct)" -c "$folder" | xz -T3 -6 > "denlo-mail_$version.orig.tar.xz"
# The code itself has to be uploaded only once.
code=-sa
if [ -n "$KEY" ]; then sign=(-k"$KEY"); else sign=(-us -uc); fi
for series in "$@"; do
    rm -rf "$folder/debian"
    cp -r debian "$folder/debian"
    sed -i "1s/.*/denlo-mail ($version-1~${series}1) $series; urgency=medium/" "$folder/debian/changelog"
    (cd "$folder" && debuild --no-lintian -S -d $code "${sign[@]}")
    code=-sd
done
rm -rf "$folder" debian
ls -l "$out"
