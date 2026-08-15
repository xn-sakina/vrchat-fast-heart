# Run the desktop app in debug mode.
run *args:
    cargo run --bin vrchat-fast-heart -- {{args}}

# Run the OSC diagnostic receiver.
run-osc-server *args:
    cargo run --bin osc-server -- {{args}}

# Build the desktop app in debug mode.
build:
    cargo build --bin vrchat-fast-heart

# Bump patch/minor/major, or set an explicit X.Y.Z version.
up-version part="patch":
    bash scripts/up-version.sh "{{part}}"

macos:
    ./packaging/macos/package_app.sh
