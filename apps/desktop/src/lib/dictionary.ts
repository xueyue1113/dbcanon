import type { Evidence } from "../types";

export type DictStatus = "confirmed" | "prefill" | "suggest" | "conflict" | "none";

export interface StatusMeta {
  label: string;
  token: string;
  mark: string;
}

export function statusMeta(status: DictStatus): StatusMeta {
  switch (status) {
    case "confirmed":
      return { label: "已确认", token: "var(--st-confirmed)", mark: "●" };
    case "prefill":
      return { label: "有依据·可预填", token: "var(--st-suggest)", mark: "●" };
    case "suggest":
      return { label: "建议", token: "var(--st-suggest)", mark: "◐" };
    case "conflict":
      return { label: "冲突", token: "var(--st-conflict)", mark: "◆" };
    default:
      return { label: "无依据", token: "var(--st-none)", mark: "○" };
  }
}

export const NONE_CALIBER = "无依据 · 源库没有注释";

function normalizeToken(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9一-龥]/g, "");
}

export function isEchoOfName(comment: string, column: string): boolean {
  const a = normalizeToken(comment);
  const b = normalizeToken(column);
  return a.length > 0 && a === b;
}

export function isLatinOnly(text: string): boolean {
  return /[a-zA-Z]/.test(text) && !(/[一-龥]/.test(text));
}
