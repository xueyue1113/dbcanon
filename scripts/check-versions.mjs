import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function readText(relative) {
  return readFileSync(path.join(root, relative), "utf8").replace(/^\uFEFF/, "");
}

function readJson(relative) {
  return JSON.parse(readText(relative));
}

function cargoVersion() {
  const text = readText("Cargo.toml");
  const marker = "[workspace.package]";
  const start = text.indexOf(marker);
  if (start < 0) return "";
  const body = text.slice(start + marker.length);
  const end = body.search(/^\[/m);
  const section = end < 0 ? body : body.slice(0, end);
  const match = section.match(/^version\s*=\s*"([^"]+)"/m);
  return match ? match[1] : "";
}

const sources = [
  ["Cargo.toml [workspace.package].version", cargoVersion()],
  ["apps/desktop/package.json", readJson("apps/desktop/package.json").version],
  [
    "crates/dbcanon-desktop/tauri.conf.json",
    readJson("crates/dbcanon-desktop/tauri.conf.json").version
  ]
];

const empty = sources.filter(([, value]) => !value);
if (empty.length > 0) {
  for (const [name] of empty) console.error(`missing version: ${name}`);
  process.exit(1);
}

const distinct = [...new Set(sources.map(([, value]) => value))];
if (distinct.length > 1) {
  console.error("version mismatch across release sources:");
  for (const [name, value] of sources) console.error(`  ${value.padEnd(12)} ${name}`);
  console.error("fix with: node scripts/set-version.mjs <version>");
  process.exit(1);
}

console.log(`version coherent: ${distinct[0]}`);
