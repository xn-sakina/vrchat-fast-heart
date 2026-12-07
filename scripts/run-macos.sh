#!/usr/bin/env bash
set -euo pipefail

binary="$1"
shift
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
contents="$(dirname "$binary")/bundle/macos/VRChat Fast Heart Dev.app/Contents"
executable="$contents/MacOS/vrchat-fast-heart"
icon="$contents/Resources/AppIcon.icns"
icon_source="$root/assets/app-icon.ico"

mkdir -p "$contents/MacOS" "$contents/Resources"
staging="$(mktemp -d "$contents/.staging.XXXXXX")"
trap 'rm -rf "$staging"' EXIT

cp "$root/packaging/macos/Info.plist" "$staging/Info.plist"
/usr/libexec/PlistBuddy \
  -c 'Set :CFBundleIdentifier dev.vrchat-fast-heart.app.dev' \
  -c 'Set :CFBundleName VRChat Fast Heart Dev' \
  "$staging/Info.plist"
if ! cmp -s "$staging/Info.plist" "$contents/Info.plist"; then
  mv -f "$staging/Info.plist" "$contents/Info.plist"
fi

if [[ ! -s "$icon" || "$icon_source" -nt "$icon" ]]; then
  /usr/bin/sips -s format icns "$icon_source" --out "$staging/AppIcon.icns" >/dev/null
  mv -f "$staging/AppIcon.icns" "$icon"
fi

# Reuse the same file on warm launches so macOS can reuse its code-signing checks.
if [[ ! -x "$executable" ]] || ! cmp -s "$binary" "$executable"; then
  # Replace atomically so a running instance keeps its original copy.
  cp -cp "$binary" "$staging/vrchat-fast-heart"
  mv -f "$staging/vrchat-fast-heart" "$executable"
fi
rm -rf "$staging"
trap - EXIT

# Keep the app attached to Cargo for terminal logging and Ctrl+C.
VRCHAT_FAST_HEART_DEV_RUN=1 exec "$executable" "$@"
