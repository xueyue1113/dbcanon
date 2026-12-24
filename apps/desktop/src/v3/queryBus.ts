import { ref } from "vue";

export interface QueryIntent {
  sql: string;
  title?: string;
  mode?: "new-tab" | "replace-empty";
}

export const pendingSql = ref<string | null>(null);
export const pendingQueryIntent = ref<QueryIntent | null>(null);

export function useQueryPreset(sql: string, title?: string): void {
  pendingSql.value = sql;
  pendingQueryIntent.value = { sql, title, mode: "new-tab" };
}
