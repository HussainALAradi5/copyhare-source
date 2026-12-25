// The free software inside CopyHare: `npm run licenses`, after a package changes and before a release.
// Writes the list for Settings > About (what the project names itself) and the notices file the installer
// brings along (the full license text of everything inside, also of what those packages use).
// Stops when a package has no license or no text for it.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const byName = (a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en");

// ----- The web page's packages: what is not only for development, and Tailwind, whose base styles are in the page -----
const uiPackage = read(here("../package.json"));
const locked = read(here("../package-lock.json")).packages;
const web = Object.entries(locked)
  .filter(([path, entry]) => path && !entry.dev && !entry.devOptional && !entry.optional)
  .concat([["node_modules/tailwindcss", locked["node_modules/tailwindcss"]]])
  .filter(([path]) => existsSync(here(`../${path}/package.json`)))
  .map(([path]) => {
    const { name, version, license } = read(here(`../${path}/package.json`));
    return { name, version, license, folder: here(`../${path}`), direct: name in uiPackage.dependencies };
  });

// ----- The core's packages: everything the Windows program is built from, without tests and build scripts -----
const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--offline", "--filter-platform", "x86_64-pc-windows-msvc"], { cwd: here("../../"), maxBuffer: 1 << 28 }));
const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
const normal = (id) => nodes.get(id).deps.filter((dep) => dep.dep_kinds.some(({ kind }) => kind === null)).map((dep) => dep.pkg);
const own = new Set(metadata.workspace_members);
const direct = new Set([...own].flatMap(normal));
const inside = new Set();
const waiting = [...own];
while (waiting.length > 0) {
  for (const id of normal(waiting.pop())) if (!inside.has(id)) (inside.add(id), waiting.push(id));
}
const core = metadata.packages
  .filter(({ id }) => inside.has(id) && !own.has(id))
  .map(({ id, name, version, license, license_file, manifest_path }) => ({ name, version, license: license ?? license_file, folder: dirname(manifest_path), direct: direct.has(id) }));

const all = [...web, ...core].sort(byName);
const list = all.filter((p) => p.direct).map(({ name, version, license }) => ({ name, version, license }));
writeFileSync(here("../src/constants/common/licenses.json"), `${JSON.stringify(list, null, 2)}\n`);

// ----- The notices file: each text once, with the packages it belongs to -----
const isLicense = (file) => /^(licen[cs]e|copying|copyright|notice|unlicense|ofl)/i.test(file) && !/\.(rs|js|ts|json|html)$/i.test(file);
const textsOf = ({ folder }) =>
  readdirSync(folder, { withFileTypes: true })
    .flatMap((entry) => (entry.isDirectory() && /^licen[cs]es?$/i.test(entry.name) ? readdirSync(join(folder, entry.name)).map((file) => join(entry.name, file)) : entry.isFile() && isLicense(entry.name) ? [entry.name] : []))
    .map((file) => readFileSync(join(folder, file), "utf8").replace(/\r\n/g, "\n").trim())
    .filter(Boolean);

// Packages that came without their text: the same text from where their authors keep it.
const mit = (owner) => `MIT License\n\nCopyright (c) ${owner}\n\n${MIT}`;
const MIT = textsOf({ folder: here("../node_modules/react") })[0].split("\n\n").slice(2).join("\n\n");
const sameAs = (name) => () => textsOf(all.find((p) => p.name === name));
const webview2 = () => [mit("2021 Bill Avery")];
const ELSEWHERE = {
  "alloc-stdlib": sameAs("alloc-no-stdlib"),
  selectors: sameAs("cssparser"),
  "webview2-com": webview2,
  "webview2-com-macros": webview2,
  // Brings Microsoft's WebView2 loader along, which has a license of its own.
  "webview2-com-sys": () => [...webview2(), readFileSync(here("license-texts/webview2-loader.txt"), "utf8").trim()],
};

const rustVersion = execFileSync("rustc", ["--version"], { encoding: "utf8" }).split(" ")[1];
const groups = new Map([[mit("The Rust Project Contributors"), [`Rust standard library ${rustVersion} (MIT OR Apache-2.0)`]]]);
const missing = [];
for (const one of all) {
  const found = textsOf(one);
  const texts = found.length > 0 ? found : (ELSEWHERE[one.name]?.() ?? []);
  if (!one.license || texts.length === 0) missing.push(`${one.name} ${one.version} (${one.license ?? "no license"})`);
  for (const text of texts) groups.set(text, [...(groups.get(text) ?? []), `${one.name} ${one.version} (${one.license})`]);
}
if (missing.length > 0) {
  console.error(`No license text for:\n${missing.join("\n")}`);
  process.exit(1);
}
const line = "=".repeat(100);
const head = `CopyHare contains free software by other people. These are its licenses, each once, with the packages it
belongs to. The source code of every package is at https://crates.io (Rust) or https://www.npmjs.com (web),
under its name and version; CopyHare uses all of them unchanged.`;
const parts = [...groups].map(([text, names]) => `${line}\n${[...new Set(names)].join("\n")}\n${line}\n\n${text}\n`);
writeFileSync(here("../../src-tauri/resources/third-party-notices.txt"), `${head}\n\n${parts.join("\n")}`);
console.log(`${list.length} named in Settings, ${all.length} packages inside, ${groups.size} license texts`);
