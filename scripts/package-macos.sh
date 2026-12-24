#!/usr/bin/env bash
# Builds, in dist/: "Tứ Bảo Bút.app" and TuBaoBut-<version>-macos-arm64.dmg.
# Apple silicon only, ad-hoc signed (not notarised).
#
# Usage: scripts/package-macos.sh [--skip-build]
#   --skip-build  package what is in target/release (refused if it names a private path)
set -euo pipefail
cd "$(dirname "$0")/.."

skip_build=0
for a in "$@"; do
  case "$a" in
    --skip-build) skip_build=1 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done
[ "$(uname -m)" = arm64 ] || { echo "build on an Apple silicon Mac" >&2; exit 1; }

# shellcheck source=scripts/package-env.sh
. scripts/package-env.sh
export MACOSX_DEPLOYMENT_TARGET=12.0
[ "$skip_build" = 1 ] || build_release

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app="dist/Tứ Bảo Bút.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for b in tubao-but tubao-but-mcp; do
  cp "$target/release/$b" "$app/Contents/MacOS/$b"
  # The symbol table also lists the object files the program was linked from.
  strip -S -x "$app/Contents/MacOS/$b"
  [ "$(lipo -archs "$app/Contents/MacOS/$b")" = arm64 ] || { echo "$b is not arm64" >&2; exit 1; }
done
check_no_private_paths "$app/Contents/MacOS/tubao-but" "$app/Contents/MacOS/tubao-but-mcp"
# Only the system's own libraries: the app must run on a Mac without Homebrew.
if otool -L "$app/Contents/MacOS/tubao-but" "$app/Contents/MacOS/tubao-but-mcp" | grep '^	' | grep -v -e '^	/usr/lib/' -e '^	/System/'; then
  echo "linked against a library outside the system" >&2
  exit 1
fi
bash scripts/collect-licenses.sh "$app/Contents/Resources/licenses"

iconset="$work/but.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  d=$((s * 2))
  sips -z $s $s crates/tubao-but-app/assets/icon/icon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $d $d crates/tubao-but-app/assets/icon/icon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/but.icns"

# Word documents, as an alternative handler: the default app stays what it is.
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Tứ Bảo Bút</string>
<key>CFBundleDisplayName</key><string>Tứ Bảo Bút</string>
<key>CFBundleIdentifier</key><string>io.github.duchuynguyen93.tubao-but</string>
<key>CFBundleExecutable</key><string>tubao-but</string>
<key>CFBundleIconFile</key><string>but</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleDevelopmentRegion</key><string>vi</string>
<key>CFBundleShortVersionString</key><string>$ver</string>
<key>CFBundleVersion</key><string>$ver</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleDocumentTypes</key><array>
  <dict>
    <key>CFBundleTypeName</key><string>Tài liệu Word</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>LSItemContentTypes</key><array>
      <string>org.openxmlformats.wordprocessingml.document</string>
    </array>
  </dict>
</array>
</dict></plist>
P
plutil -lint "$app/Contents/Info.plist" >/dev/null

# Inside first: the bundle's seal covers the signed helper.
codesign --force --sign - --identifier io.github.duchuynguyen93.tubao-but.mcp "$app/Contents/MacOS/tubao-but-mcp"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

dmg="dist/TuBaoBut-$ver-macos-arm64.dmg"
rm -f "$dmg"
stage="$work/dmg"
mkdir -p "$stage"
ditto "$app" "$stage/Tứ Bảo Bút.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname "Tứ Bảo Bút" -srcfolder "$stage" -ov -format UDZO -fs HFS+ "$dmg" >/dev/null

echo "$app $ver"
echo "$dmg"
