# Keeps the folders of the computer that builds out of the finished programs.
# To be sourced by the build scripts.
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
paths="$HOME=home ${CARGO_HOME:-$HOME/.cargo}/registry/src=crates $root=denlo-mail"
for path in $paths; do RUSTFLAGS+=" --remap-path-prefix=$path"; done
export RUSTFLAGS

# Stops when one of the given files still names the home folder.
no_paths() {
    for file in "$@"; do
        if grep -aqF "$HOME/" "$file"; then
            echo "$file names $HOME" >&2
            exit 1
        fi
    done
}
