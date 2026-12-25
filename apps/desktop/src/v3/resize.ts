export interface DragResizeOptions {
  start: number;
  min: number;
  max: number;
  invert?: boolean;
  onMove: (value: number) => void;
  onEnd?: (value: number) => void;
}

export interface KeyboardResizeOptions {
  value: number;
  min: number;
  max: number;
  step?: number;
  invert?: boolean;
  reset?: number;
  onMove: (value: number) => void;
  onCommit?: (value: number) => void;
}

function clampResize(value: number, min: number, max: number): number {
  const hi = Math.max(min, max);
  return Math.min(hi, Math.max(min, value));
}

let activeFinish: (() => void) | null = null;

export function startHorizontalResize(event: PointerEvent, options: DragResizeOptions): void {
  activeFinish?.();
  event.preventDefault();
  const startX = event.clientX;
  const handle = event.currentTarget as HTMLElement | null;
  const prevCursor = document.body.style.cursor;
  const prevUserSelect = document.body.style.userSelect;
  let lastX = startX;
  let finished = false;
  const compute = (clientX: number): number => {
    const delta = clientX - startX;
    return clampResize(options.start + (options.invert ? -delta : delta), options.min, options.max);
  };
  document.body.style.cursor = "col-resize";
  document.body.style.userSelect = "none";
  try {
    handle?.setPointerCapture(event.pointerId);
  } catch {
    undefined;
  }
  const move = (moveEvent: PointerEvent): void => {
    lastX = moveEvent.clientX;
    options.onMove(compute(lastX));
  };
  const finish = (endEvent?: PointerEvent | Event): void => {
    if (finished) return;
    finished = true;
    if (activeFinish === finish) activeFinish = null;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", finish);
    window.removeEventListener("blur", finish);
    handle?.removeEventListener("lostpointercapture", finish);
    document.body.style.cursor = prevCursor;
    document.body.style.userSelect = prevUserSelect;
    const pointerId = endEvent && "pointerId" in endEvent ? (endEvent as PointerEvent).pointerId : event.pointerId;
    try {
      handle?.releasePointerCapture(pointerId);
    } catch {
      undefined;
    }
    const endX = endEvent && endEvent.type === "pointerup" && "clientX" in endEvent
      ? (endEvent as PointerEvent).clientX
      : lastX;
    options.onEnd?.(compute(endX));
  };
  activeFinish = finish;
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", finish);
  window.addEventListener("blur", finish);
  handle?.addEventListener("lostpointercapture", finish);
}

export function handleHorizontalResizeKey(
  event: KeyboardEvent,
  options: KeyboardResizeOptions,
): void {
  const step = options.step ?? 16;
  const grow = options.invert ? -1 : 1;
  let next: number | null = null;
  if (event.key === "ArrowLeft") {
    next = options.value - step * grow * (event.shiftKey ? 4 : 1);
  } else if (event.key === "ArrowRight") {
    next = options.value + step * grow * (event.shiftKey ? 4 : 1);
  } else if (event.key === "Home") {
    next = options.min;
  } else if (event.key === "End") {
    next = options.max;
  } else if (event.key === "Enter" && options.reset !== undefined) {
    next = options.reset;
  }
  if (next === null) return;
  event.preventDefault();
  const value = clampResize(next, options.min, options.max);
  options.onMove(value);
  options.onCommit?.(value);
}
