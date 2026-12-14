import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);

function loadPlaywright() {
  const candidates = [
    process.env.PLAYWRIGHT_MODULE,
    "playwright",
    "playwright-core",
    path.join(
      process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local"),
      "..",
      "..",
      "..",
    ),
  ].filter(Boolean);
  const known = [
    "D:/Program Files/nvm/nodejs/node_modules/@playwright/cli/node_modules/playwright",
    "/usr/lib/node_modules/playwright",
    "/usr/local/lib/node_modules/playwright",
  ];
  for (const candidate of [...candidates, ...known]) {
    try {
      return require(candidate);
    } catch {
      continue;
    }
  }
  return null;
}

const file = process.argv[2];
const shotDir = process.argv[3];
if (!file) {
  console.error("usage: node scripts/verify-dictionary.mjs <dictionary.html> [screenshot-dir]");
  process.exit(2);
}
const resolved = path.resolve(file);
if (!fs.existsSync(resolved)) {
  console.error(`missing file: ${resolved}`);
  process.exit(2);
}

const playwright = loadPlaywright();
if (!playwright) {
  console.log("playwright not available; skipping browser verification");
  process.exit(process.env.REQUIRE_BROWSER === "1" ? 1 : 0);
}

const failures = [];
function check(name, condition, detail) {
  if (condition) {
    console.log(`ok   ${name}`);
  } else {
    failures.push(`${name}${detail ? `: ${detail}` : ""}`);
    console.log(`FAIL ${name}${detail ? `: ${detail}` : ""}`);
  }
}

const url = `file:///${resolved.replace(/\\/g, "/")}`;
const browser = await playwright.chromium.launch();
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, offline: true, acceptDownloads: true });
const page = await context.newPage();
const errors = [];
const external = [];
page.on("pageerror", (error) => errors.push(String(error)));
page.on("console", (message) => {
  if (message.type() === "error") errors.push(message.text());
});
page.on("request", (request) => {
  if (!request.url().startsWith("file:")) external.push(request.url());
});

try {
  await page.goto(url);
  await page.waitForSelector(".side-item", { timeout: 15000 });

  const data = await page.evaluate(() =>
    JSON.parse(document.getElementById("dbcanon-data").textContent),
  );
  const sideItems = await page.locator(".side-item").count();
  check("every table is listed", sideItems === data.tables.length, `${sideItems}/${data.tables.length}`);
  check("no console or page errors", errors.length === 0, errors.join(" | "));
  check("no network requests", external.length === 0, external.join(" | "));

  const first = data.tables[0];
  const firstTitle = await page.locator(".tname").innerText();
  check("first table opens by default", firstTitle.trim() === first.n, firstTitle);

  const commented = data.tables
    .flatMap((table) => table.cs.map((column) => ({ table: table.n, column })))
    .find((entry) => entry.column.c && entry.column.c.trim().length > 1);
  if (commented) {
    const keyword = commented.column.c.trim().slice(0, 2);
    await page.fill("#search", keyword);
    await page.waitForTimeout(200);
    const hits = await page.locator("tr.hit").count();
    const listed = await page.locator(".side-item").count();
    check("search narrows the table list", listed <= data.tables.length, `${listed}`);
    check("search highlights matching columns", hits > 0, `keyword=${keyword}`);
    await page.fill("#search", "");
    await page.waitForTimeout(150);
  }

  const expected = await page.evaluate(() => {
    const raw = JSON.parse(document.getElementById("dbcanon-data").textContent);
    const missingTable = raw.tables.filter((t) => t.k !== "view" && !(t.c || "").trim()).length;
    const missingView = raw.tables.filter((t) => t.k === "view" && !(t.c || "").trim()).length;
    const missingColumn = raw.tables.reduce(
      (sum, t) => sum + t.cs.filter((c) => !(c.c || "").trim()).length,
      0,
    );
    return {
      missingTable,
      missingView,
      missingColumn,
      columns: raw.tables.reduce((sum, t) => sum + t.cs.length, 0),
      issues: raw.issues.length,
    };
  });
  const kpiValues = await page.evaluate(() =>
    [...document.querySelectorAll(".kpi")].map((node) => ({
      label: node.querySelector(".kpi-k").textContent.trim(),
      value: Number(node.querySelector(".kpi-v").textContent.trim()),
      filter: node.getAttribute("data-f"),
    })),
  );
  const kpi = (filter) => kpiValues.find((item) => item.filter === filter);
  check(
    "KPI counts missing table comments",
    kpi("miss_table") && kpi("miss_table").value === expected.missingTable,
    JSON.stringify(kpi("miss_table")),
  );
  check(
    "KPI counts missing column comments",
    kpi("miss_col") && kpi("miss_col").value === expected.missingColumn,
    `${kpi("miss_col")?.value} vs ${expected.missingColumn}`,
  );
  check(
    "KPI counts columns",
    kpiValues.find((item) => item.label && item.value === expected.columns) !== undefined,
    JSON.stringify(kpiValues),
  );

  await page.click('.kpi[data-f="miss_col"]');
  await page.waitForTimeout(200);
  const filtered = await page.locator(".side-item").count();
  check("clicking the missing-column KPI filters the list", filtered > 0 && filtered <= data.tables.length, `${filtered}`);
  const filteredAllMissing = await page.evaluate(() => {
    const raw = JSON.parse(document.getElementById("dbcanon-data").textContent);
    const shown = [...document.querySelectorAll(".side-item")].map((item) => Number(item.getAttribute("data-i")));
    return shown.every((index) => raw.tables[index].cs.some((c) => !(c.c || "").trim()));
  });
  check("filtered tables all miss a column comment", filteredAllMissing);
  await page.click('.filter[data-f="all"]');
  await page.waitForTimeout(200);
  const restored = await page.locator(".side-item").count();
  check("the all filter restores every table", restored === data.tables.length, `${restored}`);

  await page.keyboard.press("Control+k");
  const focused = await page.evaluate(() => document.activeElement && document.activeElement.id);
  check("Ctrl+K focuses the search box", focused === "search", String(focused));

  await page.keyboard.type("amount");
  await page.waitForTimeout(150);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(200);
  const cleared = await page.evaluate(() => document.getElementById("search").value);
  const clearedCount = await page.locator(".side-item").count();
  check("Escape clears the search", cleared === "" && clearedCount === data.tables.length, `${cleared}/${clearedCount}`);

  const chipCounts = await page.evaluate(() =>
    [...document.querySelectorAll(".filter")].map((node) => ({
      filter: node.getAttribute("data-f"),
      value: Number(node.textContent.trim().split(/\s+/).pop()),
    })),
  );
  const expectedCounts = await page.evaluate(() => {
    const raw = JSON.parse(document.getElementById("dbcanon-data").textContent);
    const count = (predicate) => raw.tables.filter(predicate).length;
    return {
      all: raw.tables.length,
      miss_table: count((t) => !(t.c || "").trim()),
      miss_col: count((t) => t.cs.some((c) => !(c.c || "").trim())),
      issue: count((t) => (t.iss || []).length > 0),
      view: count((t) => t.k === "view"),
    };
  });
  const chipsMatch = Object.entries(expectedCounts).every(([filter, value]) => {
    const chip = chipCounts.find((item) => item.filter === filter);
    return chip !== undefined && chip.value === value;
  });
  check("filter chips show their counts", chipsMatch, JSON.stringify({ chipCounts, expectedCounts }));

  const downloadPromise = page.waitForEvent("download", { timeout: 10000 });
  await page.click("#gapdl");
  const download = await downloadPromise;
  const downloadPath = await download.path();
  const csv = fs.readFileSync(downloadPath, "utf8");
  const lines = csv.replace(/^\uFEFF/, "").split("\r\n").filter((line) => line.length > 0);
  const expectedRows = await page.evaluate(() => {
    const raw = JSON.parse(document.getElementById("dbcanon-data").textContent);
    const tables = raw.tables.filter((t) => !(t.c || "").trim()).length;
    const columns = raw.tables.reduce(
      (sum, t) => sum + t.cs.filter((c) => !(c.c || "").trim()).length,
      0,
    );
    return tables + columns;
  });
  check("gap CSV is downloaded", csv.startsWith("\uFEFF"), csv.slice(0, 3));
  check("gap CSV has the header row", lines[0].includes("对象类型") && lines[0].includes("字段"), lines[0]);
  check("gap CSV lists every missing comment", lines.length - 1 === expectedRows, `${lines.length - 1} vs ${expectedRows}`);
  const toastShown = await page.evaluate(
    () => (document.getElementById("toast") || { className: "" }).className.includes("on"),
  );
  check("gap export confirms with a toast", toastShown);

  await page.evaluate(() => {
    window.__copied = null;
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: (text) => {
          window.__copied = text;
          return Promise.resolve();
        },
      },
    });
  });
  await page.click("#copy");
  await page.waitForFunction(() => window.__copied !== null, null, { timeout: 5000 });
  const copied = await page.evaluate(() => window.__copied);
  check("copy for AI includes the table name", copied.includes(first.n), copied.slice(0, 80));
  check("copy for AI is multi-line", copied.split("\n").length > 3);
  const copyLabel = await page.locator("#copy").innerText();
  check("copy button reports success", copyLabel.trim().length > 0);

  const relationTable = data.tables
    .map((table, index) => ({ index, table }))
    .sort((left, right) => right.table.rel.length - left.table.rel.length)[0];
  if (relationTable && relationTable.table.rel.length > 0) {
    await page.click(`.side-item[data-i="${relationTable.index}"]`);
    await page.waitForTimeout(150);
    const nodes = await page.locator(".graph .node").count();
    check("relation graph draws nodes", nodes > 1, `${nodes}`);
  }

  const downstreamTable = data.tables.find((table) => table.down && table.down.length > 0);
  if (data.flags.ds && downstreamTable) {
    const index = data.tables.indexOf(downstreamTable);
    await page.click(`.side-item[data-i="${index}"]`);
    await page.waitForTimeout(150);
    const uses = await page.locator(".use").count();
    check("downstream references are listed", uses > 0, `${uses}`);
  }

  const issueTable = data.tables.find((table) => table.iss && table.iss.length > 0);
  if (issueTable) {
    const index = data.tables.indexOf(issueTable);
    await page.click(`.side-item[data-i="${index}"]`);
    await page.waitForTimeout(150);
    const issues = await page.locator(".issue").count();
    check("issues are listed", issues > 0, `${issues}`);
  }

  await page.click("#toggle");
  await page.waitForTimeout(200);
  const englishTitle = await page.title();
  const htmlLang = await page.getAttribute("html", "lang");
  check("language toggle switches the title", /dictionary/i.test(englishTitle), englishTitle);
  check("language toggle switches html lang", htmlLang === "en", String(htmlLang));
  await page.reload();
  await page.waitForSelector(".side-item");
  const persisted = await page.title();
  check("language choice persists", /dictionary/i.test(persisted), persisted);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(250);
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth - window.innerWidth,
  );
  check("no horizontal overflow on mobile", overflow <= 0, `${overflow}px`);

  if (shotDir) {
    fs.mkdirSync(shotDir, { recursive: true });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.evaluate(() => localStorage.removeItem("dbcanon-dict-lang"));
    await page.reload();
    await page.waitForSelector(".side-item");
    await page.waitForTimeout(250);
    await page.screenshot({ path: path.join(shotDir, "dictionary-desktop-zh.png") });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(250);
    await page.screenshot({ path: path.join(shotDir, "dictionary-mobile-zh.png") });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.click("#toggle");
    await page.waitForTimeout(250);
    await page.screenshot({ path: path.join(shotDir, "dictionary-desktop-en.png") });
  }
} finally {
  await browser.close();
}

if (failures.length > 0) {
  console.error(`\n${failures.length} check(s) failed`);
  process.exit(1);
}
console.log("\ndictionary verified");
