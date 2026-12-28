import { ref } from "vue";
import { go } from "./state";

export interface AiContextPayload {
  prompt?: string;
  table?: string;
  mention?: string;
  slashCommand?: string;
  snippet?: string;
  persona?: string;
  autoSend?: boolean;
}

export const pendingAiContext = ref<AiContextPayload | null>(null);

export function askAiWithContext(payload: AiContextPayload): void {
  pendingAiContext.value = { ...payload };
  go("ai");
}

export function consumePendingAiContext(): AiContextPayload | null {
  const current = pendingAiContext.value;
  pendingAiContext.value = null;
  return current;
}

export function formatContextPrompt(payload: AiContextPayload): string {
  const parts: string[] = [];
  if (payload.slashCommand) parts.push(payload.slashCommand.trim());
  if (payload.mention) parts.push(payload.mention.trim());
  else if (payload.table) parts.push(`@table:${payload.table.trim()}`);
  if (payload.prompt) parts.push(payload.prompt.trim());
  if (payload.snippet) parts.push(`\n\`\`\`\n${payload.snippet.trim()}\n\`\`\``);
  return parts.filter(Boolean).join(" ").trim();
}
