fn main() {
    build_chatbox_editor();
    println!("cargo:rerun-if-changed=assets/windows.rc");
    println!("cargo:rerun-if-changed=assets/app-icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/windows.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}

fn build_chatbox_editor() {
    let editor = std::path::Path::new("assets/chatbox-editor");
    for input in [
        "editor.js",
        "clipboard.js",
        "navigation-input.js",
        "osc-api.d.ts",
        "build.mjs",
        "package.json",
        "package-lock.json",
    ] {
        println!("cargo:rerun-if-changed={}", editor.join(input).display());
    }
    let output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("chatbox-editor");
    let mut command = std::process::Command::new("node");
    command.current_dir(editor).arg("build.mjs").arg(output);
    println!("cargo:rustc-check-cfg=cfg(compressed_editor_assets)");
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        println!("cargo:rustc-cfg=compressed_editor_assets");
        command.arg("--gzip");
    }
    let status = command
        .status()
        .expect("Building the chatbox editor requires Node.js");
    assert!(
        status.success(),
        "Could not build the chatbox editor. Run npm ci --prefix assets/chatbox-editor"
    );
}
