import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const stylesDir = path.join(root, "apps", "desktop", "src", "styles");
const pagesStylesDir = path.join(stylesDir, "pages");
const desktopSrc = path.join(root, "apps", "desktop", "src");
const rustDesktopSrc = path.join(root, "crates", "dbcanon-desktop", "src");
const i18nFile = path.join(desktopSrc, "v3", "i18n.ts");
const i18nDir = path.join(desktopSrc, "v3", "i18n");

const MAX_CSS_IMPORTANT_COUNT = 113;

function walkExt(dir, ext, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkExt(full, ext, out);
    else if (entry.name.endsWith(ext)) out.push(full);
  }
  return out;
}

const cssFiles = walkExt(stylesDir, ".css").sort();
const definedVars = new Set();
let importantCount = 0;
for (const file of cssFiles) {
  const text = fs.readFileSync(file, "utf8");
  for (const match of text.matchAll(/(--[a-zA-Z0-9-]+)\s*:/g)) {
    definedVars.add(match[1]);
  }
  importantCount += (text.match(/!important\b/g) ?? []).length;
}

const missingCssVars = [];
for (const file of cssFiles) {
  const text = fs.readFileSync(file, "utf8");
  const rel = path.relative(root, file).replace(/\\/g, "/");
  for (const match of text.matchAll(/var\(\s*(--[a-zA-Z0-9-]+)(?:\s*,([^)]*))?\)/g)) {
    if (!definedVars.has(match[1]) && match[2] === undefined) {
      missingCssVars.push(`${rel}: ${match[1]}`);
    }
  }
}

const uncontrolledPageBg = [];
const pageBgPattern = /background(?:-color)?\s*:\s*[^;\n{}]*#(?:fff(?:fff)?|000(?:000)?)(?![0-9a-fA-F])/i;
if (fs.existsSync(pagesStylesDir)) {
  const pageCssFiles = walkExt(pagesStylesDir, ".css").sort();
  for (const file of pageCssFiles) {
    const rel = path.relative(root, file).replace(/\\/g, "/");
    const lines = fs.readFileSync(file, "utf8").split(/\r?\n/);
    for (let i = 0; i < lines.length; i += 1) {
      if (pageBgPattern.test(lines[i])) {
        uncontrolledPageBg.push(`${rel}:${i + 1}: ${lines[i].trim()}`);
      }
    }
  }
}

const rustFiles = walkExt(rustDesktopSrc, ".rs").sort();
const libPath = path.join(rustDesktopSrc, "lib.rs");
let handlerMatch = null;
if (fs.existsSync(libPath)) {
  handlerMatch = fs.readFileSync(libPath, "utf8").match(/generate_handler!\[([\s\S]*?)\]/);
}
if (!handlerMatch) {
  for (const file of rustFiles) {
    const match = fs.readFileSync(file, "utf8").match(/generate_handler!\[([\s\S]*?)\]/);
    if (match) {
      handlerMatch = match;
      break;
    }
  }
}
if (!handlerMatch) {
  throw new Error("Could not find generate_handler![] in crates/dbcanon-desktop/src/**/*.rs");
}
const registered = new Set(handlerMatch[1].match(/[a-z_][a-z0-9_]*/g) ?? []);

const unregistered = [];
for (const file of rustFiles) {
  const rel = path.relative(rustDesktopSrc, file).replace(/\\/g, "/");
  const text = fs.readFileSync(file, "utf8");
  for (const match of text.matchAll(/#\[tauri::command\]\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z_][a-z0-9_]*)/g)) {
    if (!registered.has(match[1])) {
      unregistered.push(`${rel}: ${match[1]}`);
    }
  }
}

const missingInvoke = [];
for (const file of walkExt(desktopSrc, ".ts")) {
  const text = fs.readFileSync(file, "utf8");
  for (const match of text.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_][a-z0-9_]*)"/g)) {
    if (!registered.has(match[1])) {
      missingInvoke.push(`${path.relative(root, file).replace(/\\/g, "/")}: ${match[1]}`);
    }
  }
}

const i18nFiles = [];
if (fs.existsSync(i18nFile)) i18nFiles.push(i18nFile);
i18nFiles.push(...walkExt(i18nDir, ".ts").sort());

const zhPii = [];
let hasTemplatePlaceholder = false;
let hasFormatter = false;
for (const file of i18nFiles) {
  const rel = path.relative(root, file).replace(/\\/g, "/");
  const text = fs.readFileSync(file, "utf8");
  const lines = text.split(/\r?\n/);
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (line.includes("PII") && /[\u4e00-\u9fff]/.test(line)) {
      zhPii.push(`${rel}:${i + 1}`);
    }
  }
  if (/\{\d+\}/.test(text)) hasTemplatePlaceholder = true;
  if (text.includes("function formatTemplate")) hasFormatter = true;
}

const failures = [];
if (missingCssVars.length) failures.push(`Undefined CSS variables: ${missingCssVars.join(", ")}`);
if (uncontrolledPageBg.length) {
  failures.push(`Uncontrolled #fff/#ffffff/#000/#000000 background in styles/pages/*.css: ${uncontrolledPageBg.join(", ")}`);
}
if (importantCount > MAX_CSS_IMPORTANT_COUNT) {
  failures.push(`CSS !important count ${importantCount} exceeds ratchet limit ${MAX_CSS_IMPORTANT_COUNT} (only allowed to decrease)`);
}
if (unregistered.length) failures.push(`Unregistered Tauri commands: ${unregistered.join(", ")}`);
if (missingInvoke.length) failures.push(`Missing invoked commands in generate_handler![]: ${missingInvoke.join(", ")}`);
if (zhPii.length) failures.push(`Chinese PII jargon found at: ${zhPii.join(", ")}`);
if (hasTemplatePlaceholder && !hasFormatter) failures.push("Found {0} placeholders without formatTemplate() in i18n");

if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}

console.log(
  `Checked ${cssFiles.length} CSS files (${importantCount}/${MAX_CSS_IMPORTANT_COUNT} !important), ${registered.size} Tauri commands, and ${i18nFiles.length} i18n files: all frontend invariants passed.`,
);
