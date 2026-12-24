<script setup lang="ts">
import { computed } from "vue";

type IconPath = string | string[];

const props = withDefaults(defineProps<{ name: string; size?: number }>(), { size: 14 });

const PATHS: Record<string, IconPath> = {
  dossier: "M4 3.5h16v17H4zM8 8.5h8M8 12.5h8M8 16.5h5",
  terminal: "M3 4.5h18v15H3zM7.5 9.5l3.5 2.5-3.5 2.5M12.5 14.5h4",
  issue: "M3.5 8.5 10.5 11.4M13.5 12.6 20.5 15.5M20.5 8.5 13.5 11.4M10.5 12.6 3.5 15.5",
  patrol: "M12 4.5A7.5 7.5 0 1 0 19.5 12M17.8 14.2 19.5 11.8 21.2 14.2M9 9h6v6H9z",
  table: "M3.5 4.5h17v15h-17zM3.5 9.5h17M9.5 9.5v10",
  view: "M7 4.5c-1.5 0-2.5 1-2.5 2.5v10c0 1.5 1 2.5 2.5 2.5M17 4.5c1.5 0 2.5 1 2.5 2.5v10c0 1.5-1 2.5-2.5 2.5M9 9.5h6M9 14.5h4",
  archive: "M3.5 4.5h17v4.5h-17zM5 9v9.5h14V9M10 13.5h4",
  search: "M11 4.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM7.8 11h6.4M16 16l4.5 4.5",
  scan: "M4 6.5h6.5M4 12h6.5M4 17.5h6.5M16 5l4 14",
  export: "M3.5 6h7.5M3.5 10h5.5M3.5 14h7.5M13.5 4.5h7v15h-7zM13.5 8.5h7",
  settings: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6ZM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.2a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.2a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.2a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.2a1.7 1.7 0 0 0-1.5 1Z",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM12 2.5v2.2M12 19.3v2.2M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2.5 12h2.2M19.3 12h2.2M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6",
  moon: "M20.2 14.5A8.2 8.2 0 0 1 9.5 3.8a8.2 8.2 0 1 0 10.7 10.7Z",
  chevron: "M7 10l5 5 5-5",
  check: "M5 12.5l4.5 4.5 9.5-9.5",
  close: "M7 7l10 10M17 7 7 17",
  plus: "M12 5v14M5 12h14",
  play: "M7 5l12 7-12 7V5Z",
  copy: "M8.5 8.5h11v11h-11zM5.5 15.5H5a1.5 1.5 0 0 1-1.5-1.5V5A1.5 1.5 0 0 1 5 3.5h9A1.5 1.5 0 0 1 15.5 5v.5",
  download: "M12 4v11M7.5 11.5 12 16l4.5-4.5M5 19.5h14",
  sparkles: "M12 3.5 13.8 9l5.5 1.8-5.5 1.8L12 18.1l-1.8-5.5-5.5-1.8L10.2 9 12 3.5ZM18.5 16.5v3M17 18h3",
  lock: "M5 10.5h14v9.5H5zM8 10.5V7.5a4 4 0 0 1 8 0v3",
  link: "M10 13.5a4.5 4.5 0 0 0 6.4.4l2.3-2.3a4.5 4.5 0 0 0-6.4-6.4L11 6.5M14 10.5a4.5 4.5 0 0 0-6.4-.4l-2.3 2.3a4.5 4.5 0 0 0 6.4 6.4L13 17.5",
  pencil: "M15.5 5.5 18.5 8.5 8 19H5v-3L15.5 5.5Z",
  trash: "M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12.5h9.4L17.5 7M10 10.5v6M14 10.5v6",
  grid: "M4 4h6.5v6.5H4zM13.5 4H20v6.5h-6.5zM4 13.5h6.5V20H4zM13.5 13.5H20V20h-6.5z",
  list: "M8 6.5h12M8 12h12M8 17.5h12M4 6.5h.5M4 12h.5M4 17.5h.5",
  arrowLeft: "M14 6l-6 6 6 6",
  arrowRight: "M10 6l6 6-6 6",
  menu: "M4 7h16M4 12h16M4 17h16",
  file: "M6 3.5h8l4 4v13H6zM14 3.5v4h4",
  filter: "M5 5v14M12 5v14M19 5v14M8.5 9h7v6h-7z",
  database: "M12 3.5c4.1 0 7.5 1.3 7.5 3s-3.4 3-7.5 3-7.5-1.3-7.5-3 3.4-3 7.5-3ZM4.5 6.5v11c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3v-11M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3",
  alert: "M12 8v5M12 16v.5M12 3.8 2.8 19.5h18.4L12 3.8Z",
  dot: "M12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Z",
  semantic: "M4 5.5h3.5L14 12h6M4 12h10M4 18.5h3.5L14 12",
  publish: "M3.5 3.5h5.5L12.5 7v13.5h-9zM9 3.5V7h3.5M14 12h6.5M17.5 9.5 20 12l-2.5 2.5",
  arrowUpRight: "M7 17 17 7M8.5 7H17v8.5",
  chevronUp: "M7 14l5-5 5 5",
  chevronDown: "M7 10l5 5 5-5",
  chevronRight: "M10 7l5 5-5 5",
  barChart: "M4 20h16M7 20V11M12 20V5M17 20v-6",
  layers: "M4 5.5h16M8 10.5h3M13 10.5h3M8 15.5h3M13 15.5h3",
  minus: "M5 12h14",
  overview: "M4.5 4.5v15M8 8h12M8 12h8.5M8 16h10",
  issues: "M3.5 8.5 10.5 11.4M13.5 12.6 20.5 15.5M20.5 8.5 13.5 11.4M10.5 12.6 3.5 15.5",
  query: "M4 5.5h16M4 18.5h16M10.1 9.5a2.6 2.6 0 0 1 3.9 1c0 1.7-2.6 2.6-2.6 2.6M11.4 16.4v.2",
  lineage: "M6 3.5h12v4.5H6zM6 16h12v4.5H6zM12 8v6.5M9.5 12 12 14.5 14.5 12",
  schema: "M4 5h16M4 9.5h7M14 9.5h6M4 14h7M14 14h6M4 18.5h7M14 18.5h6",
  confirm: "M4.5 12.5 9 17M9 17 19 7M4.5 20.5h15",
  reject: "M4 12h6.5M12.5 12h2.5M7.5 7.5l9 9",
  gate: "M6 4v16M18 4v16M6 14h12M12 6.5v5M9.5 9 12 11.5l2.5-2.5",
  aiDraft: "M4 8.5h16M4 14h3.6M10.2 14h3.6M16.4 14h3.6",
  sparkle: "M4 8.5h16M4 14h3.6M10.2 14h3.6M16.4 14h3.6",
  missing: "M4 12h4M10 12h4M16 12h4",
  readonly: "M3.5 12h8M14 12h6.5M17 9.5 20.5 12 17 14.5M12.5 6.5v11",
  connection: "M4 6.5h9v11H4zM4 10.5h9M13 12h3.8M16.8 12a2.2 2.2 0 1 0 4.4 0 2.2 2.2 0 0 0-4.4 0",
  shield: "M6 3.5h6l3.5 3.5v13.5H6zM12 3.5V7h3.5M9 15.5l2 2 3.5-4.5",
  info: "M5 5.5v13M8.5 8.5h11M8.5 13h7",
  hash: "M3.5 8.5h5M3.5 15.5h5M12.5 7h8v10h-8z",
  glyphs: "M4 4.5h16v15H4zM8 8.5h3.5v3.5H8zM13.4 10.25a1.75 1.75 0 1 0 3.5 0 1.75 1.75 0 0 0-3.5 0M8 15.5h8",
};

const paths = computed<string[]>(() => {
  const found = PATHS[props.name] ?? PATHS.dot;
  return Array.isArray(found) ? found : [found];
});
</script>

<template>
  <svg
    :width="props.size"
    :height="props.size"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.4"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path v-for="(d, index) in paths" :key="index" :d="d" />
  </svg>
</template>
