#!/bin/bash
# Builds the Android app and puts it in dist/android. It is signed with the test
# key in ~/.android/debug.keystore, so it installs over an earlier one.
# Needs the Android SDK with NDK 28, a JDK 17 and cargo-ndk.
# -Pabis=arm64-v8a builds for one kind of processor only.
set -e
cd "$(dirname "$0")/../../android"
./gradlew --console=plain assembleRelease "$@"
apk=app/build/outputs/apk/release/app-release.apk
case " $* " in
    *" -Psample "*) name=light-mail-sample.apk ;;
    *) name=light-mail.apk ;;
esac
install -Dm644 "$apk" "../dist/android/$name"
ls -l "../dist/android/$name"
