import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { build } from "vite";
import { Window } from "happy-dom";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const output = path.join(root, `.test-client-${process.pid}`);
const removeOutput = () => {
  try {
    fs.rmSync(output, { recursive: true, force: true });
  } catch {
    void 0;
  }
};
process.on("exit", removeOutput);
const testWindow = new Window({ url: "http://localhost/" });
process.on("beforeExit", () => {
  try {
    testWindow.happyDOM.close();
  } catch {
    void 0;
  }
});
globalThis.window = testWindow;
globalThis.document = testWindow.document;
globalThis.SVGElement = testWindow.SVGElement;
globalThis.Element = testWindow.Element;
globalThis.localStorage = testWindow.localStorage;
const vue = await import("vue");

export async function mountApp(invoke) {
  const { default: vuePlugin } = await import("@vitejs/plugin-vue");
  await build({
    configFile: false,
    plugins: [vuePlugin()],
    root,
    logLevel: "silent",
    build: {
      outDir: output,
      emptyOutDir: true,
      lib: {
        entry: path.join(root, "src/App.vue"),
        formats: ["es"],
        fileName: () => "App",
      },
      rollupOptions: {
        external: ["vue"],
        output: { inlineDynamicImports: true },
      },
    },
  });

  const window = testWindow;
  window.__TAURI_INTERNALS__ = { invoke };
  const frames = new Set();
  const globals = {
    HTMLElement: window.HTMLElement,
    HTMLInputElement: window.HTMLInputElement,
    HTMLSelectElement: window.HTMLSelectElement,
    Document: window.Document,
    ShadowRoot: window.ShadowRoot,
    Node: window.Node,
    Event: window.Event,
    KeyboardEvent: window.KeyboardEvent,
    MouseEvent: window.MouseEvent,
    requestAnimationFrame: (callback) => {
      const id = setTimeout(() => {
        frames.delete(id);
        callback(Date.now());
      }, 0);
      frames.add(id);
      return id;
    },
    cancelAnimationFrame: (id) => {
      frames.delete(id);
      clearTimeout(id);
    },
  };
  const previous = new Map();
  for (const [key, value] of Object.entries(globals)) {
    previous.set(key, globalThis[key]);
    globalThis[key] = value;
  }
  const stamp = Date.now();
  const appModule = await import(`${pathToFileURL(path.join(output, "App")).href}?v=${stamp}`);
  const host = window.document.createElement("div");
  window.document.body.appendChild(host);
  const app = vue.createApp(appModule.default);
  app.mount(host);
  await new Promise((resolve) => setTimeout(resolve, 20));
  return {
    window,
    host,
    text: () => host.textContent.replace(/\s+/g, " "),
    html: () => host.innerHTML,
    clickLabel(label) {
      const buttons = [...host.querySelectorAll("button")];
      const exact = buttons.find((item) => item.textContent.trim() === label);
      const button = exact ?? buttons.find((item) => item.textContent.trim().includes(label));
      if (!button) throw new Error(`button not found: ${label}`);
      button.click();
      return new Promise((resolve) => setTimeout(resolve, 20));
    },
    async cleanup() {
      app.unmount();
      host.remove();
      for (const id of frames) clearTimeout(id);
      frames.clear();
      for (const [key, value] of previous) {
        if (value === undefined) delete globalThis[key];
        else globalThis[key] = value;
      }
      await fs.promises.rm(output, { recursive: true, force: true }).catch(removeOutput);
    },
  };
}
