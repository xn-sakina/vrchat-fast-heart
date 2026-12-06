# Chatbox editor assets

Run `npm ci` and `npm run build` here to regenerate the bundled CodeMirror editor and the QuickJS WASM asset from the locked dependencies. The Rust application embeds both assets and can build and run with its regular toolchain. The editor displays the script as source. Wasmi runs it separately through the bundled QuickJS module.
