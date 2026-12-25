import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({
  plugins: [vue()],
  server: { port: 1420, strictPort: true, fs: { allow: ["../.."] } },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/vue") || id.includes("node_modules/@vue")) {
            return "vue-vendor";
          }
          if (id.includes("node_modules/lineage-viewer")) {
            return "lineage-viewer";
          }
          return undefined;
        },
      },
    },
  },
});
