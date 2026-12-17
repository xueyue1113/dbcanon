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
  return Math.min(max, Math.max(min, value));
}

export function startHorizontalResize(event: PointerEvent, options: DragResizeOptions): void {
  event.preventDefault();
  const startX = event.clientX;
  const handle = event.currentTarget as HTMLElement | null;
  const compute = (clientX: number): number => {
    const delta = clientX - startX;
    return clampResize(options.start + (options.invert ? -delta : delta), options.min, options.max);
  };
  try {
    handle?.setPointerCapture(event.pointerId);
  } catch {
    undefined;
  }
  const move = (moveEvent: PointerEvent): void => {
    options.onMove(compute(moveEvent.clientX));
  };
  const up = (upEvent: PointerEvent): void => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    try {
      handle?.releasePointerCapture(upEvent.pointerId);
    } catch {
      undefined;
    }
    options.onEnd?.(compute(upEvent.clientX));
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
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
