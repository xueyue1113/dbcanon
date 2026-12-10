<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { NONE_CALIBER, type DictGroup, type DictModel } from "../../lib/dictionary";

const props = defineProps<{ workbench: any; model: DictModel; initialQuestion?: string }>();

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

const hasData = computed(() => props.model.totals.fields > 0);
const EXAMPLES = ["会员编码是什么意思", "哪些字段还没有注释", "create_time 在不同表里是什么口径"];

function lookup(question: string): { group: DictGroup; text: string } | null {
  const q = question.trim().toLowerCase();
  if (!q) return null;
  let best: DictGroup | null = null;
  let bestScore = 0;
  for (const group of props.model.groups) {
    let score = 0;
    const name = group.name.toLowerCase();
    const caliber = group.caliber.toLowerCase();
    if (name === q) score += 8;
    else if (q.includes(name) && name.length > 1) score += 5;
    else if (name.includes(q) && q.length > 1) score += 4;
    if (caliber && q.includes(caliber)) score += 3;
    if (score > bestScore) {
      bestScore = score;
      best = group;
    }
  }
  if (!best || bestScore === 0) return null;
  const caliber = best.caliber ? best.caliber : NONE_CALIBER;
  const scope = best.tableCount > 1 ? `（出现在 ${best.tableCount} 张表、共 ${best.fieldCount} 处）` : "";
  const conflict = best.status === "conflict" ? "注意：这个字段名在不同表里有不同说法，需要裁决。" : "";
  return { group: best, text: `「${best.name}」的口径是：${caliber}${scope}。${conflict}` };
}

async function submit(text: string): Promise<void> {
  const question = text.trim();
  if (!question || thinking.value) return;
  draft.value = "";
  messages.value.push({ role: "user", text: question });
  thinking.value = true;
  await nextTick();
  await Promise.resolve();
  const hit = lookup(question);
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
        <div v-if="thinking" class="ask-msg answer">
          <div class="ask-bubble ask-loading"><span class="ask-role">助手</span><p class="ask-text">正在依据字典检索…</p></div>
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
        <button type="submit" class="canon-btn primary" :disabled="thinking || !draft.trim()">发送</button>
      </form>
    </template>
  </div>
</template>
