#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
APP_DIR="${1:-"${ROOT_DIR}/target/release/bundle/macos/VRChat Fast Heart.app"}"
CONTENTS_DIR="${APP_DIR}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"
ICON_SRC="${ROOT_DIR}/assets/app-icon.svg"
ICONSET_DIR="${ROOT_DIR}/target/release/AppIcon.iconset"
ICNS_PATH="${RESOURCES_DIR}/AppIcon.icns"
ICON_BASE_PNG="${ROOT_DIR}/target/release/AppIcon-1024.png"

cd "${ROOT_DIR}"
npm ci --prefix assets/chatbox-editor --ignore-scripts --no-audit --no-fund
cargo build --release --bin vrchat-fast-heart

mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}"
cp "${ROOT_DIR}/target/release/vrchat-fast-heart" "${MACOS_DIR}/vrchat-fast-heart"
cp "${ROOT_DIR}/packaging/macos/Info.plist" "${CONTENTS_DIR}/Info.plist"
cp "${ROOT_DIR}/assets/chatbox-editor/third-party.LICENSE" "${RESOURCES_DIR}/chatbox-third-party.LICENSE"
chmod +x "${MACOS_DIR}/vrchat-fast-heart"

if command -v rsvg-convert >/dev/null 2>&1; then
  rm -rf "${ICONSET_DIR}"
  mkdir -p "${ICONSET_DIR}"
  rsvg-convert -w 1024 -h 1024 "${ICON_SRC}" -o "${ICON_BASE_PNG}"
  rsvg-convert -w 16 -h 16 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_16x16.png"
  rsvg-convert -w 32 -h 32 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_16x16@2x.png"
  rsvg-convert -w 32 -h 32 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_32x32.png"
  rsvg-convert -w 64 -h 64 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_32x32@2x.png"
  rsvg-convert -w 128 -h 128 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_128x128.png"
  rsvg-convert -w 256 -h 256 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_128x128@2x.png"
  rsvg-convert -w 256 -h 256 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_256x256.png"
  rsvg-convert -w 512 -h 512 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_256x256@2x.png"
  rsvg-convert -w 512 -h 512 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_512x512.png"
  rsvg-convert -w 1024 -h 1024 "${ICON_SRC}" -o "${ICONSET_DIR}/icon_512x512@2x.png"
  xattr -cr "${ICONSET_DIR}" 2>/dev/null || true
  if ! iconutil -c icns "${ICONSET_DIR}" -o "${ICNS_PATH}"; then
    if [[ -s "${ICNS_PATH}" ]]; then
      echo "warning: iconutil returned a non-zero status after writing ${ICNS_PATH}; continuing with the generated icon" >&2
    else
      exit 1
    fi
  fi
else
  echo "warning: rsvg-convert not found; skipping AppIcon.icns generation" >&2
fi

echo "Created ${APP_DIR}"
