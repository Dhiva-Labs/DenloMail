#!/bin/bash
# Builds the Android app and puts it in dist/android. It is signed with the test
# key in ~/.android/debug.keystore, so it installs over an earlier one.
# Needs the Android SDK with NDK 28, a JDK 17 and cargo-ndk.
# -Pabis=arm64-v8a builds for one kind of processor only.
set -e
cd "$(dirname "$0")/../../android"
. ../packaging/paths.sh
./gradlew --console=plain assembleRelease "$@"
apk=app/build/outputs/apk/release/app-release.apk
# The library is packed as it is, so its paths can be read in the package.
unzip -p "$apk" 'lib/*' > "${TMPDIR:-/tmp}/denlo-mail-lib"
no_paths "${TMPDIR:-/tmp}/denlo-mail-lib"
rm "${TMPDIR:-/tmp}/denlo-mail-lib"
case " $* " in
    *" -Psample "*) name=light-mail-sample.apk ;;
    *) name=light-mail.apk ;;
esac
install -Dm644 "$apk" "../dist/android/$name"
ls -l "../dist/android/$name"
