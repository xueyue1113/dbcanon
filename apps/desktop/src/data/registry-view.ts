import { reactive, ref, type Ref } from "vue";
import {
  registryPage,
  registrySummary,
  registryDetail,
  type RegistryRow,
  type RegistrySummary,
  type RegistryView,
} from "./registry";

export interface RegistryViewState {
  rows: RegistryRow[];
  total: number;
  matched: number;
  loading: boolean;
  error: string;
}

const PAGE_SIZE = 50;

export function createRegistryViewStore(projectRoot: Ref<string>, lang: Ref<"zh" | "en">, debounceMs = 200) {
  const summary = ref<RegistrySummary | null>(null);
  const states = reactive<Record<string, RegistryViewState>>({});
  const deferred = ref<string[]>([]);
  let activeView: RegistryView = "mappings";
  let query = "";
  let timer: ReturnType<typeof setTimeout> | undefined;

  const stateFor = (view: RegistryView): RegistryViewState => {
    if (!states[view]) {
      states[view] = { rows: [], total: 0, matched: 0, loading: false, error: "" };
    }
    return states[view];
  };

  const loadSummary = async (): Promise<void> => {
    const root = projectRoot.value.trim();
    if (!root) return;
    try {
      summary.value = await registrySummary(root);
    } catch (reason) {
      stateFor(activeView).error = reason instanceof Error ? reason.message : String(reason);
    }
  };

  const loadPage = async (view: RegistryView, offset: number, limit: number, append: boolean): Promise<void> => {
    const root = projectRoot.value.trim();
    if (!root) return;
    const state = stateFor(view);
    state.loading = true;
    state.error = "";
    try {
      const page = await registryPage({
        project_root: root,
        view,
        q: query,
        offset,
        limit,
        deferred: deferred.value,
        lang: lang.value,
      });
      state.rows = append && offset > 0 ? state.rows.concat(page.rows) : page.rows;
      state.total = page.total;
      state.matched = page.matched;
    } catch (reason) {
      state.error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      state.loading = false;
    }
  };

  const open = (view: RegistryView): void => {
    activeView = view;
    stateFor(view);
    void loadPage(view, 0, PAGE_SIZE, false);
  };

  const loadMore = async (view: RegistryView = activeView): Promise<void> => {
    const state = stateFor(view);
    if (state.loading || state.rows.length >= state.matched) return;
    await loadPage(view, state.rows.length, PAGE_SIZE, true);
  };

  const setQuery = (value: string): void => {
    query = value;
    if (timer !== undefined) clearTimeout(timer);
    timer = setTimeout(() => {
      for (const view of Object.keys(states) as RegistryView[]) {
        void loadPage(view, 0, PAGE_SIZE, false);
      }
    }, debounceMs);
  };

  const setDeferred = (values: string[]): void => {
    deferred.value = values;
    for (const view of Object.keys(states) as RegistryView[]) {
      void loadPage(view, 0, PAGE_SIZE, false);
    }
  };

  const detail = (kind: "concept" | "mapping" | "metric" | "issue", ref: { table?: string; column?: string; id?: string }): Promise<unknown> => {
    const root = projectRoot.value.trim();
    return registryDetail({ project_root: root, kind, ...ref });
  };

  return {
    summary,
    states,
    deferred,
    stateFor,
    loadSummary,
    loadPage,
    open,
    loadMore,
    setQuery,
    setDeferred,
    detail,
  };
}

export type RegistryViewStore = ReturnType<typeof createRegistryViewStore>;
