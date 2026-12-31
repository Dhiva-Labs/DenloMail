#!/bin/bash
# Builds the Android app into dist/android: a package to install by hand, and the
# bundle for Google Play. Signed with the key that android/keystore.properties
# names, or with the test key when there is no such file.
# Needs the Android SDK with NDK 28, a JDK 17 and cargo-ndk.
# -Pabis=arm64-v8a builds for one kind of processor only.
set -e
cd "$(dirname "$0")/../../android"
. ../packaging/paths.sh
./gradlew --console=plain assembleRelease bundleRelease "$@"
out=app/build/outputs name=denlo-mail
case " $* " in *" -Psample "*) name=denlo-mail-sample ;; esac
library=${TMPDIR:-/tmp}/denlo-mail-library
unzip -p $out/apk/release/app-release.apk 'lib/*' > "$library"
no_paths "$library"
rm "$library"
install -Dm644 $out/apk/release/app-release.apk ../dist/android/$name.apk
install -Dm644 $out/bundle/release/app-release.aab ../dist/android/$name.aab
ls -l ../dist/android
