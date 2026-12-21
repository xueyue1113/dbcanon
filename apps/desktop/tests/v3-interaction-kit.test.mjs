import assert from "node:assert/strict";
import test from "node:test";
import { Window } from "happy-dom";
import { register } from "node:module";
import "./support/ts-loader.mjs";

const dirResolver = `
import { existsSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";
export function resolve(specifier, context, next) {
  if (specifier.startsWith(".") && context.parentURL?.startsWith("file:")) {
    const base = fileURLToPath(new URL(specifier, context.parentURL));
    if (existsSync(base) && statSync(base).isDirectory()) {
      const candidate = specifier + ".ts";
      if (existsSync(fileURLToPath(new URL(candidate, context.parentURL)))) return next(candidate, context);
    }
  }
  return next(specifier, context);
}
`;

register(`data:text/javascript,${encodeURIComponent(dirResolver)}`, import.meta.url);

const testWindow = new Window({ url: "http://localhost/" });
globalThis.window = testWindow;
globalThis.document = testWindow.document;
globalThis.localStorage = testWindow.localStorage;
globalThis.HTMLElement = testWindow.HTMLElement;
globalThis.Element = testWindow.Element;
globalThis.Node = testWindow.Node;
globalThis.Event = testWindow.Event;
globalThis.KeyboardEvent = testWindow.KeyboardEvent;
globalThis.MouseEvent = testWindow.MouseEvent;
globalThis.SVGElement = testWindow.SVGElement;

const { nextTick, ref } = await import("vue");
const { useModal, hasOpenModal, modalStackDepth } = await import("../src/v3/useModal.ts");
const {
  clearToast,
  pauseToast,
  resumeToast,
  runToastAction,
  showToast,
  state,
  toast,
  toastDuration,
  TOAST_ACTION_DURATION_MS,
  TOAST_DURATION_MS,
} = await import("../src/v3/state.ts");

test.after(() => {
  testWindow.happyDOM.close();
});

function press(key, init = {}) {
  const event = new testWindow.KeyboardEvent("keydown", {
    key,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  testWindow.dispatchEvent(event);
  return event;
}

async function settle() {
  await nextTick();
  await nextTick();
  await nextTick();
}

function makeModal(options = {}) {
  const open = ref(false);
  const container = ref(null);
  const busy = ref(options.busy === true);
  let closed = 0;
  let dirty = options.dirty === true;
  let confirm = options.confirm === true;
  const controller = useModal({
    open,
    container,
    busy,
    dirty: () => dirty,
    confirmDiscard: () => confirm,
    onClose: () => {
      closed += 1;
      open.value = false;
    },
  });
  const host = document.createElement("div");
  host.innerHTML = '<button type="button">first</button><button type="button">last</button>';
  document.body.appendChild(host);
  container.value = host;
  return {
    open,
    container,
    busy,
    controller,
    host,
    closed: () => closed,
    setDirty: (value) => {
      dirty = value;
    },
    setConfirm: (value) => {
      confirm = value;
    },
    buttons: () => [...host.querySelectorAll("button")],
    dispose() {
      open.value = false;
      host.remove();
    },
  };
}

test("useModal: Esc closes only the topmost modal and unwinds LIFO", async () => {
  const outer = makeModal();
  const inner = makeModal();

  outer.open.value = true;
  await settle();
  inner.open.value = true;
  await settle();
  assert.equal(modalStackDepth(), 2);
  assert.equal(hasOpenModal(), true);

  press("Escape");
  await settle();
  assert.equal(inner.closed(), 1);
  assert.equal(outer.closed(), 0);
  assert.equal(modalStackDepth(), 1);

  press("Escape");
  await settle();
  assert.equal(outer.closed(), 1);
  assert.equal(modalStackDepth(), 0);
  assert.equal(hasOpenModal(), false);

  inner.dispose();
  outer.dispose();
});

test("useModal: busy blocks Esc and overlay close", async () => {
  const modal = makeModal({ busy: true });
  modal.open.value = true;
  await settle();

  press("Escape");
  await settle();
  modal.controller.closeFromOverlay();
  await settle();
  assert.equal(modal.closed(), 0);

  modal.busy.value = false;
  press("Escape");
  await settle();
  assert.equal(modal.closed(), 1);
  modal.dispose();
});

test("useModal: dirty content only closes on overlay when discard is confirmed", async () => {
  const modal = makeModal({ dirty: true });
  modal.open.value = true;
  await settle();

  modal.controller.closeFromOverlay();
  await settle();
  assert.equal(modal.closed(), 0);

  modal.setConfirm(true);
  modal.controller.closeFromOverlay();
  await settle();
  assert.equal(modal.closed(), 1);
  modal.dispose();
});

test("useModal: focuses the first control and restores focus on close", async () => {
  const trigger = document.createElement("button");
  trigger.textContent = "open";
  document.body.appendChild(trigger);
  trigger.focus();
  assert.equal(document.activeElement, trigger);

  const modal = makeModal();
  modal.open.value = true;
  await settle();
  assert.equal(document.activeElement, modal.buttons()[0]);

  modal.open.value = false;
  await settle();
  assert.equal(document.activeElement, trigger);

  modal.dispose();
  trigger.remove();
});

test("useModal: Tab and Shift+Tab stay inside the modal", async () => {
  const modal = makeModal();
  modal.open.value = true;
  await settle();

  const [first, last] = modal.buttons();
  last.focus();
  const forward = press("Tab");
  assert.equal(forward.defaultPrevented, true);
  assert.equal(document.activeElement, first);

  const backward = press("Tab", { shiftKey: true });
  assert.equal(backward.defaultPrevented, true);
  assert.equal(document.activeElement, last);

  modal.dispose();
});

test("showToast: action toasts live 8000ms and expose tone plus label", () => {
  const delays = [];
  const originalSetTimeout = testWindow.setTimeout;
  testWindow.setTimeout = (callback, ms) => {
    delays.push(ms);
    return 1;
  };

  let undone = 0;
  showToast("已应用，可在 10 秒内撤销", {
    tone: "success",
    action: {
      label: "撤销",
      onClick: () => {
        undone += 1;
      },
    },
  });

  assert.deepEqual(delays, [TOAST_ACTION_DURATION_MS]);
  assert.equal(TOAST_ACTION_DURATION_MS, 8000);
  assert.equal(state.toast, "已应用，可在 10 秒内撤销");
  assert.equal(state.toastState.message, "已应用，可在 10 秒内撤销");
  assert.equal(state.toastState.tone, "success");
  assert.equal(state.toastState.action.label, "撤销");

  assert.equal(runToastAction(), true);
  assert.equal(undone, 1);
  assert.equal(state.toastState, null);
  assert.equal(state.toast, "");
  assert.equal(runToastAction(), false);

  testWindow.setTimeout = originalSetTimeout;
  clearToast();
});

test("toast(message) stays compatible with the simple signature", () => {
  const delays = [];
  const originalSetTimeout = testWindow.setTimeout;
  testWindow.setTimeout = (callback, ms) => {
    delays.push(ms);
    return 1;
  };

  toast("plain");
  assert.deepEqual(delays, [TOAST_DURATION_MS]);
  assert.equal(TOAST_DURATION_MS, 2600);
  assert.equal(state.toast, "plain");
  assert.equal(state.toastState.message, "plain");
  assert.equal(state.toastState.tone, "info");
  assert.equal(state.toastState.action, undefined);
  assert.equal(runToastAction(), false);

  testWindow.setTimeout = originalSetTimeout;
  clearToast();
});

test("showToast: hover pauses the dismiss timer and resume re-arms it", () => {
  const delays = [];
  const originalSetTimeout = testWindow.setTimeout;
  testWindow.setTimeout = (callback, ms) => {
    delays.push(ms);
    return 1;
  };

  showToast("hover me", { action: { label: "撤销", onClick: () => undefined } });
  assert.deepEqual(delays, [8000]);

  pauseToast();
  resumeToast();
  assert.equal(delays.length, 2);
  assert.equal(delays[1] <= 8000, true);
  assert.equal(delays[1] > 0, true);

  resumeToast();
  assert.equal(delays.length, 2);

  testWindow.setTimeout = originalSetTimeout;
  clearToast();
  assert.equal(toastDuration({}), 2600);
  assert.equal(toastDuration({ action: { label: "x", onClick: () => undefined } }), 8000);
  assert.equal(toastDuration({ duration: 1234 }), 1234);
});
