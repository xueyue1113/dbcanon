<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { tryCopyText } from "./clipboard";
import { t, toast, showToast } from "./state";

interface Token {
  text: string;
  kind: string;
}

const props = withDefaults(
  defineProps<{
    text?: string | null;
    filename?: string | null;
    maxHeight?: string;
    placeholder?: string;
  }>(),
  { text: "", filename: "", maxHeight: "", placeholder: "" },
);

const MAX_LINES = 2000;

const SQL_KEYWORDS = new Set([
  "SELECT", "FROM", "WHERE", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "ON",
  "AS", "AND", "OR", "NOT", "NULL", "IS", "IN", "EXISTS", "LIKE", "BETWEEN", "CASE", "WHEN",
  "THEN", "ELSE", "END", "GROUP", "BY", "ORDER", "HAVING", "LIMIT", "OFFSET", "UNION", "ALL",
  "DISTINCT", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "ALTER", "DROP",
  "TABLE", "VIEW", "INDEX", "COMMENT", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "DEFAULT",
  "CONSTRAINT", "UNIQUE", "CHECK", "ADD", "COLUMN", "RENAME", "TO", "WITH", "RECURSIVE", "CAST",
  "COUNT", "SUM", "AVG", "MIN", "MAX", "COALESCE", "OVER", "PARTITION", "WINDOW", "ASC", "DESC",
  "INT", "INTEGER", "BIGINT", "VARCHAR", "TEXT", "DECIMAL", "DATE", "DATETIME", "TIMESTAMP",
  "BOOLEAN", "STRING", "DOUBLE", "FLOAT", "TRUE", "FALSE",
]);

function detectLanguage(filename: string | null | undefined): string {
  const name = String(filename ?? "").toLowerCase();
  if (name.endsWith(".sql")) return "sql";
  if (name.endsWith(".md") || name.endsWith(".markdown")) return "markdown";
  if (name.endsWith(".yaml") || name.endsWith(".yml")) return "yaml";
  if (name.endsWith(".json") || name.endsWith(".jsonc")) return "json";
  if (name.endsWith(".patch") || name.endsWith(".diff") || name.includes("diff")) return "diff";
  if (name.endsWith(".csv")) return "csv";
  return "text";
}

function pushToken(tokens: Token[], text: string, kind = "plain"): void {
  if (!text) return;
  const last = tokens[tokens.length - 1];
  if (last && last.kind === kind) {
    last.text += text;
    return;
  }
  tokens.push({ text, kind });
}

function sqlTokens(line: string): Token[] {
  const tokens: Token[] = [];
  let index = 0;
  while (index < line.length) {
    const rest = line.slice(index);
    if (rest.startsWith("--")) {
      pushToken(tokens, rest, "comment");
      break;
    }
    const str = rest.match(/^'(?:''|[^'])*'?|^"(?:[^"]|"")*"?/);
    if (str) {
      pushToken(tokens, str[0], "string");
      index += str[0].length;
      continue;
    }
    const number = rest.match(/^\d+(?:\.\d+)?/);
    if (number) {
      pushToken(tokens, number[0], "number");
      index += number[0].length;
      continue;
    }
    const word = rest.match(/^[A-Za-z_][A-Za-z0-9_]*/);
    if (word) {
      pushToken(tokens, word[0], SQL_KEYWORDS.has(word[0].toUpperCase()) ? "keyword" : "plain");
      index += word[0].length;
      continue;
    }
    const punct = rest.match(/^[(),;.]+/);
    if (punct) {
      pushToken(tokens, punct[0], "punct");
      index += punct[0].length;
      continue;
    }
    pushToken(tokens, rest[0], "plain");
    index += 1;
  }
  return tokens;
}

function markdownInline(line: string): Token[] {
  const tokens: Token[] = [];
  const pattern = /`[^`]*`|\*\*[^*]+\*\*|\[[^\]]*\]\([^)]*\)/g;
  let cursor = 0;
  for (const match of line.matchAll(pattern)) {
    const at = match.index ?? 0;
    if (at > cursor) pushToken(tokens, line.slice(cursor, at), "plain");
    const value = match[0];
    if (value.startsWith("`")) pushToken(tokens, value, "string");
    else if (value.startsWith("**")) pushToken(tokens, value, "bold");
    else pushToken(tokens, value, "link");
    cursor = at + value.length;
  }
  if (cursor < line.length) pushToken(tokens, line.slice(cursor), "plain");
  return tokens;
}

function markdownTokens(line: string): Token[] {
  if (/^\s*(```|~~~)/.test(line)) return [{ text: line, kind: "meta" }];
  if (/^#{1,6}\s/.test(line)) return [{ text: line, kind: "heading" }];
  if (/^\s*>/.test(line)) return [{ text: line, kind: "comment" }];
  if (/^\s*([-*+]|\d+\.)\s/.test(line)) {
    const marker = line.match(/^(\s*(?:[-*+]|\d+\.)\s)/);
    const tokens: Token[] = [];
    if (marker) {
      pushToken(tokens, marker[1], "bullet");
      tokens.push(...markdownInline(line.slice(marker[1].length)));
      return tokens;
    }
  }
  if (/^\s*([-*_]\s*){3,}$/.test(line)) return [{ text: line, kind: "meta" }];
  return markdownInline(line);
}

function yamlTokens(line: string): Token[] {
  const tokens: Token[] = [];
  const commentAt = line.search(/(^|\s)#/);
  const body = commentAt >= 0 ? line.slice(0, commentAt) : line;
  const comment = commentAt >= 0 ? line.slice(commentAt) : "";
  const pair = body.match(/^(\s*)(-\s+)?([^:#\s][^:#]*?)(:)(.*)$/);
  if (pair) {
    if (pair[1]) pushToken(tokens, pair[1], "plain");
    if (pair[2]) pushToken(tokens, pair[2], "bullet");
    pushToken(tokens, pair[3], "key");
    pushToken(tokens, pair[4], "punct");
    if (pair[5]) {
      const value = pair[5].trim();
      if (/^(true|false|null|~)$/i.test(value)) pushToken(tokens, pair[5], "keyword");
      else if (/^['"].*['"]$/.test(value)) pushToken(tokens, pair[5], "string");
      else pushToken(tokens, pair[5], "plain");
    }
  } else {
    pushToken(tokens, body, "plain");
  }
  if (comment) pushToken(tokens, comment, "comment");
  return tokens;
}

function jsonTokens(line: string): Token[] {
  const tokens: Token[] = [];
  const pattern = /"(?:\\.|[^"\\])*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\b(?:true|false|null)\b/g;
  let cursor = 0;
  for (const match of line.matchAll(pattern)) {
    const at = match.index ?? 0;
    if (at > cursor) pushToken(tokens, line.slice(cursor, at), "punct");
    const value = match[0];
    const next = line.slice(at + value.length);
    if (value.startsWith('"') && /^\s*:/.test(next)) pushToken(tokens, value, "key");
    else if (value.startsWith('"')) pushToken(tokens, value, "string");
    else if (/^(true|false|null)$/.test(value)) pushToken(tokens, value, "keyword");
    else pushToken(tokens, value, "number");
    cursor = at + value.length;
  }
  if (cursor < line.length) pushToken(tokens, line.slice(cursor), "punct");
  return tokens;
}

function diffTokens(line: string): Token[] {
  if (/^(diff --git|index |@@|\+\+\+|---)/.test(line)) return [{ text: line, kind: "meta" }];
  if (line.startsWith("+")) return [{ text: line, kind: "added" }];
  if (line.startsWith("-")) return [{ text: line, kind: "removed" }];
  if (line.startsWith("@")) return [{ text: line, kind: "meta" }];
  return [{ text: line, kind: "plain" }];
}

function lineTokens(line: string, language: string): Token[] {
  if (language === "sql") return sqlTokens(line);
  if (language === "markdown") return markdownTokens(line);
  if (language === "yaml") return yamlTokens(line);
  if (language === "json") return jsonTokens(line);
  if (language === "diff") return diffTokens(line);
  if (language === "csv") return [{ text: line, kind: "plain" }];
  return [{ text: line, kind: "plain" }];
}

const looksLikeDiff = computed(() => {
  const text = String(props.text ?? "");
  if (!text) return false;
  return /^(diff --git |@@ -\d+|--- .+\n\+\+\+ )/m.test(text);
});

const language = computed(() => {
  const detected = detectLanguage(props.filename);
  if (detected !== "text") return detected;
  return looksLikeDiff.value ? "diff" : "text";
});
const languageLabel = computed(() => (language.value === "text" ? "" : language.value));
const rawLines = computed(() => {
  const text = String(props.text ?? "").replace(/\r\n?/g, "\n");
  if (!text) return [] as string[];
  const parts = text.split("\n");
  if (parts.length > 1 && parts[parts.length - 1] === "") parts.pop();
  return parts;
});
const totalLines = computed(() => rawLines.value.length);
const truncated = computed(() => totalLines.value > MAX_LINES);
const renderedLines = computed(() => rawLines.value.slice(0, MAX_LINES).map((line) => lineTokens(line, language.value)));
const diffLineClasses = computed(() =>
  rawLines.value.slice(0, MAX_LINES).map((line) => {
    if (language.value !== "diff") return "";
    if (/^(@@ |diff --git |index |\+\+\+ |--- )/.test(line)) return "is-diff-hunk";
    if (line.startsWith("+")) return "is-diff-add";
    if (line.startsWith("-")) return "is-diff-del";
    return "";
  }),
);
const activeLine = ref(1);
const scrollEl = ref<HTMLElement | null>(null);

function clampLine(value: number): number {
  const total = Math.max(1, Math.min(totalLines.value, MAX_LINES));
  return Math.min(total, Math.max(1, value));
}

function pageSize(): number {
  const host = scrollEl.value;
  const line = host?.querySelector(".vim-line") as HTMLElement | null;
  const height = host?.clientHeight ?? 0;
  const lineHeight = line?.offsetHeight ?? 0;
  if (!height || !lineHeight) return 20;
  return Math.max(1, Math.floor(height / lineHeight));
}

function moveLine(delta: number): void {
  activeLine.value = clampLine(activeLine.value + delta);
  void scrollActiveIntoView();
}

function jumpTop(): void {
  activeLine.value = 1;
  void scrollActiveIntoView();
}

function jumpBottom(): void {
  activeLine.value = clampLine(totalLines.value);
  void scrollActiveIntoView();
}

async function scrollActiveIntoView(): Promise<void> {
  await nextTick();
  const target = scrollEl.value?.querySelector(".vim-line.active");
  if (target && typeof target.scrollIntoView === "function") {
    target.scrollIntoView({ block: "nearest" });
  }
}

const findQuery = ref("");
const findInputEl = ref<HTMLInputElement | null>(null);
const findCursor = ref(0);
const wordWrap = ref(false);
const goToLineInput = ref("");

function jumpToLineInput(): void {
  const raw = goToLineInput.value.trim().replace(/^:/, "");
  if (!/^\d+$/.test(raw)) return;
  const num = Number(raw);
  activeLine.value = clampLine(num);
  goToLineInput.value = "";
  void scrollActiveIntoView();
}

const matchLineNumbers = computed<number[]>(() => {
  const needle = findQuery.value.trim().toLowerCase();
  if (!needle) return [];
  const hits: number[] = [];
  for (let i = 0; i < rawLines.value.length && i < MAX_LINES; i++) {
    if (rawLines.value[i].toLowerCase().includes(needle)) {
      hits.push(i + 1);
    }
  }
  return hits;
});

const matchLineSet = computed(() => new Set(matchLineNumbers.value));

function jumpMatch(delta: 1 | -1): void {
  const list = matchLineNumbers.value;
  if (!list.length) return;
  const next = (findCursor.value + delta + list.length) % list.length;
  findCursor.value = next;
  activeLine.value = list[next];
  void scrollActiveIntoView();
}

watch(findQuery, () => {
  findCursor.value = 0;
  if (matchLineNumbers.value.length) {
    activeLine.value = matchLineNumbers.value[0];
    void scrollActiveIntoView();
  }
});

async function copyAll(): Promise<void> {
  const text = String(props.text ?? "");
  if (!text) return;
  if (!(await tryCopyText(text))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function onKeydown(event: KeyboardEvent): void {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  const target = event.target as HTMLElement | null;
  if (target?.tagName === "INPUT") return;
  if (event.key === "/") {
    event.preventDefault();
    findInputEl.value?.focus();
    findInputEl.value?.select();
    return;
  }
  if (event.key === "n" && matchLineNumbers.value.length) {
    event.preventDefault();
    jumpMatch(1);
    return;
  }
  if (event.key === "N" && matchLineNumbers.value.length) {
    event.preventDefault();
    jumpMatch(-1);
    return;
  }
  if (event.key === "j" || event.key === "ArrowDown") {
    event.preventDefault();
    moveLine(1);
    return;
  }
  if (event.key === "k" || event.key === "ArrowUp") {
    event.preventDefault();
    moveLine(-1);
    return;
  }
  if (event.key === "g" || event.key === "Home") {
    event.preventDefault();
    jumpTop();
    return;
  }
  if (event.key === "G" || event.key === "End") {
    event.preventDefault();
    jumpBottom();
    return;
  }
  if (event.key === "PageDown" || event.key === " ") {
    event.preventDefault();
    moveLine(pageSize());
    return;
  }
  if (event.key === "PageUp") {
    event.preventDefault();
    moveLine(-pageSize());
  }
}

watch(
  () => [props.text, props.filename],
  () => {
    activeLine.value = 1;
    findCursor.value = 0;
  },
);
</script>

<template>
  <div
    class="vim-viewer"
    :class="{ 'is-wrap': wordWrap }"
    :style="maxHeight ? { maxHeight } : undefined"
    tabindex="0"
    role="region"
    :aria-label="filename || t('vimFilePreview')"
    @keydown="onKeydown"
  >
    <div v-if="!rawLines.length" class="vim-empty">{{ placeholder || "—" }}</div>
    <template v-else>
      <div v-if="truncated" class="vim-truncated" role="status">
        <Icon name="alert" :size="14" />
        <span class="vim-truncated-text">{{ t("vimTruncatedTitle", MAX_LINES, totalLines) }}</span>
      </div>
      <div class="vim-find-bar">
        <span class="vim-find-icon"><Icon name="search" :size="11" /></span>
        <input
          ref="findInputEl"
          v-model="findQuery"
          type="text"
          class="vim-find-input"
          :placeholder="t('vimSearchPlaceholder')"
          :aria-label="t('vimSearchPlaceholder')"
          @keydown.enter.prevent="jumpMatch($event.shiftKey ? -1 : 1)"
          @keydown.esc="if (findQuery) { $event.stopPropagation(); findQuery = ''; } else { findInputEl?.blur(); }"
        />
        <span v-if="findQuery.trim()" class="vim-find-count mono tabular">
          {{ matchLineNumbers.length ? `${findCursor + 1} / ${matchLineNumbers.length}` : t("vimSearchNoMatch") }}
        </span>
        <button
          v-if="matchLineNumbers.length"
          type="button"
          class="btn btn-sm btn-ghost vim-find-nav"
          :aria-label="t('drawerPrevCol')"
          @click="jumpMatch(-1)"
        >
          <Icon name="chevronUp" :size="11" />
        </button>
        <button
          v-if="matchLineNumbers.length"
          type="button"
          class="btn btn-sm btn-ghost vim-find-nav"
          :aria-label="t('drawerNextCol')"
          @click="jumpMatch(1)"
        >
          <Icon name="chevronDown" :size="11" />
        </button>
        <input
          v-model="goToLineInput"
          type="text"
          class="vim-goto-input mono tabular"
          :placeholder="t('vimGoToLinePlaceholder')"
          :title="t('vimGoToLineTitle')"
          :aria-label="t('vimGoToLineTitle')"
          @keydown.enter.prevent="jumpToLineInput()"
          @keydown.esc="if (goToLineInput) { $event.stopPropagation(); goToLineInput = ''; }"
        />
        <button
          type="button"
          class="btn btn-sm btn-ghost vim-wrap-btn"
          :class="{ active: wordWrap }"
          :aria-pressed="wordWrap"
          @click="wordWrap = !wordWrap"
        >
          {{ t("vimWrapToggle") }}
        </button>
      </div>
      <div ref="scrollEl" class="vim-scroll">
        <div class="vim-inner">
          <div class="vim-gutter" aria-hidden="true">
            <div
              v-for="(_, index) in renderedLines"
              :key="index"
              class="vim-ln"
              :class="{ active: index + 1 === activeLine }"
            >
              {{ index + 1 }}
            </div>
          </div>
          <div class="vim-code">
            <div
              v-for="(line, index) in renderedLines"
              :key="index"
              class="vim-line"
              :class="[diffLineClasses[index], { active: index + 1 === activeLine, 'is-match': matchLineSet.has(index + 1) }]"
              @click="activeLine = index + 1"
            >
              <template v-if="line.length">
                <span v-for="(token, tokenIndex) in line" :key="tokenIndex" class="vim-token" :class="`tok-${token.kind}`">{{
                  token.text
                }}</span>
              </template>
              <span v-else>&nbsp;</span>
            </div>
          </div>
        </div>
      </div>
      <div class="vim-status">
        <span class="vim-mode">{{ t("vimMode") }}</span>
        <span class="vim-file">{{ filename || t("vimBuffer") }}</span>
        <span v-if="languageLabel" class="vim-lang">{{ languageLabel }}</span>
        <span class="vim-pos">
          {{ t("vimPosition", activeLine, truncated ? `${MAX_LINES}+` : totalLines) }}
          <template v-if="truncated">{{ t("vimLinesTotal", totalLines) }}</template>
        </span>
        <span class="vim-keys">{{ t("vimKeysHint") }}</span>
        <button class="btn btn-sm vim-copy" type="button" :disabled="!text" @click="copyAll()">
          <Icon name="copy" :size="12" />
          <span>{{ t("vimCopy") }}</span>
        </button>
      </div>
    </template>
  </div>
</template>
