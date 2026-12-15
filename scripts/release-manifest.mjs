import fs from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    if (key.startsWith("--")) {
      args[key.slice(2)] = argv[i + 1];
      i += 1;
    }
  }
  return args;
}

function classify(asset) {
  const lower = asset.toLowerCase();
  if (lower.endsWith("-setup.exe")) return "windows-x86_64";
  if (lower.endsWith(".nsis.zip")) return "windows-x86_64";
  if (lower.endsWith(".app.tar.gz")) {
    return /x86_64|x64|intel/.test(lower) ? "darwin-x86_64" : "darwin-aarch64";
  }
  if (lower.endsWith(".app.tar.gz.sig")) return lower.includes("x86_64") ? "darwin-x86_64" : "darwin-aarch64";
  if (lower.endsWith(".appimage.tar.gz") || lower.endsWith(".appimage")) return "linux-x86_64";
  return null;
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  const dir = args.dir || "release-artifacts";
  const version = String(args.version || process.env.VERSION || "").trim();
  const baseUrl = String(
    args["base-url"] || process.env.RELEASE_BASE_URL || "https://github.com/xueyue1113/dbcanon/releases/download",
  ).replace(/\/+$/, "");
  const out = args.out || path.join(dir, "latest.json");
  if (!version) {
    console.error("release-manifest: --version is required");
    process.exit(2);
  }
  const files = fs.readdirSync(dir).filter((name) => fs.statSync(path.join(dir, name)).isFile());
  const platforms = {};
  for (const file of files.sort()) {
    if (!file.toLowerCase().endsWith(".sig")) continue;
    const asset = file.slice(0, -4);
    if (!files.includes(asset)) continue;
    const key = classify(asset);
    if (!key) continue;
    if (key === "windows-x86_64" && platforms[key] && asset.toLowerCase().endsWith(".nsis.zip")) continue;
    const signature = fs.readFileSync(path.join(dir, file), "utf8").trim();
    platforms[key] = {
      signature,
      url: `${baseUrl}/v${version}/${encodeURIComponent(asset)}`,
    };
  }
  const keys = Object.keys(platforms);
  if (keys.length === 0) {
    console.error(`release-manifest: no updater signatures found in ${dir}`);
    process.exit(1);
  }
  const manifest = {
    version,
    notes: args.notes || process.env.RELEASE_NOTES || `dbcanon v${version}`,
    pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
    platforms,
  };
  fs.writeFileSync(out, JSON.stringify(manifest, null, 2) + "\n");
  console.log(`release-manifest: wrote ${out} (${keys.join(", ")})`);
}

main();
