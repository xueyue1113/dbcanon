import { reactive, ref, watch, type Ref } from "vue";
import { registryPage, registrySummary, type RegistryRow, type RegistrySummary, type RegistryView } from "./registry";

export interface RegistryViewState {
  rows: RegistryRow[];
  total: number;
  matched: number;
  loading: boolean;
  error: string;
}

export function createRegistryViewStore(projectRoot: Ref<string>, lang: Ref<"zh" | "en">, debounceMs = 200) {
  const summary = ref<RegistrySummary | null>(null);
  const states = reactive<Record<string, RegistryViewState>>({});
  const term = ref("");
  const deferred = ref<string[]>([]);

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
      const state = stateFor("mappings");
      state.error = reason instanceof Error ? reason.message : String(reason);
    }
  };

  const loadPage = async (view: RegistryView, offset: number, limit: number): Promise<void> => {
    const root = projectRoot.value.trim();
    if (!root) return;
    const state = stateFor(view);
    state.loading = true;
    state.error = "";
    try {
      const page = await registryPage({
        project_root: root,
        view,
        q: term.value,
        offset,
        limit,
        deferred: deferred.value,
        lang: lang.value,
      });
      state.rows = page.rows;
      state.total = page.total;
      state.matched = page.matched;
    } catch (reason) {
      state.error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      state.loading = false;
    }
  };

  let timer: ReturnType<typeof setTimeout> | undefined;
  watch(term, () => {
    if (timer !== undefined) clearTimeout(timer);
    timer = setTimeout(() => {
      for (const view of Object.keys(states) as RegistryView[]) {
        void loadPage(view, 0, 50);
      }
    }, debounceMs);
  });

  return {
    summary,
    states,
    term,
    deferred,
    stateFor,
    loadSummary,
    loadPage,
    setDeferred(values: string[]): void {
      deferred.value = values;
      for (const view of Object.keys(states) as RegistryView[]) {
        void loadPage(view, 0, 50);
      }
    },
  };
}

export type RegistryViewStore = ReturnType<typeof createRegistryViewStore>;
