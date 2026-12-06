import { copyFile, readFile, writeFile } from "node:fs/promises";
import { build } from "esbuild";

const cargoOutput = process.argv[2];
const { metafile } = await build({
  entryPoints: ["editor.js"],
  bundle: true,
  minify: true,
  target: ["safari14", "chrome100"],
  supported: { destructuring: true },
  metafile: true,
  outfile: cargoOutput ?? "editor.bundle.js",
});

if (cargoOutput) process.exit(0);

const bundledPackages = new Set(["quickjs-wasi"]);
for (const path of Object.keys(metafile.inputs)) {
  const match = path.match(/^node_modules\/(@[^/]+\/[^/]+|[^/]+)/);
  if (match) bundledPackages.add(match[1]);
}
const licenses = await Promise.all([...bundledPackages].sort().map(async (name) =>
  `${name}\n\n${(await readFile(`node_modules/${name}/LICENSE`, "utf8")).trim()}`,
));
licenses.push(`QuickJS-NG\n\n${(await readFile("quickjs-ng.LICENSE", "utf8")).trim()}`);
await writeFile("third-party.LICENSE", licenses.join("\n\n"));
await copyFile("node_modules/quickjs-wasi/quickjs.wasm", "quickjs.wasm");
