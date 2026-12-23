import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const stylesDir = path.join(root, "apps", "desktop", "src", "styles");
const desktopSrc = path.join(root, "apps", "desktop", "src");
const rustDesktopSrc = path.join(root, "crates", "dbcanon-desktop", "src");
const i18nPath = path.join(desktopSrc, "v3", "i18n.ts");

const cssFiles = fs.readdirSync(stylesDir).filter((name) => name.endsWith(".css"));
const definedVars = new Set();
for (const name of cssFiles) {
  const text = fs.readFileSync(path.join(stylesDir, name), "utf8");
  for (const match of text.matchAll(/(--[a-zA-Z0-9-]+)\s*:/g)) {
    definedVars.add(match[1]);
  }
}

const missingCssVars = [];
for (const name of cssFiles) {
  const text = fs.readFileSync(path.join(stylesDir, name), "utf8");
  for (const match of text.matchAll(/var\(\s*(--[a-zA-Z0-9-]+)(?:\s*,([^)]*))?\)/g)) {
    if (!definedVars.has(match[1]) && match[2] === undefined) {
      missingCssVars.push(`${name}: ${match[1]}`);
    }
  }
}

const libText = fs.readFileSync(path.join(rustDesktopSrc, "lib.rs"), "utf8");
const handlerMatch = libText.match(/generate_handler!\[([\s\S]*?)\]/);
if (!handlerMatch) {
  throw new Error("Could not find generate_handler![] in crates/dbcanon-desktop/src/lib.rs");
}
const registered = new Set(handlerMatch[1].match(/[a-z_][a-z0-9_]*/g) ?? []);

const unregistered = [];
for (const name of fs.readdirSync(rustDesktopSrc).filter((f) => f.endsWith(".rs"))) {
  const text = fs.readFileSync(path.join(rustDesktopSrc, name), "utf8");
  for (const match of text.matchAll(/#\[tauri::command\]\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z_][a-z0-9_]*)/g)) {
    if (!registered.has(match[1])) {
      unregistered.push(`${name}: ${match[1]}`);
    }
  }
}

function walkTs(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkTs(full, out);
    else if (entry.name.endsWith(".ts")) out.push(full);
  }
  return out;
}

const missingInvoke = [];
for (const file of walkTs(desktopSrc)) {
  const text = fs.readFileSync(file, "utf8");
  for (const match of text.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_][a-z0-9_]*)"/g)) {
    if (!registered.has(match[1])) {
      missingInvoke.push(`${path.relative(root, file)}: ${match[1]}`);
    }
  }
}

const i18nText = fs.readFileSync(i18nPath, "utf8");
const i18nLines = i18nText.split(/\r?\n/);
const zhPii = [];
for (let i = 0; i < i18nLines.length; i += 1) {
  const line = i18nLines[i];
  if (line.includes("PII") && /[\u4e00-\u9fff]/.test(line)) {
    zhPii.push(`i18n.ts:${i + 1}`);
  }
}
const hasTemplatePlaceholder = /\{\d+\}/.test(i18nText);
const hasFormatter = i18nText.includes("function formatTemplate");

const failures = [];
if (missingCssVars.length) failures.push(`Undefined CSS variables: ${missingCssVars.join(", ")}`);
if (unregistered.length) failures.push(`Unregistered Tauri commands: ${unregistered.join(", ")}`);
if (missingInvoke.length) failures.push(`Missing invoked commands in lib.rs: ${missingInvoke.join(", ")}`);
if (zhPii.length) failures.push(`Chinese PII jargon found at: ${zhPii.join(", ")}`);
if (hasTemplatePlaceholder && !hasFormatter) failures.push("Found {0} placeholders without formatTemplate() in i18n.ts");

if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}

console.log(
  `Checked ${cssFiles.length} CSS files, ${registered.size} Tauri commands, and i18n invariants: all frontend invariants passed.`,
);
