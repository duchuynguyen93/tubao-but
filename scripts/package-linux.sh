#!/usr/bin/env bash
# Builds, in dist/: tubao-but_<version>_amd64.deb.
# Needs: dpkg-deb, dpkg-shlibdeps (dpkg-dev), ImageMagick for the icon sizes.
#
# Usage: scripts/package-linux.sh [--skip-build]
set -euo pipefail
cd "$(dirname "$0")/.."

skip_build=0
for a in "$@"; do
  case "$a" in
    --skip-build) skip_build=1 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done
[ "$(uname -m)" = x86_64 ] || { echo "only amd64 is packaged" >&2; exit 1; }

# shellcheck source=scripts/package-env.sh
. scripts/package-env.sh
[ "$skip_build" = 1 ] || build_release

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

root="$work/deb"
for b in tubao-but tubao-but-mcp; do
  install -Dm755 "$target/release/$b" "$root/usr/bin/$b"
  strip --strip-unneeded "$root/usr/bin/$b"
done
# CI packages its own build, made without remapping, so only a local build is checked.
[ -n "${CI:-}" ] || check_no_private_paths "$root/usr/bin/tubao-but" "$root/usr/bin/tubao-but-mcp"

install -Dm644 packaging/tubao-but.desktop "$root/usr/share/applications/tubao-but.desktop"
if command -v magick >/dev/null; then im=(magick); else im=(convert); fi
for s in 16 24 32 48 64 128 256 512; do
  mkdir -p "$root/usr/share/icons/hicolor/${s}x${s}/apps"
  "${im[@]}" crates/tubao-but-app/assets/icon/icon.png -resize "${s}x${s}" "$root/usr/share/icons/hicolor/${s}x${s}/apps/tubao-but.png"
done
install -Dm644 crates/tubao-but-app/assets/icon/icon.svg "$root/usr/share/icons/hicolor/scalable/apps/tubao-but.svg"

doc="$root/usr/share/doc/tubao-but"
bash scripts/collect-licenses.sh "$doc/licenses"
cat > "$doc/copyright" <<C
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: tubao-but
Source: https://github.com/duchuynguyen93/tubao-but

Files: *
Copyright: the tubao-but contributors
License: MIT or Apache-2.0
Comment: The texts, the notices of the vendored WordCraft engine and the licences of the embedded
 fonts (SIL OFL 1.1) and icons (ISC) are in /usr/share/doc/tubao-but/licenses.
C

# What the programs link against, plus what the window libraries load by name at run time.
mkdir -p "$work/shlibs/debian"
touch "$work/shlibs/debian/control"
depends=$(cd "$work/shlibs" && dpkg-shlibdeps -O "$root/usr/bin/tubao-but" "$root/usr/bin/tubao-but-mcp" | sed -n 's/^shlibs:Depends=//p')
[ -n "$depends" ] || { echo "dpkg-shlibdeps found nothing" >&2; exit 1; }
for p in libfontconfig1 libvulkan1 libegl1 libwayland-client0 libwayland-egl1 libxkbcommon0 libxkbcommon-x11-0; do
  case ", $depends," in
    *" $p "* | *" $p,"*) ;;
    *) depends="$depends, $p" ;;
  esac
done

mkdir -p "$root/DEBIAN"
size_kb=$(du -sk "$root/usr" | cut -f1)
cat > "$root/DEBIAN/control" <<C
Package: tubao-but
Version: $ver
Section: editors
Priority: optional
Architecture: amd64
Maintainer: duchuynguyen93 <duchuynguyen93@users.noreply.github.com>
Installed-Size: $size_kb
Depends: $depends
Recommends: fonts-liberation, fonts-crosextra-carlito, mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal, xdg-desktop-portal-gtk | xdg-desktop-portal-backend
Homepage: https://github.com/duchuynguyen93/tubao-but
Description: Word processor for Vietnamese documents
 Tu Bao But edits .docx files with Vietnamese input methods, and lets an AI agent
 work on the open document over MCP.
C
deb="dist/tubao-but_${ver}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --build "$root" "$deb" >/dev/null
dpkg-deb -I "$deb"
ls -l "$deb"
