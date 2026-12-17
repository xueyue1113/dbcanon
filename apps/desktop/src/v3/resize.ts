export interface DragResizeOptions {
  start: number;
  min: number;
  max: number;
  onMove: (value: number) => void;
  onEnd?: (value: number) => void;
}

export function startHorizontalResize(event: PointerEvent, options: DragResizeOptions): void {
  event.preventDefault();
  const startX = event.clientX;
  const handle = event.currentTarget as HTMLElement | null;
  const clamp = (value: number): number => Math.min(options.max, Math.max(options.min, value));
  try {
    handle?.setPointerCapture(event.pointerId);
  } catch {
    undefined;
  }
  const move = (moveEvent: PointerEvent): void => {
    options.onMove(clamp(options.start + moveEvent.clientX - startX));
  };
  const up = (upEvent: PointerEvent): void => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    try {
      handle?.releasePointerCapture(upEvent.pointerId);
    } catch {
      undefined;
    }
    options.onEnd?.(clamp(options.start + upEvent.clientX - startX));
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}
