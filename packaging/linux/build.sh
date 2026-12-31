#!/bin/bash
# Builds the Linux programs and puts them in dist/linux.
set -e
cd "$(dirname "$0")/../.."
. packaging/paths.sh
cargo build --release --locked -p lightmail-app -p lightmail -p lightmail-bridge "$@"
no_paths target/release/{light-mail,lightmail,lightmail-bridge}
install -Dm755 -t dist/linux target/release/{light-mail,lightmail,lightmail-bridge}
