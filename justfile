run:
    cargo run --bin vrchat-fast-heart

run-osc-server:
    cargo run --bin osc-server

build:
    cargo build --bin vrchat-fast-heart

up-version part="patch":
    bash scripts/up-version.sh "{{part}}"

macos:
    ./packaging/macos/package_app.sh
