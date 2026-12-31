#!/bin/bash
# Builds the Windows programs on Linux. Needs the MinGW-w64 compiler: the Ubuntu
# packages gcc-mingw-w64-x86-64-posix and g++-mingw-w64-x86-64-posix, installed
# or unpacked somewhere on PATH.
set -e
cd "$(dirname "$0")/../.."
. packaging/paths.sh
gcc=$(command -v x86_64-w64-mingw32-gcc-posix || command -v x86_64-w64-mingw32-gcc)
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$gcc CC_x86_64_pc_windows_gnu=$gcc CXX_x86_64_pc_windows_gnu=${gcc/gcc/g++}
export AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar AWS_LC_SYS_PREBUILT_NASM=1
cargo build --release --target x86_64-pc-windows-gnu -p denlomail-app -p denlomail -p denlomail-bridge "$@"
# Nothing but Windows itself may be needed to run them.
for program in denlo-mail denlo-mail-cli denlo-mail-bridge; do
    needs=$(x86_64-w64-mingw32-objdump -p "target/x86_64-pc-windows-gnu/release/$program.exe" | sed -n 's/.*DLL Name: //p')
    if grep -i 'libgcc\|libstdc\|winpthread' <<<"$needs"; then
        echo "$program.exe needs a file Windows doesn't have" >&2
        exit 1
    fi
done
no_paths target/x86_64-pc-windows-gnu/release/{denlo-mail,denlo-mail-cli,denlo-mail-bridge}.exe
