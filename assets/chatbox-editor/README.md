# Chatbox editor assets

Install Node.js and run `npm ci --prefix assets/chatbox-editor` from the repository root before the first Cargo build and after dependency changes. Cargo bundles Monaco and its workers into the application for offline use. The release packaging scripts install the locked npm dependencies automatically.

Run `npm run build` in this directory to refresh the checked-in QuickJS WASM in `../chatbox-runtime/` and the application’s third-party notices when updating dependencies. The generated `dist/` directory is ignored by Git.
