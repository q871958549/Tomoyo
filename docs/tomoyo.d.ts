// TypeScript definitions for Tomoyo Launcher WebView plugins (`window.tomoyo` & `window.utools`).
// Place alongside your WebView entrypoint and reference via `/// <reference path="./tomoyo.d.ts" />`.

export interface TomoyoEnterPayload {
  code: string;
  /** Currently the WebView bridge always emits `'text'`; `'img'` and `'files'` are reserved for future parity. */
  type: 'text' | 'img' | 'files';
  payload: string;
}

export interface TomoyoDbDoc<T = Record<string, unknown>> {
  _id: string;
  _rev?: string;
  [key: string]: unknown;
  value?: T;
}

export interface TomoyoDbResult {
  id: string;
  rev?: string;
  ok?: boolean;
  error?: boolean;
  message?: string;
}

export interface TomoyoDb {
  put<T extends { _id: string; _rev?: string }>(doc: T): TomoyoDbResult;
  get<T = TomoyoDbDoc>(id: string): (T & { _id: string; _rev?: string }) | null;
  remove(docOrId: string | { _id: string }): TomoyoDbResult;
  allDocs<T = TomoyoDbDoc>(keyPrefixOrIds?: string | string[]): Array<T & { _id: string; _rev?: string }>;
}

export interface TomoyoDbStorage {
  setItem<T = unknown>(key: string, value: T): void;
  getItem<T = unknown>(key: string): T | null;
  removeItem(key: string): void;
}

export interface TomoyoPluginApi {
  readonly version: string;
  readonly platform: 'linux' | 'win32' | 'darwin';
  readonly pluginId: string;
  readonly initialQuery: string;
  readonly theme: 'light' | 'dark' | 'midnight' | string;
  isDarkColors(): boolean;
  copyText(text: string): boolean;
  openExternal(url: string): void;
  openPath(path: string): void;
  togglePinTopmost(): void;
  close(): void;
  onEnter(cb: (action: TomoyoEnterPayload) => void): void;
  /**
   * Protocol v3 Hybrid RPC: invokes `tomoyo/call` on this plugin's own STDIO/WASM backend.
   * Rejects if the plugin declares no executable backend runtime or times out (45s; 120s for `install_ppocr_models`).
   */
  callPlugin<T = unknown>(method: string, params?: unknown): Promise<T>;
  /**
   * @internal Called by the native host on hide/close to dispatch `utools.onPluginOut` callbacks once per active cycle.
   */
  __firePluginOut?(isKill?: boolean): void;
  /** Per-plugin JSON document store persisted at `<data_dir>/plugin-data/<safe_id>.json` (2,000 docs cap, NOT SQLite). */
  readonly db: TomoyoDb;
  /** Key-value facade over `db` using `_id: '__kv:' + key` (shares the 2,000 docs/plugin cap). */
  readonly dbStorage: TomoyoDbStorage;
}

export interface TomoyoUtoolsCompatApi {
  /** Receives `{ code: pluginId, type: 'text', payload }` on load and reactivation (`type` is currently always `'text'`). */
  onPluginEnter(cb: (action: TomoyoEnterPayload) => void): void;
  onPluginReady(cb: () => void): void;
  /**
   * Invoked once per active cycle when closing (`isKill = true`) or hiding (`isKill = false`):
   * triggered synchronously by `close`/`outPlugin`/`hideMainWindow`/`hideMainWindowPasteText`,
   * `pagehide`, `document` `visibilitychange` (`hidden`), and best-effort OS close hooks (`WM_CLOSE` / `delete-event`).
   * Reset when `visibilityState === 'visible'` or on reactivation.
   */
  onPluginOut(cb: (isKill?: boolean) => void): void;
  setSubInput(
    onChange: (details: { text: string }) => void,
    placeholder?: string,
    isFocus?: boolean,
  ): boolean;
  removeSubInput(): boolean;
  setSubInputValue(val: string): boolean;
  copyText(text: string): boolean;
  hideMainWindow(): void;
  hideMainWindowPasteText(text: string): boolean;
  outPlugin(): void;
  shellOpenExternal(url: string): void;
  shellOpenPath(path: string): void;
  showNotification(body: string): void;
  isDarkColors(): boolean;
  isWindows(): boolean;
  isMacOs(): boolean;
  isLinux(): boolean;
  /** Per-plugin JSON document store persisted at `<data_dir>/plugin-data/<safe_id>.json` (2,000 docs cap, NOT SQLite). */
  readonly db: TomoyoDb;
  /** Key-value facade over `db` using `_id: '__kv:' + key` (shares the 2,000 docs/plugin cap). */
  readonly dbStorage: TomoyoDbStorage;
}

declare global {
  interface Window {
    readonly tomoyo: TomoyoPluginApi;
    readonly utools?: TomoyoUtoolsCompatApi;
  }
}

export {};
