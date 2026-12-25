// Writes src/styles/tokens.css from design/tokens.json (a copy of copyhare-docs/design/tokens/tokens.json).
// `--check` fails when the CSS is out of date, so builds never ship stale tokens.
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const tokens = JSON.parse(readFileSync(join(root, "design", "tokens.json"), "utf8"));
const out = join(root, "src", "styles", "tokens.css");

const value = (token) => token.$value;
const block = (selector, vars) =>
  `${selector} {\n${Object.entries(vars).map(([k, v]) => `  --hd-${k}: ${v};`).join("\n")}\n}\n`;

function themeVars(mode) {
  const vars = {};
  for (const [name, token] of Object.entries(tokens.color[mode])) vars[name] = value(token);
  for (const [name, token] of Object.entries(tokens.shadow[mode])) vars[`shadow-${name}`] = value(token);
  vars.desk = value(tokens.gradient[mode === "dark" ? "desk-dark" : "desk-light"]);
  return vars;
}

function sharedVars() {
  const vars = { carbon: value(tokens.gradient.carbon) };
  for (const [name, token] of Object.entries(tokens.font)) vars[`font-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.size.text)) vars[`text-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.size.tracking)) vars[`tracking-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.size.space)) vars[`space-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.size.radius)) vars[`radius-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.size.target)) vars[`target-${name}`] = value(token);
  vars["blur-glass"] = value(tokens.blur.glass);
  for (const [name, token] of Object.entries(tokens.motion.duration)) vars[`duration-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.motion.easing)) vars[`ease-${name}`] = value(token);
  for (const [name, token] of Object.entries(tokens.motion.distance)) vars[`distance-${name}`] = value(token);
  return vars;
}

export function buildCss() {
  return [
    "/* Generated from design/tokens.json by scripts/build-tokens.mjs. Do not edit; run `npm run tokens`. */\n",
    block(":root", sharedVars()),
    block(':root,\n:root[data-theme="dark"]', { ...themeVars("dark") }).replace("{\n", "{\n  color-scheme: dark;\n"),
    block(':root[data-theme="light"]', themeVars("light")).replace("{\n", "{\n  color-scheme: light;\n"),
  ].join("\n");
}

const css = buildCss();
if (process.argv.includes("--check")) {
  if (!existsSync(out) || readFileSync(out, "utf8") !== css) {
    console.error("src/styles/tokens.css is out of date with design/tokens.json: run `npm run tokens`");
    process.exit(1);
  }
  console.log("tokens.css is up to date");
} else {
  writeFileSync(out, css);
  console.log("wrote src/styles/tokens.css");
}
