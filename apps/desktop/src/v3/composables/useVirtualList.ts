import { computed, onBeforeUnmount, onMounted, ref, watch, type ComputedRef, type Ref } from "vue";

export interface VirtualListOptions {
  itemHeight: number;
  overscan?: number;
  minVirtualizeCount?: number;
}
export interface VirtualListItem<T> {
  item: T;
  index: number;
}
export function useVirtualList<T>(
  items: Ref<readonly T[]> | ComputedRef<readonly T[]>,
  options: VirtualListOptions,
) {
  const containerRef = ref<HTMLElement | null>(null);
  const scrollTop = ref(0);
  const viewportHeight = ref(0);
  const overscan = options.overscan ?? 12;
  const minCount = options.minVirtualizeCount ?? 60;
  const h = Math.max(1, options.itemHeight);
  let observer: ResizeObserver | null = null;
  const measure = (): void => { viewportHeight.value = containerRef.value?.clientHeight ?? 0; };
  const detachObserver = (): void => {
    observer?.disconnect();
    observer = null;
  };
  const attachObserver = (el: HTMLElement | null): void => {
    detachObserver();
    measure();
    if (el && typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(measure);
      observer.observe(el);
    }
  };
  watch(
    containerRef,
    (el, prev) => {
      if (el === prev) return;
      attachObserver(el);
    },
    { flush: "post" },
  );
  onMounted(() => {
    attachObserver(containerRef.value);
  });
  onBeforeUnmount(() => {
    detachObserver();
  });
  const range = computed(() => {
    const total = items.value.length;
    if (viewportHeight.value <= 0 || total < minCount) {
      return { start: 0, end: total, topPad: 0, bottomPad: 0 };
    }
    const clamped = Math.max(0, Math.min(scrollTop.value, Math.max(0, total * h - viewportHeight.value)));
    const start = Math.max(0, Math.floor(clamped / h) - overscan);
    const end = Math.min(total, start + Math.ceil(viewportHeight.value / h) + overscan * 2);
    return { start, end, topPad: start * h, bottomPad: Math.max(0, (total - end) * h) };
  });
  const visibleItems = computed<VirtualListItem<T>[]>(() => {
    const list = items.value;
    const { start, end } = range.value;
    const out: VirtualListItem<T>[] = new Array(Math.max(0, end - start));
    for (let i = start; i < end; i += 1) out[i - start] = { item: list[i], index: i };
    return out;
  });
  const topPad = computed(() => range.value.topPad);
  const bottomPad = computed(() => range.value.bottomPad);
  const totalHeight = computed(() => items.value.length * h);
  const onScroll = (event?: Event): void => {
    const el = (event?.currentTarget as HTMLElement | null) ?? containerRef.value;
    if (el) scrollTop.value = el.scrollTop;
  };
  const scrollToIndex = (index: number): void => {
    const el = containerRef.value;
    if (!el) return;
    const top = Math.max(0, Math.min(items.value.length - 1, index)) * h;
    el.scrollTop = top;
    scrollTop.value = top;
  };
  return { containerRef, visibleItems, topPad, bottomPad, totalHeight, onScroll, scrollToIndex };
}
