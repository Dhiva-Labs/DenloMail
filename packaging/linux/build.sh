#!/bin/bash
# Builds the Linux programs and puts them in dist/linux.
set -e
cd "$(dirname "$0")/../.."
. packaging/paths.sh
cargo build --release --locked -p denlomail-app -p denlomail -p denlomail-bridge "$@"
no_paths target/release/{denlo-mail,denlo-mail-cli,denlo-mail-bridge}
install -Dm755 -t dist/linux target/release/{denlo-mail,denlo-mail-cli,denlo-mail-bridge}
