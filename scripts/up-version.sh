#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

current="$(awk -F '"' '
    $0 == "[package]" { in_package = 1; next }
    in_package && /^version = "/ { print $2; exit }
' Cargo.toml)"

if [[ ! "$current" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
    echo "Unsupported current version: $current" >&2
    exit 1
fi

major="${BASH_REMATCH[1]}"
minor="${BASH_REMATCH[2]}"
patch="${BASH_REMATCH[3]}"
requested="${1:-patch}"
cargo_command="${CARGO:-cargo}"

case "$requested" in
    patch)
        next_version="$major.$minor.$((10#$patch + 1))"
        ;;
    minor)
        next_version="$major.$((10#$minor + 1)).0"
        ;;
    major)
        next_version="$((10#$major + 1)).0.0"
        ;;
    *)
        if [[ ! "$requested" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
            echo "Usage: just up-version [patch|minor|major|X.Y.Z]" >&2
            exit 1
        fi
        next_version="$requested"
        ;;
esac

if [[ "$next_version" == "$current" ]]; then
    echo "Version is already $current" >&2
    exit 1
fi

cargo_tmp="$(mktemp "${TMPDIR:-/tmp}/fast-heart-cargo-version.XXXXXX")"
plist_tmp="$(mktemp "${TMPDIR:-/tmp}/fast-heart-plist-version.XXXXXX")"
cargo_backup="$(mktemp "${TMPDIR:-/tmp}/fast-heart-cargo-backup.XXXXXX")"
plist_backup="$(mktemp "${TMPDIR:-/tmp}/fast-heart-plist-backup.XXXXXX")"
lock_backup="$(mktemp "${TMPDIR:-/tmp}/fast-heart-lock-backup.XXXXXX")"
cp Cargo.toml "$cargo_backup"
cp packaging/macos/Info.plist "$plist_backup"
cp Cargo.lock "$lock_backup"
files_replaced=0

cleanup() {
    status=$?
    if ((status != 0 && files_replaced == 1)); then
        cp "$cargo_backup" Cargo.toml
        cp "$plist_backup" packaging/macos/Info.plist
        cp "$lock_backup" Cargo.lock
        echo "Version bump failed; restored Cargo.toml, Cargo.lock, and Info.plist." >&2
    fi
    rm -f "$cargo_tmp" "$plist_tmp" "$cargo_backup" "$plist_backup" "$lock_backup"
    exit "$status"
}
trap cleanup EXIT

awk -v next_version="$next_version" '
    /^\[/ { section = $0 }
    (section == "[package]" || section == "[package.metadata.bundle]") &&
        /^version = "[^"]+"$/ {
        print "version = \"" next_version "\""
        changed++
        next
    }
    { print }
    END { if (changed != 2) exit 1 }
' Cargo.toml > "$cargo_tmp"

awk -v next_version="$next_version" '
    /<key>CFBundleShortVersionString<\/key>/ || /<key>CFBundleVersion<\/key>/ {
        replace_next_string = 1
        print
        next
    }
    replace_next_string && /<string>[^<]+<\/string>/ {
        sub(/<string>[^<]+<\/string>/, "<string>" next_version "</string>")
        replace_next_string = 0
        changed++
    }
    { print }
    END { if (changed != 2) exit 1 }
' packaging/macos/Info.plist > "$plist_tmp"

files_replaced=1
mv "$cargo_tmp" Cargo.toml
mv "$plist_tmp" packaging/macos/Info.plist
"$cargo_command" metadata --no-deps --format-version 1 >/dev/null

echo "Version bumped: $current -> $next_version"
