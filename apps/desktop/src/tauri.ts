type Invoke = <T>(command: string, args?: object) => Promise<T>;

declare global {
  interface Window {
    __TAURI_INTERNALS__?: { invoke: Invoke };
    __DBCANON_INVOKE__?: Invoke;
    __GOV_INVOKE__?: Invoke;
  }
}

const fallback = async <T>(_command: string, _args?: object): Promise<T> => {
  throw new Error("Tauri IPC is unavailable; run this workbench inside the desktop shell");
};

export const invoke: Invoke = (command, args) =>
  (window.__TAURI_INTERNALS__?.invoke ?? window.__DBCANON_INVOKE__ ?? window.__GOV_INVOKE__ ?? fallback)(command, args);
