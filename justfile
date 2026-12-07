macos_dev_runner := '''--config 'target."cfg(target_os = \"macos\")".runner = ["bash", "scripts/run-macos.sh"]' '''

run:
    cargo run --bin vrchat-fast-heart {{ if os() == "macos" { macos_dev_runner } else { "" } }}

run-osc-server:
    cargo run --bin osc-server

build:
    cargo build --bin vrchat-fast-heart

up-version part="patch":
    bash scripts/up-version.sh "{{part}}"

macos:
    ./packaging/macos/package_app.sh
