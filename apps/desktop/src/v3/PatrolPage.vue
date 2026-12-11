<script setup lang="ts">
import { ref } from "vue";
import Icon from "./Icon.vue";
import { runScan, state, t } from "./state";

const planOpen = ref(false);
</script>

<template>
  <div class="canvas-container reading-narrow">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("patrolTitle") }}</h1>
        <p class="page-subtitle">{{ t("patrolDesc") }}</p>
      </div>
      <div class="title-actions">
        <button class="btn btn-sm" @click="planOpen = true">{{ t("patrolPlan") }}</button>
        <button class="btn btn-sm btn-primary" @click="runScan()">{{ t("patrolRun") }}</button>
      </div>
    </div>

    <div class="policy-strip">
      <span class="section-note">{{ t("patrolToggle") }}</span>
      <span class="gov-switch" style="opacity: 0.6">
        <span class="switch-track"><span class="switch-thumb"></span></span>
        <span>{{ t("patrolOff") }}</span>
      </span>
      <span class="policy-sep">·</span>
      <span class="section-note">{{ t("patrolNotWired") }}</span>
    </div>

    <div class="well" style="padding: 18px; margin-top: 18px">
      <div class="section-head">
        <h2 class="section-title">{{ t("patrolTimeline") }}</h2>
        <span class="badge mono">{{ t("statusOpen") }}</span>
      </div>
      <div class="archive-timeline">
        <div class="section-note" style="padding: 18px">{{ t("patrolEmptyTitle") }}</div>
        <p class="section-note">{{ t("patrolEmptyHint") }}</p>
      </div>
    </div>

    <div v-if="planOpen" class="backdrop drawer-backdrop" @click.self="planOpen = false">
      <aside class="drawer-sheet wide">
        <div class="modal-head">
          <div class="modal-title">{{ t("patrolPlan") }}</div>
          <button class="btn btn-sm" @click="planOpen = false"><Icon name="close" :size="14" /></button>
        </div>
        <div class="modal-body">
          <p class="section-note" style="margin-bottom: 12px">{{ t("patrolNotWired") }}</p>
          <div v-for="section in ['1', '2', '3']" :key="section" class="patrol-plan-section">
            <div class="section-head"><h2 class="section-title">{{ section }}</h2></div>
            <div class="setting-row" style="opacity: 0.6">
              <span class="setting-label">{{ t("patrolToggle") }}</span>
              <span class="gov-switch">
                <span class="switch-track"><span class="switch-thumb"></span></span>
              </span>
            </div>
            <div class="setting-row" style="opacity: 0.6">
              <span class="setting-label">{{ t("patrolPlan") }}</span>
              <input class="input" disabled :placeholder="t('patrolOff')" />
            </div>
          </div>
        </div>
      </aside>
    </div>
  </div>
</template>
