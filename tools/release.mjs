// Builds and signs a release, and checks it, without uploading anything (copyhare-docs: operations/release.md):
//   npm run release -- <notes.md>
// For the update test, with versions and an address nobody else uses:
//   npm run release -- <notes.md> --version 0.9.1 --address https://…/latest.json --files https://…/ [--key <public key>]
// The private key comes from TAURI_SIGNING_PRIVATE_KEY (or _PATH) and TAURI_SIGNING_PRIVATE_KEY_PASSWORD, set by the owner.
import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const root = fileURLToPath(new URL("..", import.meta.url));
const stop = (why) => {
  console.error(`Stopped: ${why}`);
  process.exit(1);
};
const text = { type: "string" };
const { values: test, positionals } = parseArgs({ allowPositionals: true, options: { version: text, address: text, files: text, key: text, insecure: { type: "boolean" } } });

// ----- Before -----
const config = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
const updater = config.plugins.updater;
const version = test.version ?? /^version = "(.+)"$/m.exec(readFileSync(join(root, "Cargo.toml"), "utf8"))[1];
const publicKey = test.key ?? updater.pubkey;
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
const isTest = Boolean(test.version);

if (!positionals[0] || !existsSync(positionals[0])) stop("name the file with the release notes.");
if (isTest && !(test.address && test.files)) stop("a test needs --address and --files, so that it never meets the real updates.");
if (!isTest && (test.address || test.files || test.key || test.insecure)) stop("only a test with --version may use another address or key.");
if (!publicKey) stop("there is no public key in src-tauri/tauri.conf.json (plugins.updater.pubkey).");
if (!process.env.TAURI_SIGNING_PRIVATE_KEY && !process.env.TAURI_SIGNING_PRIVATE_KEY_PATH) stop("TAURI_SIGNING_PRIVATE_KEY is not set.");
if (!isTest && git("status", "--porcelain")) stop("there are changes that are not committed.");
if (!isTest && git("branch", "--show-current") !== "main") stop("a release is built from main.");

// ----- Build -----
// Compilers write the paths of the source files into the program; without this they would name the owner's Windows account.
const home = homedir();
const env = {
  ...process.env,
  CARGO_ENCODED_RUSTFLAGS: `--remap-path-prefix=${home}=~`,
  CFLAGS: `/d1trimfile:${home}\\`,
  CXXFLAGS: `/d1trimfile:${home}\\`,
};
const npm = (args, cwd = root) => execFileSync("npm", args, { cwd, stdio: "inherit", shell: true, env });
npm(["run", "licenses"], join(root, "ui"));
if (!isTest && git("status", "--porcelain")) stop("the licenses changed; commit them first.");
const changes = { bundle: { createUpdaterArtifacts: true } };
if (isTest) {
  changes.version = version;
  changes.plugins = { updater: { endpoints: [test.address], pubkey: publicKey, ...(test.insecure && { dangerousInsecureTransportProtocol: true }) } };
}
const out = join(root, "target", `release-${version}`);
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "changes.json"), JSON.stringify(changes));
npm(["run", "build", "--", "--config", `"${join(out, "changes.json")}"`]);
rmSync(join(out, "changes.json"));

// ----- Collect -----
const built = join(root, "target/release/bundle/nsis", `CopyHare_${version}_x64-setup.exe`);
if (!existsSync(built) || !existsSync(`${built}.sig`)) stop(`${built} or its signature was not made.`);
for (const program of ["copyhare.exe", "copyhare-cli.exe"]) {
  const inside = readFileSync(join(root, "target/release", program), "latin1").toLowerCase();
  if (inside.includes(userInfo().username.toLowerCase())) stop(`${program} holds the name of the Windows account.`);
}
const name = `CopyHare-${version}-setup.exe`;
cpSync(built, join(out, name));
cpSync(`${built}.sig`, join(out, `${name}.sig`));
const notes = readFileSync(positionals[0], "utf8").replace(/\r\n/g, "\n");
/** What the app shows is plain text: the lists under Added, Changed, and Fixed. */
const plain = [...notes.matchAll(/^## (Added|Changed|Fixed)\n([\s\S]*?)(?=\n## |$(?![\s\S]))/gm)].map(([, title, list]) => `${title}\n${list.trim().replace(/^- /gm, "• ").replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")}`).join("\n\n");
const files = test.files ?? `https://github.com/HussainALAradi5/copyhare/releases/download/v${version}/`;
const signature = readFileSync(join(out, `${name}.sig`), "utf8").trim();
const latest = { version, notes: plain, pub_date: new Date().toISOString(), platforms: { "windows-x86_64": { url: files + name, signature } } };
writeFileSync(join(out, "latest.json"), `${JSON.stringify(latest, null, 2)}\n`);
const installer = readFileSync(join(out, name));
const sha256 = createHash("sha256").update(installer).digest("hex");
writeFileSync(join(out, `${name}.sha256`), `${sha256}  ${name}\n`);

// ----- Check what will be uploaded, as CopyHare itself will -----
const lines = (encoded) => Buffer.from(encoded, "base64").toString("utf8").trim().split("\n");
const key = Buffer.from(lines(publicKey)[1], "base64");
const [, first, comment, second] = lines(latest.platforms["windows-x86_64"].signature);
const signed = Buffer.from(first, "base64");
const ed25519 = createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]), format: "der", type: "spki" });
if (!key.subarray(2, 10).equals(signed.subarray(2, 10))) stop("the installer was signed with another key than the one inside CopyHare.");
if (signed.subarray(0, 2).toString() !== "ED") stop("the signature has an unknown form.");
if (!verify(null, createHash("blake2b512").update(installer).digest(), ed25519, signed.subarray(10))) stop("the signature does not fit the installer.");
const words = comment.trim().replace(/^trusted comment: /, "");
if (!verify(null, Buffer.concat([signed.subarray(10), Buffer.from(words)]), ed25519, Buffer.from(second, "base64"))) stop("the signed version does not fit the signature.");
if (!words.split(/\s+/).some((word) => word.endsWith(`:${version}`) || word === version)) stop(`the signature does not name version ${version}: ${words}`);
if (!plain) stop("the release notes have nothing under Added, Changed, or Fixed.");

console.log(`\nReady, nothing uploaded: ${out}\n${name}  ${(installer.length / 1e6).toFixed(1)} MB\nSHA-256 ${sha256}`);
