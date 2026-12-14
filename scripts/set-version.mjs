import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const next = (process.argv[2] || "").trim();

if (!/^\d+\.\d+\.\d+$/.test(next)) {
  console.error("usage: node scripts/set-version.mjs <major.minor.patch>");
  process.exit(1);
}

function rewrite(relative, pattern, replacement) {
  const file = path.join(root, relative);
  const raw = readFileSync(file, "utf8");
  const bom = raw.startsWith("\uFEFF") ? "\uFEFF" : "";
  const text = bom ? raw.slice(1) : raw;
  if (!pattern.test(text)) throw new Error(`missing version field in ${relative}`);
  const updated = text.replace(pattern, replacement);
  writeFileSync(file, bom + updated, "utf8");
  return updated;
}

function setWorkspaceVersion(text) {
  const marker = "[workspace.package]";
  const start = text.indexOf(marker);
  if (start < 0) throw new Error("missing [workspace.package] in Cargo.toml");
  const head = text.slice(0, start + marker.length);
  const body = text.slice(start + marker.length);
  if (!/^version\s*=\s*"[^"]+"/m.test(body)) throw new Error("missing version in [workspace.package]");
  const updatedBody = body.replace(/^version\s*=\s*"[^"]+"/m, `version = "${next}"`);
  writeFileSync(path.join(root, "Cargo.toml"), head + updatedBody, "utf8");
  return updatedBody;
}

setWorkspaceVersion(readFileSync(path.join(root, "Cargo.toml"), "utf8").replace(/^\uFEFF/, ""));
rewrite("apps/desktop/package.json", /("version"\s*:\s*")[^"]+(")/, `$1${next}$2`);
rewrite("crates/dbcanon-desktop/tauri.conf.json", /("version"\s*:\s*")[^"]+(")/, `$1${next}$2`);

console.log(`version set to ${next}`);
