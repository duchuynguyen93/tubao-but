# Sourced by the package scripts, from the repository root.

# The app's version. The workspace version in ./Cargo.toml is the vendored engine's.
ver=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/tubao-but-app/Cargo.toml | head -1)
[ -n "$ver" ] || { echo "no version in crates/tubao-but-app/Cargo.toml" >&2; exit 1; }
target=${CARGO_TARGET_DIR:-target}

# Panic messages and C __FILE__ strings carry the paths the program was built from, which would
# publish the builder's home folder. Changing these flags rebuilds everything.
build_release() {
  local root
  root=$(pwd)
  RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build/home --remap-path-prefix=$root=/build/src" \
    CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build/home -ffile-prefix-map=$root=/build/src" \
    CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$HOME=/build/home -ffile-prefix-map=$root=/build/src" \
    cargo build --release --locked -p tubao-but-app -p tubao-but-mcp
}

# Refuse to package a program that still names the home folder or this checkout.
check_no_private_paths() {
  local file
  for file in "$@"; do
    if LC_ALL=C grep -a -q -F -e "$HOME/" -e "$(pwd)/" "$file"; then
      echo "$file names a private path; build it without --skip-build" >&2
      exit 1
    fi
  done
}
