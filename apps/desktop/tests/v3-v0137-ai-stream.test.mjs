import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const __dirname = dirname(fileURLToPath(import.meta.url));
const srcRoot = resolve(__dirname, "../src");
const read = (rel) => readFileSync(resolve(srcRoot, rel), "utf8");

test("v0.1.37 studio API exports cancel, stream listener, and backend readonly types", () => {
  const studioApi = read("v3/api/studio.ts");
  const aiApi = read("v3/api/ai.ts");
  assert.ok(studioApi.includes('request_id?: string;'));
  assert.ok(studioApi.includes('stream?: boolean;'));
  assert.ok(studioApi.includes('readonly_verified?: boolean;'));
  assert.ok(studioApi.includes('sql_warning?: string | null;'));
  assert.ok(studioApi.includes('export interface AiStudioStreamEvent'));
  assert.ok(studioApi.includes('export interface AiCancelView'));
  assert.ok(studioApi.includes('export function aiCancelRequest(requestId: string): Promise<AiCancelView>'));
  assert.ok(studioApi.includes('invoke<AiCancelView>("ai_cancel_request", { requestId })'));
  assert.ok(studioApi.includes('export async function listenAiStudioStream'));
  assert.ok(studioApi.includes('"plugin:event|listen"'));
  assert.ok(studioApi.includes('"ai-studio-stream"'));
  assert.ok(studioApi.includes('"plugin:event|unlisten"'));
  assert.ok(aiApi.includes('readonly_verified?: boolean;'));
  assert.ok(aiApi.includes('readonly_warning?: string | null;'));
});

test("v0.1.37 AiWorkspacePage wires real streaming, cancel, readonly guardrails, and persona", () => {
  const aiVue = read("v3/AiWorkspacePage.vue");
  assert.ok(aiVue.includes("listenAiStudioStream("));
  assert.ok(aiVue.includes("request_id: reqId"));
  assert.ok(aiVue.includes("stream: true"));
  assert.ok(aiVue.includes('ev.kind === "delta"'));
  assert.ok(aiVue.includes("placeholder.content += ev.delta"));
  assert.ok(aiVue.includes("readonlyVerified: Boolean(res.readonly_verified)"));
  assert.ok(!aiVue.includes("readonlyVerified: true"));
  assert.ok(aiVue.includes("res.sql_warning"));
  assert.ok(aiVue.includes('t("studioSqlBlockedHint")'));
  assert.ok(aiVue.includes('t("studioSqlUnverified")'));
  assert.ok(aiVue.includes("aiCancelRequest(reqId)"));
  assert.ok(aiVue.includes("isCanceledError(message)"));
  assert.ok(aiVue.includes("msg.stopped = true"));
  assert.ok(aiVue.includes("onUnmounted("));
  assert.ok(aiVue.includes("ai-stream-cursor"));
  assert.ok(!aiVue.includes("!important"));
  assert.ok(aiVue.includes("STUDIO_PERSONAS.some((p) => p.id === payload.persona)"));
  assert.ok(aiVue.includes("activeSession.value.persona = payload.persona as StudioPersonaId"));
});

test("v0.1.37 studio i18n includes matched zh/en streaming and guardrail keys", () => {
  const studioI18n = read("v3/i18n/studio.ts");
  for (const key of [
    "studioStoppedNotice",
    "studioStreamingStatus",
    "studioSqlBlockedHint",
    "studioSqlUnverified",
  ]) {
    const matches = studioI18n.match(new RegExp(`\\b${key}:`, "g")) ?? [];
    assert.equal(matches.length, 2, `Expected zh and en entries for ${key}`);
  }
});

test("v0.1.37 stream listener safely handles Tauri v2 event shape and missing window", () => {
  const studioApi = read("v3/api/studio.ts");
  assert.ok(studioApi.includes('if (typeof window === "undefined") return () => {};'));
  assert.ok(studioApi.includes("if (!internals?.invoke || !internals.transformCallback) return () => {};"));
  assert.ok(studioApi.includes("internals.unregisterCallback?.(handlerId)"));
});
