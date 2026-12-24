import { getCurrentScope, nextTick, onScopeDispose, watch, type Ref } from "vue";

export interface ModalOptions {
  open: Ref<boolean>;
  onClose: () => void;
  container: Ref<HTMLElement | null>;
  busy?: Ref<boolean>;
  dirty?: () => boolean;
  confirmDiscard?: () => boolean;
}

export interface ModalController {
  close: () => void;
  closeFromOverlay: () => void;
  focusFirst: () => void;
  isTop: () => boolean;
}

interface ModalEntry {
  id: number;
  onClose: () => void;
  container: Ref<HTMLElement | null>;
  busy?: Ref<boolean>;
  dirty?: () => boolean;
  confirmDiscard?: () => boolean;
  trigger: HTMLElement | null;
}

const FOCUSABLE = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(",");

const stack: ModalEntry[] = [];
let sequence = 0;
let listening = false;

function focusableIn(root: HTMLElement | null): HTMLElement[] {
  if (!root) return [];
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (item) =>
      !item.hasAttribute("hidden") &&
      item.getAttribute("aria-hidden") !== "true" &&
      item.getAttribute("tabindex") !== "-1",
  );
}

function focusRoot(root: HTMLElement): void {
  if (!root.hasAttribute("tabindex")) root.setAttribute("tabindex", "-1");
  root.focus();
}

function focusFirstOf(entry: ModalEntry): void {
  const root = entry.container.value;
  if (!root) return;
  const [first] = focusableIn(root);
  if (first) first.focus();
  else focusRoot(root);
}

function topEntry(): ModalEntry | null {
  return stack.length > 0 ? stack[stack.length - 1] : null;
}

export function hasOpenModal(): boolean {
  return stack.length > 0;
}

export function modalStackDepth(): number {
  return stack.length;
}

function requestClose(entry: ModalEntry): void {
  if (entry.busy?.value) return;
  entry.onClose();
}

function requestOverlayClose(entry: ModalEntry): void {
  if (entry.busy?.value) return;
  if (entry.dirty?.()) {
    if (entry.confirmDiscard?.() === true) entry.onClose();
    return;
  }
  entry.onClose();
}

function trapTab(event: KeyboardEvent, root: HTMLElement): void {
  const items = focusableIn(root);
  if (items.length === 0) {
    event.preventDefault();
    focusRoot(root);
    return;
  }
  const active = document.activeElement as HTMLElement | null;
  const index = active ? items.indexOf(active) : -1;
  const first = items[0];
  const last = items[items.length - 1];
  if (index < 0) {
    event.preventDefault();
    (event.shiftKey ? last : first).focus();
    return;
  }
  if (event.shiftKey && index === 0) {
    event.preventDefault();
    last.focus();
    return;
  }
  if (!event.shiftKey && index === items.length - 1) {
    event.preventDefault();
    first.focus();
  }
}

interface DismissableEntry {
  id: number;
  active: () => boolean;
  onDismiss: () => void;
  priority: number;
}

const dismissables: DismissableEntry[] = [];

function topDismissable(): DismissableEntry | null {
  let best: DismissableEntry | null = null;
  for (const item of dismissables) {
    if (!item.active()) continue;
    if (!best || item.priority >= best.priority) best = item;
  }
  return best;
}

function onKeydown(event: KeyboardEvent): void {
  const entry = topEntry();
  if (!entry) {
    if (event.key === "Escape" && !event.defaultPrevented) {
      const target = topDismissable();
      if (target) {
        event.preventDefault();
        target.onDismiss();
      }
    }
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    requestClose(entry);
    return;
  }
  if (event.key !== "Tab" || event.defaultPrevented) return;
  const root = entry.container.value;
  if (!root) return;
  trapTab(event, root);
}

function listen(): void {
  if (listening) return;
  listening = true;
  window.addEventListener("keydown", onKeydown);
}

function unlisten(): void {
  if (!listening || stack.length > 0 || dismissables.length > 0) return;
  listening = false;
  window.removeEventListener("keydown", onKeydown);
}

export function registerDismissable(options: {
  active: () => boolean;
  onDismiss: () => void;
  priority?: number;
}): () => void {
  const entry: DismissableEntry = {
    id: (sequence += 1),
    active: options.active,
    onDismiss: options.onDismiss,
    priority: options.priority ?? 10,
  };
  dismissables.push(entry);
  listen();
  const stop = (): void => {
    const idx = dismissables.findIndex((item) => item.id === entry.id);
    if (idx >= 0) dismissables.splice(idx, 1);
    unlisten();
  };
  if (getCurrentScope()) onScopeDispose(stop);
  return stop;
}

function push(entry: ModalEntry): void {
  if (stack.some((item) => item.id === entry.id)) return;
  entry.trigger = (document.activeElement as HTMLElement | null) ?? null;
  stack.push(entry);
  listen();
  void nextTick(() => focusFirstOf(entry));
}

function remove(entry: ModalEntry): void {
  const index = stack.findIndex((item) => item.id === entry.id);
  if (index < 0) return;
  stack.splice(index, 1);
  unlisten();
  const trigger = entry.trigger;
  entry.trigger = null;
  if (trigger?.isConnected) trigger.focus();
}

export function useModal(options: ModalOptions): ModalController {
  const entry: ModalEntry = {
    id: (sequence += 1),
    onClose: options.onClose,
    container: options.container,
    busy: options.busy,
    dirty: options.dirty,
    confirmDiscard: options.confirmDiscard,
    trigger: null,
  };

  const stop = watch(
    options.open,
    (open) => {
      if (open) push(entry);
      else remove(entry);
    },
    { immediate: true, flush: "post" },
  );

  if (getCurrentScope()) {
    onScopeDispose(() => {
      stop();
      remove(entry);
    });
  }

  return {
    close: () => requestClose(entry),
    closeFromOverlay: () => requestOverlayClose(entry),
    focusFirst: () => focusFirstOf(entry),
    isTop: () => topEntry() === entry,
  };
}
