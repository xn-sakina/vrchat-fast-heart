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
        "github-theme.js",
        "macos-input.js",
        "build.mjs",
        "package.json",
        "package-lock.json",
    ] {
        println!("cargo:rerun-if-changed={}", editor.join(input).display());
    }
    let output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("chatbox-editor");
    let status = std::process::Command::new("node")
        .current_dir(editor)
        .args(["build.mjs"])
        .arg(output)
        .status()
        .expect("Building the chatbox editor requires Node.js");
    assert!(
        status.success(),
        "Could not build the chatbox editor. Run npm ci --prefix assets/chatbox-editor"
    );
}
