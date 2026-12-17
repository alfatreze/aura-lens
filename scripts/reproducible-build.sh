# Source from either macOS packaging script before invoking Cargo.
# Map file!()/panic location strings in dependencies as well as Lens sources.
if [[ -n ${CARGO_ENCODED_RUSTFLAGS:-} || -n ${RUSTFLAGS:-} ]]; then
  echo 'Build in a clean shell without custom Rust compiler flags.' >&2
  exit 1
fi
[[ -n ${HOME:-} && "$HOME" != / ]] || exit 1
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/developer"$'\x1f'"--remap-path-prefix=$PWD=/aura-lens"
