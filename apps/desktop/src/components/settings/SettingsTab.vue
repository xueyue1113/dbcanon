<script setup lang="ts">
import { computed, ref } from "vue";
import type { WorkbenchSettings } from "../../lib/settings";
import type { ThemeMode } from "../../types";
import { driverLabel, endpointLabel, type ConnectionProfile } from "../../lib/connections";
import UpdatePanel from "./UpdatePanel.vue";

const props = defineProps<{
  settings: WorkbenchSettings;
  profiles: ConnectionProfile[];
  activeProfileId: string | null;
  projectRoot: string;
  drivers: string[];
  live: boolean;
}>();

const emit = defineEmits<{
  update: [patch: Partial<WorkbenchSettings>];
  reset: [];
  "open-connections": [];
  "activate-connection": [profileId: string];
}>();

const groups: { id: string; label: string }[] = [
  { id: "connections", label: "连接" },
  { id: "appearance", label: "外观" },
  { id: "data", label: "数据目录" },
  { id: "advanced", label: "高级" },
  { id: "about", label: "关于" },
];

const activeGroup = ref("appearance");

const themes: { value: ThemeMode; label: string }[] = [
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
  { value: "system", label: "跟随系统" },
];

const currentProfile = computed(() => props.profiles.find((item) => item.id === props.activeProfileId) ?? null);
</script>

<template>
  <div class="settings-page">
    <nav class="settings-nav" aria-label="设置分区">
      <button
        v-for="group in groups"
        :key="group.id"
        type="button"
        :class="{ active: activeGroup === group.id }"
        @click="activeGroup = group.id"
      >
        {{ group.label }}
      </button>
    </nav>

    <div class="settings-panes">
      <section v-show="activeGroup === 'connections'" class="settings-section">
        <h2>连接</h2>
        <p>连接档案保存在本机，只记录端点与凭据来源，不保存密码。</p>
        <div v-if="profiles.length" class="settings-rows">
          <div
            v-for="profile in profiles"
            :key="profile.id"
            class="settings-profile-row"
            :class="{ active: profile.id === activeProfileId }"
          >
            <span class="settings-profile-name">{{ profile.name }}</span>
            <span class="mono">{{ driverLabel(profile.form.driver) }} · {{ endpointLabel(profile.form) }}</span>
            <span v-if="profile.id === activeProfileId" class="conn-flag">当前</span>
            <button type="button" class="btn link" @click="emit('activate-connection', profile.id)">设为当前</button>
          </div>
        </div>
        <div v-else class="settings-note">本机还没有保存的连接。新建一个连接后，这里会列出档案与端点。</div>
        <div class="actions">
          <button type="button" class="btn primary" @click="emit('open-connections')">管理连接</button>
        </div>
      </section>

      <section v-show="activeGroup === 'appearance'" class="settings-section">
        <h2>外观</h2>
        <p>修改立即生效，保存在本机浏览器。</p>
        <div class="settings-rows">
          <div class="settings-row">
            <label for="ui-lang">Interface &amp; Export Language</label>
            <select
              id="ui-lang"
              class="input"
              :value="settings.lang"
              @change="emit('update', { lang: ($event.target as HTMLSelectElement).value as 'en' | 'zh' })"
            >
              <option value="en">English (Default)</option>
              <option value="zh">中文</option>
            </select>
          </div>
          <div class="settings-row">
            <label for="theme-mode">主题模式 / Theme</label>
            <select
              id="theme-mode"
              class="input"
              :value="settings.theme"
              @change="emit('update', { theme: ($event.target as HTMLSelectElement).value as ThemeMode })"
            >
              <option v-for="theme in themes" :key="theme.value" :value="theme.value">{{ theme.label }}</option>
            </select>
          </div>
          <div class="settings-row">
            <label for="table-density">表格密度</label>
            <select
              id="table-density"
              class="input"
              :value="settings.density"
              @change="emit('update', { density: ($event.target as HTMLSelectElement).value as 'compact' | 'comfortable' })"
            >
              <option value="comfortable">标准</option>
              <option value="compact">紧凑</option>
            </select>
          </div>
          <div class="settings-row">
            <span class="settings-label">表格选项</span>
            <div>
              <div class="checkbox-line">
                <input
                  id="show-confidence"
                  type="checkbox"
                  :checked="settings.showConfidence"
                  @change="emit('update', { showConfidence: ($event.target as HTMLInputElement).checked })"
                />
                <label for="show-confidence">显示置信度</label>
              </div>
              <div class="checkbox-line">
                <input
                  id="wrap-text"
                  type="checkbox"
                  :checked="settings.wrapLongText"
                  @change="emit('update', { wrapLongText: ($event.target as HTMLInputElement).checked })"
                />
                <label for="wrap-text">长文本换行</label>
              </div>
            </div>
          </div>
        </div>
        <div class="actions"><button type="button" class="btn" @click="emit('reset')">恢复默认外观</button></div>
      </section>

      <section v-show="activeGroup === 'data'" class="settings-section">
        <h2>数据目录</h2>
        <p>语义资产、字段清单和导出结果都写到项目目录下。</p>
        <div class="settings-rows">
          <div class="settings-row">
            <span class="settings-label">项目目录</span>
            <div class="path-box">{{ projectRoot || "尚未选择项目目录" }}</div>
          </div>
          <div class="settings-row">
            <span class="settings-label">当前连接</span>
            <div class="settings-note">
              <template v-if="currentProfile">{{ currentProfile.name }} · {{ endpointLabel(currentProfile.form) }}</template>
              <template v-else>尚未选择连接。连接决定读取哪个数据库。</template>
            </div>
          </div>
          <div class="settings-row">
            <span class="settings-label">SQL 来源目录</span>
            <div class="path-box">{{ currentProfile?.form.sql_directory?.trim() || "默认使用项目目录下的 queries" }}</div>
          </div>
        </div>
        <div class="actions">
          <button type="button" class="btn" @click="emit('open-connections')">打开连接设置</button>
        </div>
      </section>

      <section v-show="activeGroup === 'advanced'" class="settings-section">
        <h2>高级</h2>
        <p>这里只展示实际可用的信息，不提供尚未接入的开关。</p>
        <div class="settings-rows">
          <div class="settings-row">
            <span class="settings-label">驱动</span>
            <div>
              <div v-if="drivers.length" class="settings-rows">
                <div v-for="driver in drivers" :key="driver" class="settings-profile-row">
                  <span class="settings-profile-name">{{ driverLabel(driver) }}</span>
                  <span class="mono">{{ driver }}</span>
                  <span class="conn-flag">来自最近一次读取</span>
                </div>
              </div>
              <div v-else class="settings-note">尚未读取。执行“读取数据库结构”后，这里显示可用的数据库类型。</div>
            </div>
          </div>
          <div class="settings-row">
            <span class="settings-label">执行限额</span>
            <div class="settings-note">默认 200 行 / 30 秒 / 1 MB，可在查询工作台的工具栏调整。</div>
          </div>
        </div>
      </section>

      <section v-show="activeGroup === 'about'" class="settings-section">
        <h2>关于</h2>
        <p>dbcanon 是只读数据治理工作台与 Git 原生语义上下文层：连接数据库、读取结构、生成可交付的资产与知识库。</p>
        <div class="settings-rows">
          <div class="settings-row">
            <span class="settings-label">作者</span>
            <div class="settings-note">薛岳 · <a class="settings-mail" href="mailto:xueyue88888888@gmail.com">xueyue88888888@gmail.com</a></div>
          </div>
        </div>
        <UpdatePanel />
      </section>
    </div>
  </div>
</template>

<style scoped>
.settings-mail {
  color: var(--primary);
  text-decoration: none;
}
.settings-mail:hover {
  text-decoration: underline;
}
</style>