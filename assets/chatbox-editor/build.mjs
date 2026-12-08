import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { gzipSync } from "node:zlib";
import { wasmBinaryPromise } from "@shikijs/engine-oniguruma/wasm-inlined";
import { build } from "esbuild";

const [cargoOutput, mode] = process.argv.slice(2);
const compress = mode === "--gzip";
const { metafile, outputFiles } = await build({
  entryPoints: {
    "editor": "editor.js",
    "editor.worker": "monaco-editor/editor/editor.worker.js",
    "typescript.worker": "monaco-editor/language/typescript/ts.worker.js",
  },
  bundle: true,
  format: "iife",
  loader: { ".ttf": "dataurl", ".d.ts": "text" },
  minify: true,
  target: ["safari14", "chrome100"],
  supported: { destructuring: true },
  legalComments: "none",
  logLimit: 8,
  metafile: true,
  plugins: [{
    name: "oniguruma-wasm",
    setup(build) {
      // Decode the bundled WASM at build time for WebViews without Response.bytes.
      build.onResolve({ filter: /^oniguruma\.wasm$/ }, () => ({
        path: "oniguruma.wasm",
        namespace: "shiki",
      }));
      build.onLoad({ filter: /.*/, namespace: "shiki" }, async () => ({
        contents: await wasmBinaryPromise,
        loader: "binary",
      }));
    },
  }, {
    name: "patched-monaco-sanitizer",
    setup(build) {
      // Monaco 0.58 bundles a copy separately from its npm dependency.
      build.onResolve({ filter: /^\.\/dompurify\/dompurify\.js$/ }, (args) => {
        if (!args.importer.replaceAll("\\", "/").includes("/monaco-editor/")) return;
        return build.resolve("dompurify", { resolveDir: process.cwd(), kind: args.kind });
      });
    },
  }],
  outdir: cargoOutput ?? "dist",
  write: !compress,
});

if (Object.keys(metafile.inputs).some((file) => file.endsWith("/dompurify/dompurify.js"))) {
  throw new Error("The build still includes Monaco's embedded DOMPurify");
}
if (compress) {
  // Pack release assets while keeping development builds on esbuild's direct write path.
  await mkdir(cargoOutput, { recursive: true });
  await Promise.all(outputFiles.map(({ path, contents }) =>
    writeFile(`${path}.gz`, gzipSync(contents, { level: 9 })),
  ));
}
if (cargoOutput) process.exit(0);

const runtime = "../chatbox-runtime";
const bundledPackages = new Set(["quickjs-wasi"]);
for (const path of Object.keys(metafile.inputs)) {
  const match = path.match(/^node_modules\/(@[^/]+\/[^/]+|[^/]+)/);
  if (match) bundledPackages.add(match[1]);
}
const licenseFiles = {
  "@shikijs/vscode-textmate": ["LICENSE.md"],
  dompurify: ["LICENSE", "LICENSE-MPL"],
  marked: ["LICENSE.md"],
  "monaco-editor": ["LICENSE", "ThirdPartyNotices.txt"],
};
const licenses = await Promise.all([...bundledPackages].sort().map(async (name) => {
  const notices = await Promise.all((licenseFiles[name] ?? ["LICENSE"]).map(async (file) =>
    (await readFile(`node_modules/${name}/${file}`, "utf8")).replace(/[ \t]+$/gm, "").trim(),
  ));
  return `${name}\n\n${notices.join("\n\n")}`;
}));
licenses.push(`QuickJS-NG\n\n${(await readFile(`${runtime}/quickjs-ng.LICENSE`, "utf8")).trim()}`);
await writeFile("third-party.LICENSE", licenses.join("\n\n"));
await copyFile("node_modules/quickjs-wasi/quickjs.wasm", `${runtime}/quickjs.wasm`);
