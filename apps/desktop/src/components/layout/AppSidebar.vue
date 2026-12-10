<script setup lang="ts">
import { computed, ref } from "vue";
import { driverLabel, endpointLabel, type ConnectionProfile } from "../../lib/connections";

const props = defineProps<{
  profiles: ConnectionProfile[];
  activeProfileId: string | null;
  queryActive: boolean;
  projectLabel: string;
}>();

const emit = defineEmits<{
  "new-connection": [];
  "edit-connection": [profileId: string];
  "activate-connection": [profileId: string];
  "duplicate-connection": [profileId: string];
  "remove-connection": [profileId: string];
  "open-connection-settings": [];
  query: [];
}>();

const search = ref("");
const confirmRemoveId = ref<string | null>(null);

const filtered = computed(() => {
  const term = search.value.trim().toLowerCase();
  if (!term) return props.profiles;
  return props.profiles.filter((profile) => {
    const haystack = `${profile.name} ${driverLabel(profile.form.driver)} ${endpointLabel(profile.form)}`.toLowerCase();
    return haystack.includes(term);
  });
});

function statusClass(profile: ConnectionProfile): string {
  if (profile.lastStatus === "已加载") return profile.id === props.activeProfileId ? "live" : "";
  if (profile.lastStatus === "读取失败" || profile.lastStatus === "打开失败") return "failed";
  return "";
}

function requestRemove(profileId: string): void {
  confirmRemoveId.value = profileId;
}

function confirmRemove(profileId: string): void {
  confirmRemoveId.value = null;
  emit("remove-connection", profileId);
}
</script>

<template>
  <aside class="sidebar-pane">
    <div class="sidebar-head">
      <div class="sidebar-brand">
        <div class="brand"><span class="brand-mark">D</span> dbcanon</div>
        <span class="eyebrow">只读治理</span>
      </div>
      <input v-model="search" class="input sidebar-search" type="text" placeholder="搜索连接" aria-label="搜索连接" />
      <div class="sidebar-section-head">
        <span>连接</span>
        <button type="button" class="btn link" @click="emit('new-connection')">新建</button>
      </div>
    </div>

    <div v-if="filtered.length" class="conn-list">
      <div v-for="profile in filtered" :key="profile.id" class="conn-row" :class="{ active: profile.id === activeProfileId }">
        <button
          type="button"
          class="conn-main"
          :aria-current="profile.id === activeProfileId ? 'page' : undefined"
          @click="emit('activate-connection', profile.id)"
        >
          <span class="conn-dot" :class="statusClass(profile)"></span>
          <span class="conn-text">
            <span class="conn-name">{{ profile.name }}</span>
            <span class="conn-meta">{{ driverLabel(profile.form.driver) }} · {{ endpointLabel(profile.form) }}</span>
          </span>
          <span v-if="profile.id === activeProfileId" class="conn-flag">当前</span>
          <span v-else class="conn-meta">{{ profile.lastStatus }}</span>
        </button>
        <div class="conn-actions">
          <button type="button" class="btn link" @click.stop="emit('edit-connection', profile.id)">编辑</button>
          <button type="button" class="btn link" @click.stop="emit('duplicate-connection', profile.id)">复制</button>
          <button type="button" class="btn link" @click.stop="emit('activate-connection', profile.id)">设为当前</button>
          <template v-if="confirmRemoveId === profile.id">
            <button type="button" class="btn link danger" @click.stop="confirmRemove(profile.id)">确认删除</button>
            <button type="button" class="btn link" @click.stop="confirmRemoveId = null">取消</button>
          </template>
          <button v-else type="button" class="btn link danger" @click.stop="requestRemove(profile.id)">删除</button>
        </div>
      </div>
    </div>
    <div v-else class="sidebar-empty">
      <strong>{{ profiles.length ? "没有匹配的连接" : "本机还没有保存的连接" }}</strong>
      <span>{{ profiles.length ? "换个关键词再试。" : "新建一个连接，或用连接设置导入已有配置。" }}</span>
      <button type="button" class="btn primary" @click="emit('new-connection')">新建连接</button>
    </div>

    <div class="sidebar-footer-actions">
      <button type="button" class="btn" @click="emit('open-connection-settings')">连接设置</button>
      <button type="button" class="btn primary query-entry" :class="{ active: queryActive }" @click="emit('query')">查询工作台</button>
      <span class="conn-meta" :title="projectLabel">{{ projectLabel }}</span>
    </div>
  </aside>
</template>