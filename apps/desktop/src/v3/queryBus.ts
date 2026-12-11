import { ref } from "vue";

export const pendingSql = ref<string | null>(null);

export function useQueryPreset(sql: string): void {
  pendingSql.value = sql;
}
