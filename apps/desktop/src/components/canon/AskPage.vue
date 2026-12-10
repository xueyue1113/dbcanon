<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { registryPage, type RegistryRow } from "../../data/registry";
import { NONE_CALIBER } from "../../lib/dictionary";

const props = defineProps<{ workbench: any; initialQuestion?: string }>();

interface Message {
  role: "user" | "answer";
  text: string;
  found?: boolean;
}

const messages = ref<Message[]>([]);
const draft = ref("");
const thinking = ref(false);
const todos = ref<string[]>([]);
const scroller = ref<HTMLElement | null>(null);

const hasData = computed(() => Boolean(String(props.workbench.form.project_root ?? "").trim()));
const EXAMPLES = ["会员编码是什么意思", "哪些字段还没有注释", "create_time 在不同表里是什么口径"];

interface GroupHit {
  name: string;
  caliber: string;
  suggestion: string;
  translationPending: boolean;
  status: string;
  tableCount: number;
  fieldCount: number;
}

async function lookup(question: string): Promise<{ text: string } | null> {
  const q = question.trim();
  if (!q) return null;
  const root = String(props.workbench.form.project_root ?? "").trim();
  const candidates = [q, ...q.split(/[\s，。？?！、：:]+/)].map((item) => item.trim()).filter((item) => item.length > 1);
  let rows: RegistryRow[] = [];
  try {
    for (const candidate of candidates) {
      const page = await registryPage({ project_root: root, view: "groups", q: candidate, offset: 0, limit: 20 });
      if (page.rows.length) {
        rows = page.rows;
        break;
      }
    }
  } catch {
    return null;
  }
  if (!rows.length) return null;
  const best = rows[0];
  const name = best.name ?? "";
  const caliber = best.caliber ?? "";
  const scope = (best.table_count ?? 0) > 1 ? `（出现在 ${best.table_count} 张表、共 ${best.field_count} 处）` : "";
  const conflict = best.status === "conflict" ? "注意：这个字段名在不同表里有不同说法，需要裁决。" : "";
  const fact = caliber
    ? `「${name}」的口径是：${caliber}${scope}。${conflict}`
    : best.suggestion
      ? `「${name}」还没有定稿口径。建议：${best.suggestion}${scope}。${conflict}`
      : best.translation_pending
        ? `「${name}」的源注释是外文，待翻译，还没有可用的中文口径${scope}。${conflict}`
        : `「${name}」目前无依据 · 源库没有注释${scope}。${conflict}`;
  return { text: fact };
}

async function submit(text: string): Promise<void> {
  const question = text.trim();
  if (!question || thinking.value) return;
  draft.value = "";
  messages.value.push({ role: "user", text: question });
  thinking.value = true;
  await nextTick();
  await Promise.resolve();
  const hit = await lookup(question);
  if (hit) {
    messages.value.push({ role: "answer", text: hit.text, found: true });
  } else {
    messages.value.push({ role: "answer", text: "我不确定。这个库里我没有找到足够依据来回答，已经把这个问题放进待办，等采集到更多依据再回复你。", found: false });
    if (!todos.value.includes(question)) todos.value.push(question);
  }
  thinking.value = false;
  await nextTick();
  if (scroller.value) scroller.value.scrollTop = scroller.value.scrollHeight;
}

function askExample(example: string): void {
  void submit(example);
}

watch(
  () => props.initialQuestion,
  (value) => {
    if (value) void submit(value);
  },
  { immediate: true },
);

function removeTodo(item: string): void {
  todos.value = todos.value.filter((entry) => entry !== item);
}
</script>

<template>
  <div class="ask">
    <div v-if="!hasData" class="dict-empty">
      <div class="dict-empty-card">
        <h2>还没有可回答的数据</h2>
        <p>先连接数据源并读取结构，提问时我才能依据真实字段与口径回答，而不是凭空猜测。</p>
        <button type="button" class="canon-btn primary" @click="workbench.openConnectionDialog()">连接数据源</button>
      </div>
    </div>

    <template v-else>
      <div ref="scroller" class="ask-stream">
        <div v-if="!messages.length" class="ask-intro">
          <h2>问一句</h2>
          <p>我会依据数据字典里真实的字段名与口径回答。找不到依据时，我会诚实说「我不确定」，并把问题放进待办。</p>
          <div class="ask-examples">
            <button v-for="example in EXAMPLES" :key="example" type="button" class="ask-example" @click="askExample(example)">{{ example }}</button>
          </div>
        </div>
        <div v-for="(message, index) in messages" :key="index" class="ask-msg" :class="message.role">
          <div class="ask-bubble">
            <span class="ask-role">{{ message.role === "user" ? "你" : "助手" }}</span>
            <p class="ask-text">{{ message.text }}</p>
            <span v-if="message.role === 'answer' && message.found === false" class="ask-tag">不确定 · 已进待办</span>
            <span v-else-if="message.role === 'answer'" class="ask-tag ok">有依据</span>
          </div>
        </div>
      </div>

      <aside class="ask-todo" aria-label="待办">
        <h3 class="ask-todo-title">待办 · 待补充依据</h3>
        <ul v-if="todos.length" class="ask-todo-list">
          <li v-for="item in todos" :key="item">
            <span>{{ item }}</span>
            <button type="button" class="ask-todo-done" @click="removeTodo(item)">完成</button>
          </li>
        </ul>
        <p v-else class="ask-todo-none">没有待办。回答不了的问题会出现在这里。</p>
      </aside>

      <form class="ask-composer" @submit.prevent="submit(draft)">
        <input v-model="draft" type="text" class="ask-input" placeholder="问一句，例如：会员编码是什么意思" aria-label="提问输入" />
        <button type="submit" class="canon-btn primary" :disabled="thinking || !draft.trim()">{{ thinking ? "检索中…" : "发送" }}</button>
      </form>
    </template>
  </div>
</template>
