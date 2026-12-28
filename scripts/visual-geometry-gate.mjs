import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(__dirname, "..");
const DIST_DIR = path.join(ROOT_DIR, "apps", "desktop", "dist");

const MIME_TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".ico": "image/x-icon",
};

function parseArgs(argv) {
  let outDir = path.join(os.tmpdir(), "dbcanon-visual-gate");
  let themes = ["dark", "light"];
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--out-dir" && argv[i + 1]) {
      outDir = path.resolve(argv[i + 1]);
      i += 1;
    } else if (arg.startsWith("--out-dir=")) {
      outDir = path.resolve(arg.slice("--out-dir=".length));
    } else if (arg === "--themes" && argv[i + 1]) {
      themes = argv[i + 1]
        .split(",")
        .map((v) => v.trim().toLowerCase())
        .filter((v) => v === "dark" || v === "light");
      i += 1;
    } else if (arg.startsWith("--themes=")) {
      themes = arg
        .slice("--themes=".length)
        .split(",")
        .map((v) => v.trim().toLowerCase())
        .filter((v) => v === "dark" || v === "light");
    }
  }
  if (!themes.length) {
    themes = ["dark", "light"];
  }
  return { outDir, themes };
}

function findBrowserBinary() {
  const candidates = [];
  if (process.env.CHROME_PATH) {
    candidates.push(process.env.CHROME_PATH);
  }
  if (process.platform === "win32") {
    const pf = process.env.ProgramFiles || "C:\\Program Files";
    const pf86 = process.env["ProgramFiles(x86)"] || "C:\\Program Files (x86)";
    const localApp = process.env.LOCALAPPDATA || "";
    candidates.push(
      path.join(pf, "Google", "Chrome", "Application", "chrome.exe"),
      path.join(pf86, "Google", "Chrome", "Application", "chrome.exe"),
      path.join(localApp, "Google", "Chrome", "Application", "chrome.exe"),
      path.join(pf, "Microsoft", "Edge", "Application", "msedge.exe"),
      path.join(pf86, "Microsoft", "Edge", "Application", "msedge.exe"),
      path.join(pf, "Chromium", "Application", "chrome.exe"),
    );
  } else if (process.platform === "darwin") {
    candidates.push(
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
      "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
      "/Applications/Chromium.app/Contents/MacOS/Chromium",
    );
  } else {
    candidates.push(
      "/usr/bin/google-chrome",
      "/usr/bin/google-chrome-stable",
      "/usr/bin/chromium",
      "/usr/bin/chromium-browser",
      "/usr/bin/microsoft-edge",
    );
  }
  for (const candidate of candidates) {
    if (candidate && fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return null;
}

function startStaticServer(distDir) {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      const rawUrl = (req.url || "/").split("?")[0];
      let relPath = decodeURIComponent(rawUrl);
      if (relPath === "/") {
        relPath = "/index.html";
      }
      const safePath = path.normalize(relPath).replace(/^(\.\.[/\\])+/, "");
      let filePath = path.join(distDir, safePath);
      if (!filePath.startsWith(distDir)) {
        res.writeHead(403);
        res.end("Forbidden");
        return;
      }
      if (!fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
        filePath = path.join(distDir, "index.html");
      }
      try {
        const ext = path.extname(filePath).toLowerCase();
        const data = fs.readFileSync(filePath);
        res.writeHead(200, {
          "Content-Type": MIME_TYPES[ext] || "application/octet-stream",
          "Cache-Control": "no-store",
        });
        res.end(data);
      } catch {
        res.writeHead(404);
        res.end("Not found");
      }
    });
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolve({ server, url: `http://127.0.0.1:${addr.port}` });
    });
  });
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function launchBrowser(binaryPath, userDataDir) {
  return new Promise((resolve, reject) => {
    const args = [
      "--headless=new",
      "--disable-gpu",
      "--no-sandbox",
      "--disable-dev-shm-usage",
      "--disable-extensions",
      "--window-size=1440,900",
      "--remote-debugging-port=0",
      `--user-data-dir=${userDataDir}`,
      "about:blank",
    ];
    const proc = spawn(binaryPath, args, { stdio: ["ignore", "pipe", "pipe"] });
    let stderr = "";
    let resolved = false;
    const timer = setTimeout(() => {
      if (!resolved) {
        resolved = true;
        try {
          proc.kill("SIGKILL");
        } catch {
          undefined;
        }
        reject(new Error(`Timed out waiting for DevTools URL from ${binaryPath}. stderr: ${stderr.slice(0, 400)}`));
      }
    }, 15000);
    proc.stderr.on("data", (chunk) => {
      stderr += chunk.toString("utf8");
      const match = stderr.match(/DevTools listening on (ws:\/\/[^\s\r\n]+)/);
      if (match && !resolved) {
        resolved = true;
        clearTimeout(timer);
        resolve({ proc, wsUrl: match[1] });
      }
    });
    proc.on("error", (err) => {
      if (!resolved) {
        resolved = true;
        clearTimeout(timer);
        reject(err);
      }
    });
    proc.on("exit", (code) => {
      if (!resolved) {
        resolved = true;
        clearTimeout(timer);
        reject(new Error(`Browser exited early with code ${code}. stderr: ${stderr.slice(0, 400)}`));
      }
    });
  });
}

async function getPageTargetWsUrl(browserWsUrl) {
  const parsed = new URL(browserWsUrl);
  const listUrl = `http://${parsed.host}/json/list`;
  for (let i = 0; i < 20; i += 1) {
    try {
      const resp = await fetch(listUrl);
      if (resp.ok) {
        const targets = await resp.json();
        const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
        if (page) {
          return page.webSocketDebuggerUrl;
        }
      }
    } catch {
      undefined;
    }
    await sleep(100);
  }
  const newResp = await fetch(`http://${parsed.host}/json/new?about:blank`, { method: "PUT" });
  const created = await newResp.json();
  return created.webSocketDebuggerUrl;
}

class CdpClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.ws = null;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
  }

  connect() {
    return new Promise((resolve, reject) => {
      const ws = new WebSocket(this.wsUrl);
      this.ws = ws;
      ws.addEventListener("open", () => resolve());
      ws.addEventListener("error", (err) => reject(err));
      ws.addEventListener("message", (event) => {
        let msg;
        try {
          msg = JSON.parse(String(event.data));
        } catch {
          return;
        }
        if (typeof msg.id === "number" && this.pending.has(msg.id)) {
          const entry = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          if (msg.error) {
            entry.reject(new Error(msg.error.message || JSON.stringify(msg.error)));
          } else {
            entry.resolve(msg.result);
          }
          return;
        }
        if (msg.method && this.listeners.has(msg.method)) {
          for (const cb of this.listeners.get(msg.method)) {
            cb(msg.params || {});
          }
        }
      });
    });
  }

  on(method, cb) {
    if (!this.listeners.has(method)) {
      this.listeners.set(method, []);
    }
    this.listeners.get(method).push(cb);
  }

  send(method, params = {}) {
    const id = this.nextId;
    this.nextId += 1;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  async eval(expression) {
    const res = await this.send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (res.exceptionDetails) {
      const desc = res.exceptionDetails.exception?.description || res.exceptionDetails.text || "Eval error";
      throw new Error(desc);
    }
    return res.result?.value;
  }

  async capturePng(filePath) {
    const res = await this.send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(filePath, Buffer.from(res.data, "base64"));
  }

  close() {
    if (this.ws) {
      try {
        this.ws.close();
      } catch {
        undefined;
      }
      this.ws = null;
    }
  }
}

function buildMockInitScript(theme) {
  return `(() => {
    const PROJECT_ROOT = "E:/synthetic-warehouse/ecommerce-erp";
    const CONN_ID = "conn-syn-prod";
    const SCANNED_AT = new Date(Date.now() - 2 * 3600 * 1000).toISOString();
    const LAYERS = ["ods", "dwd", "dws", "ads", "dim"];
    const DOMAINS = [
      "erp", "ecc", "trd", "shp", "fin", "crm", "inv", "wms",
      "prc", "sup", "mkt", "pay", "ref", "tax", "log", "prd",
      "sku", "usr", "chn", "ord", "bil", "svc",
    ];
    const SPECIAL_TABLES = [
      "ods_ecc_bseg",
      "ods_erp_order_header",
      "ods_erp_order_item",
      "dwd_trd_sales_detail",
      "dwd_fin_journal_entry",
      "dws_shp_metrics_d",
      "dws_trd_gmv_daily",
      "ads_fin_revenue_d",
      "ads_mkt_funnel_d",
      "dim_prd_sku",
      "dim_usr_account",
      "ods_wms_stock_move",
      "ods_pay_settlement",
      "dwd_crm_ticket_detail",
    ];
    const TABLE_ENTITIES = [
      "header", "item", "detail", "summary", "ledger", "snapshot",
      "event", "metric", "balance", "mapping", "status", "history",
      "audit", "quota", "alloc", "charge", "payout", "refund",
    ];
    const COL_TYPES = ["varchar(64)", "bigint", "decimal(18,2)", "timestamp", "integer", "varchar(255)", "boolean", "date"];
    const COL_NAMES_POOL = [
      "id", "tenant_id", "org_code", "company_code", "doc_no", "line_no",
      "posting_date", "created_at", "updated_at", "created_by", "currency_code",
      "amount_local", "amount_usd", "tax_amount", "discount_amount", "qty",
      "unit_price", "sku_code", "warehouse_code", "customer_id", "supplier_id",
      "channel_code", "order_status", "pay_status", "shipment_no", "tracking_no",
      "country_code", "region_code", "fiscal_year", "fiscal_period", "account_no",
      "cost_center", "profit_center", "debit_credit", "clearing_doc", "ref_key",
      "email_hash", "phone_masked", "remark", "source_system",
    ];

    const tables = [];
    const usedNames = new Set();

    function pushTable(name, kind, colCount) {
      if (usedNames.has(name)) return;
      usedNames.add(name);
      const parts = name.split("_");
      const layer = parts[0] || "ods";
      const domain = parts[1] || "core";
      const prefix = layer + "_" + domain;
      const missingCount = Math.max(0, Math.floor(colCount * 0.22));
      const confirmedCount = Math.max(0, colCount - missingCount);
      const issueCount = tables.length % 3 === 0 ? 1 + (tables.length % 4) : 0;
      tables.push({
        name,
        schema: layer,
        kind,
        comment: kind === "view" ? "Analytics view for " + domain + " reporting" : "Enterprise " + domain.toUpperCase() + " dataset",
        prefix,
        column_count: colCount,
        confirmed_count: confirmedCount,
        missing_count: missingCount,
        issue_count: issueCount,
        security_level: tables.length % 7 === 0 ? "L3" : tables.length % 5 === 0 ? "L2" : "L1",
        owner: tables.length % 4 === 0 ? "data-platform" : "finance-analytics",
        domain,
        tags: [layer, domain],
        pii_confirmed_count: tables.length % 9 === 0 ? 2 : 0,
        pii_suspected_count: tables.length % 11 === 0 ? 1 : 0,
      });
    }

    pushTable("ods_ecc_bseg", "table", 240);
    for (let i = 1; i < SPECIAL_TABLES.length; i += 1) {
      pushTable(SPECIAL_TABLES[i], "table", 32);
    }
    for (let i = 0; i < 7; i += 1) {
      pushTable("ads_" + DOMAINS[i % DOMAINS.length] + "_exec_report_v" + (i + 1), "view", 18);
    }
    let idx = 0;
    while (tables.length < 630) {
      const layer = LAYERS[idx % LAYERS.length];
      const domain = DOMAINS[Math.floor(idx / LAYERS.length) % DOMAINS.length];
      const entity = TABLE_ENTITIES[idx % TABLE_ENTITIES.length];
      const seq = String(Math.floor(idx / 10) + 1).padStart(2, "0");
      pushTable(layer + "_" + domain + "_" + entity + "_" + seq, "table", 20);
      idx += 1;
    }

    const TARGET_TOTAL_COLS = 15834;
    let currentCols = tables.reduce((acc, t) => acc + t.column_count, 0);
    let adjustIdx = 14;
    while (currentCols !== TARGET_TOTAL_COLS && adjustIdx < tables.length) {
      const t = tables[adjustIdx];
      if (t.name !== "ods_ecc_bseg" && t.kind === "table") {
        const diff = TARGET_TOTAL_COLS - currentCols;
        const delta = diff > 0 ? Math.min(diff, 25) : Math.max(diff, -Math.max(0, t.column_count - 6));
        if (delta !== 0) {
          t.column_count += delta;
          t.missing_count = Math.max(0, Math.floor(t.column_count * 0.22));
          t.confirmed_count = Math.max(0, t.column_count - t.missing_count);
          currentCols += delta;
        }
      }
      adjustIdx += 1;
      if (adjustIdx >= tables.length && currentCols !== TARGET_TOTAL_COLS) {
        adjustIdx = 14;
      }
    }

    const tableMap = new Map(tables.map((t) => [t.name, t]));
    const totalFields = tables.reduce((acc, t) => acc + t.column_count, 0);
    const totalConfirmed = tables.reduce((acc, t) => acc + t.confirmed_count, 0);
    const totalViews = tables.filter((t) => t.kind === "view").length;
    const totalTables = tables.length - totalViews;

    function buildColumnsForTable(tbl) {
      const cols = [];
      for (let i = 0; i < tbl.column_count; i += 1) {
        const baseName = COL_NAMES_POOL[i % COL_NAMES_POOL.length];
        const colName = i < COL_NAMES_POOL.length ? baseName : baseName + "_" + String(i + 1).padStart(3, "0");
        const missing = i >= tbl.confirmed_count;
        const isPii = baseName === "email_hash" || baseName === "phone_masked";
        cols.push({
          table: tbl.name,
          schema: tbl.schema,
          table_kind: tbl.kind,
          name: colName,
          data_type: COL_TYPES[i % COL_TYPES.length],
          nullable: i !== 0,
          primary_key: i === 0,
          unique: i === 0,
          source_comment: missing ? null : "Business attribute " + colName + " on " + tbl.name,
          comment_source: missing ? null : "catalog",
          concept_id: missing ? null : "c_" + baseName,
          concept_name: missing ? null : baseName.replace(/_/g, " "),
          status: missing ? "missing" : "confirmed",
          draft_state: missing && i % 3 === 0 ? "pending" : "none",
          draft_comment: missing && i % 3 === 0 ? "Suggested definition for " + colName : null,
          confirmed_note: missing ? null : "Verified enterprise glossary term",
          meaning: missing ? "" : "Canonical " + colName.replace(/_/g, " ") + " field",
          missing,
          security_level: isPii ? "L3" : "L1",
          pii_state: isPii ? "suspected" : null,
          pii_category: isPii ? "contact" : null,
          mask_policy: isPii ? "hash" : "none",
        });
      }
      return cols;
    }

    const ISSUE_GROUPS = [];
    for (let i = 0; i < 420; i += 1) {
      const colName = COL_NAMES_POOL[i % COL_NAMES_POOL.length] + (i >= COL_NAMES_POOL.length ? "_" + i : "");
      const bucket = i < 95 ? "conflict" : i < 210 ? "prefill" : i < 320 ? "suggest" : "none";
      const tA = tables[i % tables.length].name;
      const tB = tables[(i + 17) % tables.length].name;
      ISSUE_GROUPS.push({
        key: colName,
        name: colName,
        column: colName,
        facet: bucket,
        table_count: 2 + (i % 9),
        field_count: 3 + (i % 14),
        meanings: bucket === "conflict" ? 2 + (i % 2) : 1,
        caliber: bucket === "conflict" ? "divergent" : "aligned",
        suggestion: "Standardized " + colName.replace(/_/g, " ") + " definition",
        translation_pending: i % 5 === 0,
        status: bucket === "conflict" ? "conflict" : bucket === "prefill" ? "prefill" : bucket === "suggest" ? "suggest" : "none",
        draft: {
          state: bucket === "prefill" ? "pending" : bucket === "conflict" ? "conflict" : "none",
          rule: "enterprise_standard_v1",
          comment: "Canonical " + colName.replace(/_/g, " "),
          prefill: bucket === "prefill",
          needs_translation: false,
        },
        meaning_forms: bucket === "conflict"
          ? [
              { forms: ["Local currency " + colName.replace(/_/g, " ")], fields: 2 + (i % 5) },
              { forms: ["Reporting currency " + colName.replace(/_/g, " ")], fields: 1 + (i % 4) },
            ]
          : [{ forms: ["Standard " + colName.replace(/_/g, " ")], fields: 3 + (i % 8) }],
        members: [
          { table: tA, column: colName, comment: "Definition A for " + colName, state: bucket, status: bucket, prefill: bucket === "prefill", concept_id: "c_" + colName, evidence: [{ kind: "catalog", summary: "DDL comment from " + tA }] },
          { table: tB, column: colName, comment: "Definition B for " + colName, state: bucket, status: bucket, prefill: bucket === "prefill", concept_id: "c_" + colName, evidence: [{ kind: "sql", summary: "Used in ETL transform for " + tB }] },
        ],
      });
    }

    const RECENT_LIST = SPECIAL_TABLES.slice(0, 14);
    try {
      localStorage.setItem("dbcanon.v3.connection", CONN_ID);
      localStorage.setItem("dbcanon.v3.recent", JSON.stringify(RECENT_LIST));
      localStorage.setItem("dbcanon.v3.railCollapsed", "0");
      localStorage.setItem(
        "dbcanon.v3.preferences",
        JSON.stringify({
          lang: "zh",
          theme: ${JSON.stringify(theme)},
          density: "comfort",
          prefs: {
            railWidth: 236,
            triageLeft: 520,
            drawerWidth: 540,
            semanticLeft: 440,
            navGroup: "prefix",
            accent: "emerald",
            startSurface: "overview",
            autoUpdateCheck: false,
            autoScan: false,
          },
        }),
      );
    } catch {
      undefined;
    }

    const CONNECTION_RECORD = {
      id: CONN_ID,
      name: "syn-warehouse-prod",
      type_key: "postgres",
      host: "127.0.0.1",
      port: 5432,
      database: "enterprise_dw",
      username: "readonly_gov",
      sqlite_path: null,
      sql_directory: null,
      project_root: PROJECT_ROOT,
      last_scanned_at: SCANNED_AT,
    };

    const LINEAGE_GRAPH = {
      schema_version: "1.0",
      id: "lg-syn-001",
      name: "Order-to-Revenue Lineage",
      created_at: SCANNED_AT,
      updated_at: SCANNED_AT,
      analysis_run_id: "run-syn-001",
      files: [{ file_id: "f1", name: "ads_fin_revenue_d.sql", sha256: "abc123", chars: 1420, kind: "sql", parser: "sql_ast" }],
      nodes: [
        { id: "n1", kind: "table", name: "ods_erp_order_header", display_name: "ods_erp_order_header", schema: "ods", description: "ERP order headers", fields: [{ id: "f1_1", name: "order_id", data_type: "bigint", description: "Order ID", origin: "parsed" }, { id: "f1_2", name: "amount_usd", data_type: "decimal(18,2)", description: "Order amount", origin: "parsed" }], evidence_refs: [] },
        { id: "n2", kind: "table", name: "ods_ecc_bseg", display_name: "ods_ecc_bseg", schema: "ods", description: "Accounting document segment", fields: [{ id: "f2_1", name: "doc_no", data_type: "varchar(64)", description: "Document number", origin: "parsed" }, { id: "f2_2", name: "amount_local", data_type: "decimal(18,2)", description: "Local amount", origin: "parsed" }], evidence_refs: [] },
        { id: "n3", kind: "table", name: "dwd_trd_sales_detail", display_name: "dwd_trd_sales_detail", schema: "dwd", description: "Trade sales fact detail", fields: [{ id: "f3_1", name: "order_id", data_type: "bigint", description: "Order ID", origin: "parsed" }, { id: "f3_2", name: "net_amount", data_type: "decimal(18,2)", description: "Net sales amount", origin: "parsed" }], evidence_refs: [] },
        { id: "n4", kind: "table", name: "dws_shp_metrics_d", display_name: "dws_shp_metrics_d", schema: "dws", description: "Daily shipment metrics", fields: [{ id: "f4_1", name: "shipment_no", data_type: "varchar(64)", description: "Shipment ID", origin: "parsed" }], evidence_refs: [] },
        { id: "n5", kind: "view", name: "ads_fin_revenue_d", display_name: "ads_fin_revenue_d", schema: "ads", description: "Daily recognized revenue", fields: [{ id: "f5_1", name: "revenue_usd", data_type: "decimal(18,2)", description: "Revenue USD", origin: "parsed" }], evidence_refs: [] },
      ],
      edges: [
        { id: "e1", source_node_id: "n1", target_node_id: "n3", source_field_id: "f1_1", target_field_id: "f3_1", relation_type: "transform", transform_type: "passthrough", expression: "o.order_id", evidence_type: "parser_ast", evidence_refs: [], source_expression: "o.order_id", parser_name: "sql_ast", parser_version: "1.0", ai_model: null, analysis_run_id: "run-syn-001", verification_status: "parsed", inference_reason: null, confidence_level: "high", created_at: SCANNED_AT, reviewed_by: null, reviewed_at: null, review_note: null },
        { id: "e2", source_node_id: "n2", target_node_id: "n3", source_field_id: "f2_2", target_field_id: "f3_2", relation_type: "aggregate", transform_type: "aggregate", expression: "SUM(b.amount_local)", evidence_type: "parser_ast", evidence_refs: [], source_expression: "SUM(b.amount_local)", parser_name: "sql_ast", parser_version: "1.0", ai_model: null, analysis_run_id: "run-syn-001", verification_status: "accepted", inference_reason: null, confidence_level: "high", created_at: SCANNED_AT, reviewed_by: "architect", reviewed_at: SCANNED_AT, review_note: null },
        { id: "e3", source_node_id: "n3", target_node_id: "n5", source_field_id: "f3_2", target_field_id: "f5_1", relation_type: "aggregate", transform_type: "aggregate", expression: "SUM(s.net_amount)", evidence_type: "parser_ast", evidence_refs: [], source_expression: "SUM(s.net_amount)", parser_name: "sql_ast", parser_version: "1.0", ai_model: null, analysis_run_id: "run-syn-001", verification_status: "parsed", inference_reason: null, confidence_level: "high", created_at: SCANNED_AT, reviewed_by: null, reviewed_at: null, review_note: null },
        { id: "e4", source_node_id: "n1", target_node_id: "n4", source_field_id: null, target_field_id: null, relation_type: "join", transform_type: "unknown", expression: null, evidence_type: "ai_inference", evidence_refs: [], source_expression: null, parser_name: null, parser_version: null, ai_model: null, analysis_run_id: "run-syn-001", verification_status: "review_required", inference_reason: "Shared order_id join key", confidence_level: "medium", created_at: SCANNED_AT, reviewed_by: null, reviewed_at: null, review_note: null },
      ],
      issues: [],
      quality: { files_total: 1, files_parsed: 1, files_unparsed: 0, edges_parsed: 2, edges_inferred: 1, edges_review_required: 1, edges_rejected: 0, issues_count: 0, conflicts: 0, ambiguities: 0, coverage_note: "100% SQL parsed" },
      status: "saved",
      kb_ref: null,
    };

    const LEDGER_POINTS = Array.from({ length: 12 }, (_, i) => ({
      id: "pt-" + i,
      created_at: new Date(Date.now() - (11 - i) * 86400000 * 3).toISOString(),
      starred: i === 11,
      change_total: 12 + (i % 7),
      issue_count: Math.max(40, 120 - i * 6),
      tables: totalTables,
      views: totalViews,
      columns: totalFields,
      documented_columns: Math.round(totalConfirmed * (0.78 + i * 0.02)),
      comment_coverage_pct: Number((62 + i * 1.4).toFixed(1)),
      missing_columns: totalFields - totalConfirmed,
      missing_tables: 18 - i,
      missing_views: 1,
      conflicts: Math.max(12, 95 - i * 5),
      open_issues: Math.max(80, 420 - i * 10),
      estimated: false,
    }));

    const GOVERNANCE_AUDIT = {
      total_tables: tables.length,
      governed_tables: 412,
      security_levels: { l1: 310, l2: 185, l3: 92, l4: 18, unclassified: 25 },
      confirmed_pii_columns: 48,
      suspected_pii_columns: 27,
      dismissed_pii_columns: 11,
      unconfirmed_pii: [
        { table: "ods_erp_order_header", column: "email_hash", category: "contact", mask_policy: "hash" },
        { table: "dim_usr_account", column: "phone_masked", category: "contact", mask_policy: "mask" },
      ],
      unowned_sensitive_tables: ["ods_ecc_bseg", "ods_pay_settlement"],
      stale_tables: [],
      stale_columns: [],
    };

    const invoke = async (command, args = {}) => {
      const input = args.input || args || {};
      switch (command) {
        case "connection_list":
          return [CONNECTION_RECORD];
        case "connection_meta_list":
          return { [CONN_ID]: { color: "teal", env: "prod" } };
        case "connection_catalog":
          return [
            { type_key: "postgres", label: "PostgreSQL", default_port: 5432, needs_host: true, needs_file: false },
          ];
        case "project_status":
          return {
            project_root: PROJECT_ROOT,
            has_snapshot: true,
            scanned_at: SCANNED_AT,
            snapshot_bytes: 18422016,
            registry_bytes: 4921856,
            annotations_bytes: 284120,
          };
        case "patrol_ledger":
          return LEDGER_POINTS;
        case "gate_status":
          return {
            passed: false,
            metrics: {
              total_tables: totalTables,
              total_views: totalViews,
              total_columns: totalFields,
              documented_columns: totalConfirmed,
              comment_coverage_pct: Number(((totalConfirmed / totalFields) * 100).toFixed(1)),
              missing_columns: totalFields - totalConfirmed,
              missing_tables: 6,
              missing_views: 1,
              conflicts: 95,
              open_issues: 420,
              open_semantic_mismatches: 14,
              stale_days: 0,
              scanned_at: SCANNED_AT,
              unconfirmed_pii_columns: 27,
              confirmed_pii_columns: 48,
              sensitive_tables: 110,
              unowned_sensitive_tables: 2,
            },
            checks: [
              { id: "column_comment_coverage", passed: true, actual: "78.0%", required: "70.0%" },
              { id: "conflicts", passed: false, actual: "95", required: "0" },
              { id: "unconfirmed_pii", passed: false, actual: "27", required: "0" },
              { id: "snapshot_freshness", passed: true, actual: "0d", required: "7d" },
            ],
          };
        case "load_registry":
          return { ok: true, project_root: PROJECT_ROOT };
        case "catalog_overview":
          return {
            ready: true,
            message: "",
            db_type: "postgres",
            tables,
            counts: {
              tables: totalTables,
              views: totalViews,
              fields: totalFields,
              confirmed_fields: totalConfirmed,
              covered_fields: totalConfirmed,
              coverage_pct: Number(((totalConfirmed / totalFields) * 100).toFixed(1)),
              raw_comment_fields: Math.round(totalConfirmed * 0.72),
              raw_comment_coverage_pct: Number((((totalConfirmed * 0.72) / totalFields) * 100).toFixed(1)),
              issues: 420,
              drafts_pending: 115,
            },
          };
        case "catalog_fields": {
          const offset = Number(input.offset || 0);
          const limit = Number(input.limit || 50);
          const sample = buildColumnsForTable(tables[0]).slice(offset, offset + limit);
          return { total: totalFields, matched: totalFields, offset, limit, rows: sample };
        }
        case "table_detail": {
          const name = input.table || "ods_ecc_bseg";
          const tbl = tableMap.get(name) || tables[0];
          return {
            table: tbl,
            columns: buildColumnsForTable(tbl),
            related: [
              { name: "ods_erp_order_header", kind: "table", shared: ["company_code", "doc_no"], source: "fk_inferred", direction: "upstream", columns: [{ name: "doc_no", role: "key", declared: true, meaning: "Document ID" }], decision: "accepted", strength: 0.92 },
              { name: "dwd_trd_sales_detail", kind: "table", shared: ["doc_no", "amount_local"], source: "lineage", direction: "downstream", columns: [{ name: "amount_local", role: "metric", declared: false, meaning: "Local amount" }], decision: "accepted", strength: 0.88 },
            ],
            downstream_views: ["ads_fin_revenue_d"],
            downstream_sql: [{ path: "models/ads_fin_revenue_d.sql", line: 42, snippet: "SELECT doc_no, SUM(amount_local) FROM ods_ecc_bseg GROUP BY 1" }],
            issues: tbl.issue_count > 0 ? [{ id: "iss-1", kind: "conflict", severity: "warning", summary: "Definition divergence on amount_local across 4 tables" }] : [],
            relation_ignored: 0,
            table_note: "Synthetic wide table fixture for layout and virtualization regression testing.",
          };
        }
        case "registry_summary":
          return {
            status: "ready",
            message: "",
            project_root: PROJECT_ROOT,
            db_type: "postgres",
            has_snapshot: true,
            total_fields: totalFields,
            confirmed: totalConfirmed,
            pending: totalFields - totalConfirmed,
            batchable: 115,
            must_decide: 95,
            low_count: 110,
            decision_count: 420,
            concepts_total: 420,
            mappings_total: 980,
            metrics_total: 36,
            issues_total: 420,
            actionable_total: 420,
            concept_groups: 420,
            hidden: { ambiguous_name: 12, parse_uncovered: 8, resolved: 64 },
            coverage: { covered_tables: RECENT_LIST, uncovered: [], failures: [] },
            sources: [{ name: "catalog", status: "ok", note: "630 objects scanned" }],
            ignored_groups: 0,
            ignored_fields: 0,
            snapshot: { tables: totalTables, views: totalViews, routines: 12, profiles: 630, sql_files: 48, failed_sql_files: 0 },
            group_facets: {
              all_groups: 420,
              all_fields: totalFields,
              conflict_groups: 95,
              conflict_fields: 1120,
              prefill_groups: 115,
              prefill_fields: 1480,
              suggest_groups: 110,
              suggest_fields: 920,
              none_groups: 100,
              none_fields: 640,
              ignored_groups: 0,
              ignored_fields: 0,
              confirmed_groups: 180,
              confirmed_fields: totalConfirmed,
            },
          };
        case "registry_page": {
          const facet = input.facet || input.queue || "conflict";
          const filterFn = facet === "all" ? () => true : (g) => g.facet === facet;
          const rows = ISSUE_GROUPS.filter(filterFn);
          const offset = Number(input.offset || 0);
          const limit = Number(input.limit || 200);
          return {
            view: input.view || "groups",
            total: rows.length,
            matched: rows.length,
            offset,
            limit,
            rows: rows.slice(offset, offset + limit),
          };
        }
        case "registry_detail":
          return ISSUE_GROUPS[0];
        case "registry_similar_clusters":
          return { clusters: [] };
        case "registry_similar_refs":
          return { refs: [] };
        case "governance_audit":
          return GOVERNANCE_AUDIT;
        case "governance_conflicts":
          return [{ severity: "warning", rule: "owner_missing", target: "ods_ecc_bseg", detail: "Sensitive L3 table lacks assigned owner" }];
        case "governance_audit_log":
          return { pii_ignore: [], audit_log: [{ action: "confirm_pii", affected_count: 12, summary: "Verified contact fields", actor: "dpo", timestamp: SCANNED_AT }] };
        case "get_governance_scorecard":
          return {
            overall_score: 79,
            grade: "B",
            dimensions: [
              { id: "coverage", score: 78, weight: 0.35, summary: "12350/15834 documented" },
              { id: "consistency", score: 72, weight: 0.25, summary: "95 conflict groups" },
              { id: "security", score: 84, weight: 0.25, summary: "48 PII confirmed" },
              { id: "freshness", score: 92, weight: 0.15, summary: "Scanned 2h ago" },
            ],
          };
        case "get_warehouse_audit":
          return { orphan_tables: [], wide_tables: ["ods_ecc_bseg"], empty_tables: [], bus_matrix: [] };
        case "field_standards_audit":
          return { total_fields: totalFields, compliant_fields: 12800, violations: [] };
        case "get_standards_bundle":
          return { glossary: [], codesets: [], rules: [] };
        case "enterprise_ai_readiness":
          return { score: 81, level: "ready", gaps: ["Resolve 95 conflict groups"] };
        case "enterprise_compliance_check":
          return { passed: true, checks: [], score: 88 };
        case "enterprise_finops_attribution":
          return { domains: [{ domain: "erp", cost_usd: 1240, tables: 42 }], total_usd: 8420 };
        case "enterprise_profiles_list":
          return [];
        case "export_inventory":
          return { ready: true, message: "", files: [] };
        case "export_status":
          return { ready: true, artifacts: [], last_exported_at: SCANNED_AT };
        case "ai_config_get":
          return {
            feature_enabled: true,
            kind: "openai",
            base_url: "https://api.example.invalid/v1",
            model: "gpt-4o-mini",
            has_key: true,
            key_hint: "sk-...syn",
            lineage_enabled: true,
            config_warning: null,
          };
        case "ai_requests_list":
          return { requests: [], counts: { open: 3, resolved: 12, dismissed: 1 } };
        case "lineage_list":
          return [{
            id: LINEAGE_GRAPH.id,
            name: LINEAGE_GRAPH.name,
            created_at: SCANNED_AT,
            updated_at: SCANNED_AT,
            status: "saved",
            files: LINEAGE_GRAPH.files,
            node_count: LINEAGE_GRAPH.nodes.length,
            edge_count: LINEAGE_GRAPH.edges.length,
            issue_count: 0,
            edges_parsed: 2,
            edges_inferred: 1,
            edges_review_required: 1,
            coverage_note: "100% SQL parsed",
          }];
        case "lineage_get":
        case "lineage_auto_from_catalog":
        case "lineage_ego_graph":
          return { graph: LINEAGE_GRAPH, ai_used: false, ai_error: null, ai_prompt_version: null };
        case "lineage_catalog_sql_count":
          return { view_count: 7, routine_count: 12, total: 19 };
        case "lineage_catalog_overview":
          return { nodes: LINEAGE_GRAPH.nodes, edges: LINEAGE_GRAPH.edges };
        case "lineage_staleness":
          return { id: LINEAGE_GRAPH.id, name: LINEAGE_GRAPH.name, stale: false, changed_files: [], checked_at: SCANNED_AT };
        case "semantic_report":
          return {
            status: "ready",
            summary: { total: 14, open: 14, confirmed: 32, ignored: 4 },
            rows: Array.from({ length: 14 }, (_, i) => ({
              table: tables[i].name,
              column: COL_NAMES_POOL[i % COL_NAMES_POOL.length],
              expected: "decimal(18,2)",
              actual: "varchar(64)",
              status: "open",
              severity: i % 3 === 0 ? "high" : "medium",
              summary: "Type mismatch against enterprise metric contract",
            })),
          };
        case "semantic_fields":
        case "semantic_sample_fields":
          return [];
        case "query_execute":
          return {
            columns: ["doc_no", "company_code", "posting_date", "amount_local", "currency_code"],
            rows: Array.from({ length: 25 }, (_, i) => [
              "DOC-" + String(10000 + i),
              "1000",
              "2026-12-" + String((i % 28) + 1).padStart(2, "0"),
              (1250.5 + i * 42.1).toFixed(2),
              "USD",
            ]),
            elapsed_ms: 18,
            truncated: false,
            row_count: 25,
          };
        case "query_history_list":
          return [{ id: "qh-1", sql: "SELECT doc_no, amount_local FROM ods_ecc_bseg LIMIT 25;", executed_at: SCANNED_AT, elapsed_ms: 18, row_count: 25 }];
        case "saved_sql_list":
          return [{ id: "sq-1", name: "Daily Revenue Check", sql: "SELECT * FROM ads_fin_revenue_d LIMIT 50;", updated_at: SCANNED_AT }];
        case "patrol_config_get":
          return { enabled: false, cron: "0 2 * * *", notify: false };
        case "patrol_history_list":
          return LEDGER_POINTS.slice(-5).reverse();
        case "active_waivers_list":
          return { active: [], expiring_within_7d: [], expired: [] };
        case "active_bloat_diagnostics":
          return { bloat_findings: [{ table: "ods_ecc_bseg", reason: "240 columns wide table", column_count: 240, severity: "medium" }], shadow_copies: [] };
        case "active_security_audit":
          return { extended_hits: [], quasi_identifiers: [], taint: { tainted: [], unsanitized_leaks: [], blast_radius: {} }, sql_findings: [] };
        case "remediation_resolved_list":
          return [];
        case "studio_plugins_list":
          return [];
        case "studio_storage_health":
          return { mounts: [], ok: true };
        case "studio_tool_count":
          return { count: 14 };
        case "studio_kb_search":
          return [];
        case "update_check":
          return { available: false, current: "0.1.27", latest: "0.1.27" };
        case "app_version":
          return "0.1.27";
        case "scan_progress":
          return null;
        default:
          return null;
      }
    };

    const callbacks = new Map();
    let cbSeq = 1;
    window.__TAURI_INTERNALS__ = {
      invoke,
      transformCallback: (cb) => {
        const id = cbSeq;
        cbSeq += 1;
        callbacks.set(id, cb);
        return id;
      },
      convertFileSrc: (filePath) => filePath,
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main" },
      },
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => undefined,
    };
  })();`;
}

async function waitForSelector(cdp, selector, timeoutMs = 10000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    const found = await cdp.eval(`Boolean(document.querySelector(${JSON.stringify(selector)}))`);
    if (found) return true;
    await sleep(120);
  }
  return false;
}

async function clickNav(cdp, surface) {
  const iconMap = {
    overview: "overview",
    issues: "issues",
    semantic: "semantic",
    query: "query",
    lineage: "lineage",
    patrol: "patrol",
    ai: "sparkles",
  };
  const idxMap = {
    overview: 0,
    issues: 1,
    semantic: 2,
    query: 3,
    lineage: 4,
    patrol: 5,
    ai: 6,
  };
  const targetIdx = idxMap[surface] ?? 0;
  const ok = await cdp.eval(`(() => {
    const btns = Array.from(document.querySelectorAll('.rail-nav .nav-item'));
    const btn = btns[${targetIdx}];
    if (!btn) return false;
    btn.click();
    return true;
  })()`);
  if (!ok) {
    throw new Error(`Could not find nav item for surface ${surface} (icon ${iconMap[surface]})`);
  }
  await sleep(450);
}

async function runChecksForTheme(cdp, baseUrl, theme, outDir) {
  const results = [];
  const errors = [];
  const errorListener = (params) => {
    const ex = params.exceptionDetails;
    if (ex) {
      errors.push(ex.exception?.description || ex.text || "Unknown JS error");
    }
  };
  cdp.on("Runtime.exceptionThrown", errorListener);

  const { identifier } = await cdp.send("Page.addScriptToEvaluateOnNewDocument", {
    source: buildMockInitScript(theme),
  });

  const record = (check, passed, detail) => {
    results.push({ theme, check, passed, detail });
  };

  try {
    await cdp.send("Page.navigate", { url: baseUrl });
    await waitForSelector(cdp, ".ov-page", 12000);
    await waitForSelector(cdp, ".tree-item-row", 12000);
    await sleep(600);

    await cdp.capturePng(path.join(outDir, `overview-${theme}.png`));

    const railExpanded = await cdp.eval(`(() => {
      const rows = Array.from(document.querySelectorAll('.tree-scroll .tree-item-row')).filter((el) => {
        const r = el.getBoundingClientRect();
        return r.width > 0 && r.height > 0;
      });
      if (!rows.length) return { count: 0, minH: 0, maxH: 0, bad: ['no visible .tree-item-row'], overlaps: 0 };
      let minH = Infinity;
      let maxH = 0;
      const bad = [];
      let overlaps = 0;
      const rects = rows.map((el) => ({ el, r: el.getBoundingClientRect() })).sort((a, b) => a.r.top - b.r.top);
      for (let i = 0; i < rects.length; i += 1) {
        const { el, r } = rects[i];
        minH = Math.min(minH, r.height);
        maxH = Math.max(maxH, r.height);
        if (r.height < 26 || r.height > 44) {
          bad.push((el.textContent || '').trim().slice(0, 32) + ':' + r.height.toFixed(1) + 'px');
        }
        if (i > 0 && rects[i - 1].r.bottom - r.top > 1) {
          overlaps += 1;
        }
      }
      return {
        count: rows.length,
        minH: Number(minH.toFixed(1)),
        maxH: Number(maxH.toFixed(1)),
        bad: bad.slice(0, 5),
        overlaps,
      };
    })()`);
    record(
      "SideRail Expanded (row height 26..44px)",
      railExpanded.count >= 10 && railExpanded.bad.length === 0 && railExpanded.overlaps === 0,
      `rows=${railExpanded.count} min=${railExpanded.minH}px max=${railExpanded.maxH}px overlaps=${railExpanded.overlaps}${railExpanded.bad.length ? " bad=[" + railExpanded.bad.join(", ") + "]" : ""}`,
    );

    const ovRhythm = await cdp.eval(`(() => {
      const root = document.querySelector('.ov-page');
      if (!root) return { ok: false, detail: 'missing .ov-page' };
      const children = Array.from(root.children).filter((el) => {
        const st = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        return st.display !== 'none' && st.visibility !== 'hidden' && r.height > 0 && r.width > 0;
      });
      const gaps = [];
      const bad = [];
      for (let i = 1; i < children.length; i += 1) {
        const prev = children[i - 1].getBoundingClientRect();
        const curr = children[i].getBoundingClientRect();
        const gap = Number((curr.top - prev.bottom).toFixed(1));
        gaps.push(gap);
        if (gap < 4 || gap > 32) {
          bad.push((children[i - 1].className || children[i - 1].tagName).toString().split(' ')[0] + '->' + (children[i].className || children[i].tagName).toString().split(' ')[0] + '=' + gap + 'px');
        }
      }
      return { count: children.length, gaps, bad };
    })()`);
    record(
      "Overview Card Rhythm (gaps 4..32px)",
      ovRhythm.count >= 2 && ovRhythm.bad.length === 0,
      `children=${ovRhythm.count} gaps=[${(ovRhythm.gaps || []).join(",")}]${ovRhythm.bad?.length ? " bad=[" + ovRhythm.bad.join(", ") + "]" : ""}`,
    );

    const toolbarCheck = await cdp.eval(`(() => {
      const header = document.querySelector('.top-header');
      const footer = document.querySelector('.rail-footer');
      if (!header || !footer) return { ok: false, detail: 'missing .top-header or .rail-footer' };
      const headerBtns = Array.from(header.querySelectorAll('button')).map((b) => (b.getAttribute('aria-label') || b.getAttribute('title') || b.textContent || '').trim());
      const dupInTop = headerBtns.filter((txt) => /设置|Settings|深色|浅色|Theme|快捷键|Shortcut|^\\?$/i.test(txt));
      const footerBtns = Array.from(footer.querySelectorAll('button')).map((b) => (b.getAttribute('aria-label') || b.getAttribute('title') || b.textContent || '').trim());
      const hasSettings = footerBtns.some((t) => /设置|Settings/i.test(t));
      const hasTheme = footerBtns.some((t) => /深色|浅色|主题|Theme|Light|Dark/i.test(t));
      const hasHelp = footerBtns.some((t) => t === '?' || /快捷键|Shortcut/i.test(t));
      return {
        ok: dupInTop.length === 0 && hasSettings && hasTheme && hasHelp,
        dupInTop,
        hasSettings,
        hasTheme,
        hasHelp,
        footerCount: footerBtns.length,
      };
    })()`);
    record(
      "Toolbar Consolidation (no topbar dups, footer has 3)",
      Boolean(toolbarCheck.ok),
      `dupInTop=${JSON.stringify(toolbarCheck.dupInTop)} footerSettings=${toolbarCheck.hasSettings} footerTheme=${toolbarCheck.hasTheme} footerHelp=${toolbarCheck.hasHelp}`,
    );

    const checkOverflow = async (label) => {
      const res = await cdp.eval(`(() => ({
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        overflow: document.documentElement.scrollWidth - window.innerWidth,
      }))()`);
      record(
        `No Horizontal Overflow (${label})`,
        res.scrollWidth <= res.innerWidth + 2,
        `scrollWidth=${res.scrollWidth} innerWidth=${res.innerWidth}`,
      );
    };

    await checkOverflow("Overview");

    await cdp.eval(`document.querySelector('.desktop-rail-toggle')?.click()`);
    await sleep(350);
    const collapsedCheck = await cdp.eval(`(() => {
      const rail = document.querySelector('.rail');
      if (!rail) return { ok: false, detail: 'missing .rail' };
      const railRect = rail.getBoundingClientRect();
      const hiddenTargets = ['.tree-scroll', '.tree-search-wrap', '.tree-layer-pills'];
      const stillVisible = [];
      for (const sel of hiddenTargets) {
        const el = document.querySelector(sel);
        if (!el) continue;
        const st = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        if (st.display !== 'none' && st.visibility !== 'hidden' && r.width > 1 && r.height > 1) {
          stillVisible.push(sel + '(' + Math.round(r.width) + 'x' + Math.round(r.height) + ')');
        }
      }
      const leaking = [];
      for (const el of Array.from(rail.querySelectorAll('*'))) {
        if (el.classList.contains('rail-resizer')) continue;
        const st = getComputedStyle(el);
        if (st.display === 'none' || st.visibility === 'hidden' || st.opacity === '0') continue;
        const r = el.getBoundingClientRect();
        if (r.width === 0 || r.height === 0) continue;
        if (r.right > railRect.right + 2) {
          leaking.push((el.className || el.tagName).toString().split(' ')[0] + ':' + Math.round(r.right - railRect.right) + 'px');
        }
      }
      return {
        ok: stillVisible.length === 0 && leaking.length === 0,
        railWidth: Math.round(railRect.width),
        stillVisible,
        leaking: leaking.slice(0, 6),
      };
    })()`);
    if (theme === "light") {
      await cdp.capturePng(path.join(outDir, "rail-collapsed-light.png"));
    }
    record(
      "SideRail Collapsed (hidden tree & zero leak)",
      Boolean(collapsedCheck.ok),
      `railW=${collapsedCheck.railWidth}px stillVisible=${JSON.stringify(collapsedCheck.stillVisible)} leaking=${JSON.stringify(collapsedCheck.leaking)}`,
    );

    await cdp.eval(`document.querySelector('.desktop-rail-toggle')?.click()`);
    await sleep(350);

    await cdp.eval(`(() => {
      const rows = Array.from(document.querySelectorAll('.tree-scroll .tree-item-row'));
      const target = rows.find((r) => (r.textContent || '').includes('ods_ecc_bseg')) || rows[0];
      const btn = target?.querySelector('.tree-item') || target;
      btn?.click();
    })()`);
    await waitForSelector(cdp, ".table-page-root", 6000);
    await sleep(500);
    if (theme === "dark") {
      await cdp.capturePng(path.join(outDir, "table-dark.png"));
    }
    await checkOverflow("Table");

    await clickNav(cdp, "issues");
    await waitForSelector(cdp, ".triage-item", 8000);
    await sleep(500);
    if (theme === "dark") {
      await cdp.capturePng(path.join(outDir, "issues-dark.png"));
    }
    const issuesCheck = await cdp.eval(`(() => {
      const batchHeadCount = document.querySelectorAll('.triage-batch-head').length;
      const checks = Array.from(document.querySelectorAll('.triage-item-check'));
      const visibleChecks = checks.filter((el) => {
        const st = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        return st.display !== 'none' && st.visibility !== 'hidden' && r.width > 0 && r.height > 0;
      }).length;
      const activeItem = document.querySelector('.triage-item.active');
      const borderLeftW = activeItem ? parseFloat(getComputedStyle(activeItem).borderLeftWidth) || 0 : 0;
      return {
        items: document.querySelectorAll('.triage-item').length,
        batchHeadCount,
        visibleChecks,
        borderLeftW,
        ok: batchHeadCount === 0 && visibleChecks === 0 && borderLeftW <= 2,
      };
    })()`);
    record(
      "Issues Cleanliness (no batch-head, checks hidden, border<=2px)",
      Boolean(issuesCheck.ok),
      `items=${issuesCheck.items} batchHead=${issuesCheck.batchHeadCount} visibleChecks=${issuesCheck.visibleChecks} activeBorderLeft=${issuesCheck.borderLeftW}px`,
    );
    await checkOverflow("Issues");

    await clickNav(cdp, "query");
    await sleep(500);
    await checkOverflow("Query");

    await clickNav(cdp, "lineage");
    await sleep(600);
    await checkOverflow("Lineage");

    await clickNav(cdp, "semantic");
    await sleep(500);
    await checkOverflow("Semantic");

    await clickNav(cdp, "ai");
    await waitForSelector(cdp, ".studio-page", 6000);
    await sleep(500);
    if (theme === "dark") {
      await cdp.capturePng(path.join(outDir, "ai-dark.png"));
    }
    const aiCheck = await cdp.eval(`(() => {
      const page = document.querySelector('.studio-page');
      if (!page) return { ok: false, detail: 'missing .studio-page' };
      const hasLeft = page.classList.contains('has-left') || Boolean(document.querySelector('.studio-col-left'));
      const hasRight = page.classList.contains('has-right') || Boolean(document.querySelector('.studio-col-right'));
      return { ok: !hasLeft && !hasRight, hasLeft, hasRight };
    })()`);
    record(
      "Lightweight AI Studio (sidebars collapsed by default)",
      Boolean(aiCheck.ok),
      `sessionsOpen=${aiCheck.hasLeft} contextOpen=${aiCheck.hasRight}`,
    );
    await checkOverflow("AI Studio");

    await cdp.eval(`(() => {
      const btns = Array.from(document.querySelectorAll('.rail-footer button'));
      btns[0]?.click();
    })()`);
    await sleep(400);
    await checkOverflow("Settings");
    await cdp.eval(`(() => {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    })()`);
    await sleep(200);

    record(
      "Zero Uncaught JS Errors",
      errors.length === 0,
      errors.length === 0 ? "0 errors" : errors.slice(0, 3).join(" | "),
    );
  } finally {
    await cdp.send("Page.removeScriptToEvaluateOnNewDocument", { identifier }).catch(() => undefined);
    const list = cdp.listeners.get("Runtime.exceptionThrown") || [];
    const idx = list.indexOf(errorListener);
    if (idx >= 0) list.splice(idx, 1);
  }

  return results;
}

async function main() {
  const { outDir, themes } = parseArgs(process.argv.slice(2));
  if (!fs.existsSync(path.join(DIST_DIR, "index.html"))) {
    console.error(`FAIL: Built bundle not found at ${DIST_DIR}. Run desktop build first.`);
    process.exit(1);
  }
  const browserBin = findBrowserBinary();
  if (!browserBin) {
    console.error("FAIL: No Chrome/Edge/Chromium binary found. Set CHROME_PATH environment variable.");
    process.exit(1);
  }
  fs.mkdirSync(outDir, { recursive: true });
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), "dbcanon-vgate-profile-"));
  const { server, url } = await startStaticServer(DIST_DIR);
  let browserProc = null;
  let cdp = null;

  try {
    const launched = await launchBrowser(browserBin, userDataDir);
    browserProc = launched.proc;
    const pageWsUrl = await getPageTargetWsUrl(launched.wsUrl);
    cdp = new CdpClient(pageWsUrl);
    await cdp.connect();
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 1440,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });

    const allResults = [];
    for (const theme of themes) {
      const themeResults = await runChecksForTheme(cdp, url, theme, outDir);
      allResults.push(...themeResults);
    }

    const passed = allResults.filter((r) => r.passed).length;
    const failed = allResults.length - passed;
    console.log(`\nVisual & Geometry Regression Gate (${browserBin})`);
    console.log(`Screenshots: ${outDir}\n`);
    for (const row of allResults) {
      const tag = row.passed ? "PASS" : "FAIL";
      console.log(`[${tag}] [${row.theme}] ${row.check} :: ${row.detail}`);
    }
    console.log(`\nSummary: ${passed}/${allResults.length} passed, ${failed} failed.`);
    if (failed > 0) {
      process.exitCode = 1;
    }
  } finally {
    if (cdp) cdp.close();
    if (browserProc) {
      try {
        browserProc.kill("SIGKILL");
      } catch {
        undefined;
      }
    }
    await new Promise((resolve) => server.close(resolve));
    try {
      fs.rmSync(userDataDir, { recursive: true, force: true });
    } catch {
      undefined;
    }
  }
}

main().catch((err) => {
  console.error("Visual gate fatal error:", err);
  process.exit(1);
});
