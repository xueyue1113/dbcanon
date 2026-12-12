const g = async (t, n) => {
  throw new Error("Tauri IPC is unavailable; run this workbench inside the desktop shell");
}, o = (t, n) => {
  var e;
  return (((e = window.__TAURI_INTERNALS__) == null ? void 0 : e.invoke) ?? window.__DBCANON_INVOKE__ ?? window.__GOV_INVOKE__ ?? g)(t, n);
}, a = {
  scan: "scan",
  loadRegistry: "load_registry",
  confirmConcept: "confirm_concept",
  confirmMappingsBatch: "confirm_mappings_batch",
  resolveIssue: "resolve_issue",
  publishDictionary: "publish_dictionary",
  scanChanges: "scan_changes",
  exportReport: "export_report",
  assetsGenerate: "assets_generate",
  assetsImportKb: "assets_import_kb",
  assetsLoad: "assets_load",
  contextPreview: "context_preview",
  bootstrapDemo: "bootstrap_demo",
  openPath: "open_path",
  connectionCatalog: "connection_catalog",
  connectionList: "connection_list",
  connectionSave: "connection_save",
  connectionDelete: "connection_delete",
  connectionTest: "connection_test",
  connectionTestDraft: "connection_test_draft",
  connectionImportLegacy: "connection_import_legacy",
  queryExecute: "query_execute",
  queryCancel: "query_cancel",
  queryHistoryList: "query_history_list",
  savedSqlList: "saved_sql_list",
  savedSqlSave: "saved_sql_save",
  savedSqlOpen: "saved_sql_open"
}, m = 65535;
function c(t) {
  return t.trim();
}
function i(t) {
  if (t == null) return null;
  const n = t.trim();
  return n.length > 0 ? n : null;
}
function p(t) {
  if (t == null) return null;
  const n = typeof t == "number" ? t : Number(t.trim());
  return !Number.isInteger(n) || n <= 0 || n > m ? null : n;
}
function d(t, n) {
  const e = t.driver.trim().toLowerCase(), r = e === "sqlite";
  return {
    input: {
      project_root: c(t.project_root),
      driver: e,
      sqlite_path: r ? i(t.sqlite_path) : null,
      host: r ? null : i(t.host),
      port: r ? null : p(t.port),
      database: r ? null : i(t.database),
      username: r ? null : i(t.username),
      sql_directory: i(t.sql_directory),
      connection_id: i(n ?? null),
      with_profile: !!t.with_profile
    }
  };
}
function h(t) {
  return { input: { project_root: c(t) } };
}
function q(t, n, e, r, s) {
  return {
    input: {
      project_root: c(t),
      table: c(n),
      column: c(e),
      concept_id: c(r),
      note: s === null ? null : c(s)
    }
  };
}
function b(t) {
  return { input: { project_root: c(t) } };
}
function j(t) {
  const n = t.driver.trim().toLowerCase(), e = n !== "sqlite";
  return {
    db_type: n,
    connection_name: e ? i(t.database) ?? i(t.host) ?? n : i(t.sqlite_path) ?? n,
    database: e ? i(t.database) : null,
    sqlite_path: e ? null : i(t.sqlite_path),
    host: e ? i(t.host) : null,
    port: e ? p(t.port) : null,
    username: e ? i(t.username) : null
  };
}
function l(t, n) {
  return Number.isInteger(t) && t > 0 ? t : n;
}
function D(t, n, e, r, s, u, f) {
  return {
    input: {
      execution_id: c(t),
      target: { ...n },
      sql: e,
      limits: {
        max_rows: l(r.max_rows, 200),
        timeout_seconds: l(r.timeout_seconds, 30),
        max_result_bytes: l(r.max_result_bytes, 1048576)
      },
      source: s,
      project_root: i(u),
      sql_file: i(f)
    }
  };
}
function C(t) {
  return { input: { execution_id: c(t) } };
}
function E(t, n) {
  return {
    input: {
      limit: l(t, 50),
      cursor: i(n)
    }
  };
}
function S(t) {
  return { input: { project_root: c(t) } };
}
function v(t, n, e, r, s) {
  return {
    input: {
      project_root: c(t),
      target: { ...n },
      path: i(s),
      sql: e,
      include_in_governance: !!r
    }
  };
}
function L(t, n) {
  return { input: { project_root: c(t), path: c(n) } };
}
const T = /\b(INSERT|UPDATE|DELETE|CREATE|ALTER|DROP|TRUNCATE|REPLACE|GRANT|REVOKE|ATTACH|DETACH|VACUUM|PRAGMA|BEGIN|COMMIT|ROLLBACK|KILL|CALL|EXEC|EXECUTE|COPY|LOAD|EXPORT|IMPORT|SET|SHOW|USE|WITH\s+RECURSIVE)\b/i;
function _(t) {
  const e = t.replace(new RegExp(String.raw`${"/"}${"\\"}${"*"}[\s\S]*?${"\\"}${"*"}${"/"}`, "g"), " ").split(";").map((s) => s.trim()).filter((s) => s.length > 0);
  if (!e.length) return { ok: !1, reason: "SQL 为空", statements: [] };
  if (e.length > 1) return { ok: !1, reason: "仅支持单条语句", statements: e };
  const r = e[0];
  return /^(SELECT|WITH)\b/i.test(r) ? T.test(r) ? { ok: !1, reason: "包含禁止的写入或危险语句", statements: e } : { ok: !0, reason: null, statements: [r] } : { ok: !1, reason: "仅支持只读 SELECT 或 WITH 查询", statements: e };
}
function k(t, n, e) {
  const r = n === e ? t : t.slice(n, e), s = _(r);
  if (s.ok) return s.statements[0];
  const u = _(t);
  return u.ok ? u.statements[0] : t.trim();
}
function A(t) {
  if (typeof t == "string")
    return t;
  if (t instanceof Error)
    return t.message;
  if (t !== null && typeof t == "object") {
    const n = t.message;
    if (typeof n == "string" && n.length > 0)
      return n;
    try {
      return JSON.stringify(t);
    } catch {
      return String(t);
    }
  }
  return String(t);
}
function w(t, n) {
  return {
    input: {
      kb_dir: c(t),
      out_dir: c(n)
    }
  };
}
function x(t, n, e) {
  const r = t.driver.trim().toLowerCase(), s = r === "sqlite";
  return {
    input: {
      snapshot_path: null,
      out_dir: c(n),
      driver: r,
      sqlite_path: s ? i(t.sqlite_path) : null,
      host: s ? null : i(t.host),
      port: s ? null : p(t.port),
      database: s ? null : i(t.database),
      username: s ? null : i(t.username),
      name: null,
      sql_directory: i(t.sql_directory),
      with_profile: !!t.with_profile,
      connection_id: i(e ?? null)
    }
  };
}
function y(t, n, e, r) {
  const s = t.driver.trim().toLowerCase(), u = s === "sqlite";
  return {
    input: {
      id: e && e.trim() ? e.trim() : null,
      name: c(n),
      driver: s,
      project_root: c(t.project_root),
      host: u ? null : i(t.host),
      port: u ? null : p(t.port),
      database: u ? null : i(t.database),
      username: u ? null : i(t.username),
      sqlite_path: u ? i(t.sqlite_path) : null,
      sql_directory: i(t.sql_directory),
      password: r === null ? null : r.trim() ? r : null
    }
  };
}
async function O(t, n) {
  return o(a.scan, d(t, n));
}
async function P(t) {
  return o(a.loadRegistry, h(t));
}
async function N(t, n, e, r, s) {
  return o(a.confirmConcept, q(t, n, e, r, s));
}
async function B(t) {
  return o(a.exportReport, b(t));
}
async function G(t, n, e, r) {
  const s = x(t, n, e), u = r ? { ...s.input, lang: r, targets: ["cursor", "claude", "agents"] } : s.input;
  return o(a.assetsGenerate, { input: u });
}
async function M(t) {
  return o(a.contextPreview, { input: { out_dir: t } });
}
async function H(t) {
  return o(a.bootstrapDemo, { input: { lang: t ?? "en" } });
}
async function U(t, n) {
  return o(a.confirmMappingsBatch, {
    input: { project_root: t, confirmations: n }
  });
}
async function K(t, n, e, r) {
  return o(a.resolveIssue, {
    input: { project_root: t, issue_id: n, choice: e, note: r }
  });
}
async function V(t) {
  return o(a.publishDictionary, {
    input: { project_root: t }
  });
}
async function $(t, n) {
  return o(a.scanChanges, d(t, n));
}
async function W(t, n, e) {
  return o(
    a.assetsImportKb,
    w(n, e)
  );
}
async function X(t) {
  return o(a.assetsLoad, { input: { out_dir: t } });
}
async function z(t) {
  return o(a.openPath, { input: { path: t } });
}
async function F() {
  return o(a.connectionCatalog);
}
async function J() {
  return o(a.connectionList);
}
async function Q(t, n, e, r) {
  return o(a.connectionSave, y(t, n, e, r));
}
async function Y(t) {
  return o(a.connectionDelete, { input: { connection_id: t } });
}
async function Z(t) {
  return o(a.connectionTest, { input: { connection_id: t } });
}
async function tt(t, n, e) {
  return o(a.connectionTestDraft, y(t, n, null, e));
}
async function nt(t) {
  return o(a.connectionImportLegacy, { input: { profiles: t } });
}
function et(t) {
  return o("registry_summary", {
    input: { project_root: t }
  });
}
function I(t) {
  return o("registry_page", {
    input: {
      q: "",
      offset: 0,
      limit: 50,
      deferred: [],
      lang: "zh",
      ...t
    }
  });
}
function rt(t) {
  return o("registry_detail", { input: t });
}
function ot(t, n, e = 500) {
  return I({
    project_root: t,
    view: "group_members",
    q: n,
    offset: 0,
    limit: e
  });
}
function st(t, n, e, r) {
  return o("confirm_group", {
    input: { project_root: t, column: n, meaning: e, actor: r }
  });
}
function it(t, n, e, r = 200) {
  return o("confirm_prefill_batch", {
    input: { project_root: t, facet: n, actor: e, limit: r }
  });
}
function at(t) {
  return o("undo_batch", {
    input: { project_root: t }
  });
}
async function ct(t) {
  try {
    return { ok: !0, summary: await o("registry_undo", {
      input: { project_root: t }
    }) };
  } catch (n) {
    return {
      ok: !1,
      reason: n instanceof Error ? n.message : String(n)
    };
  }
}
function ut(t) {
  if (!t) return "";
  const n = t.split(".");
  if (n.length !== 3) return t;
  const [e, r, s] = n;
  return e === "0" && r === "0" && /^\d+$/.test(s) ? `0.${s.padStart(3, "0")}` : t;
}
const lt = () => o("app_version"), pt = () => o("update_check");
async function R(t) {
  const n = {
    input: {
      execution_id: t.execution_id,
      target: t.target,
      sql: t.sql,
      limits: t.limits,
      source: t.source,
      project_root: t.project_root ?? null,
      sql_file: t.sql_file ?? null
    }
  };
  return o(a.queryExecute, n);
}
const _t = {
  execute: R,
  async cancel(t) {
    return o(a.queryCancel, C(t));
  },
  async history(t, n) {
    return o(a.queryHistoryList, E(t, n));
  },
  async savedList(t) {
    return o(a.savedSqlList, S(t));
  },
  async savedSave(t, n, e, r, s) {
    return o(
      a.savedSqlSave,
      v(t, n, e, r, s)
    );
  },
  async savedOpen(t, n) {
    return o(a.savedSqlOpen, L(t, n));
  }
};
function dt(t, n) {
  return { kind: t, message: A(n) };
}
export {
  M as A,
  X as B,
  W as C,
  K as D,
  U as E,
  N as F,
  $ as G,
  V as H,
  B as I,
  Y as J,
  Z as K,
  J as L,
  nt as M,
  ut as N,
  lt as a,
  H as b,
  pt as c,
  F as d,
  tt as e,
  Q as f,
  I as g,
  ot as h,
  o as i,
  st as j,
  it as k,
  P as l,
  ct as m,
  k as n,
  z as o,
  j as p,
  dt as q,
  et as r,
  O as s,
  _t as t,
  at as u,
  _ as v,
  D as w,
  rt as x,
  G as y,
  A as z
};
