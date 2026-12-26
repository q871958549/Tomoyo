// Maps KeyboardEvent codes to Tomoyo hotkey spec names matching `tomoyo-core::parse_hotkey`.
import { isPluginEnabled } from './defaults';
import type { PluginEntry, PluginHotkeyDecl, TomoyoConfig } from './types';

const CODE_MAP: Record<string, string> = {
  Space: 'Space',
  Tab: 'Tab',
  Insert: 'Insert',
  Delete: 'Delete',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  PrintScreen: 'PrintScreen',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Backquote: '`',
  Minus: '-',
  Equal: '=',
  BracketLeft: '[',
  BracketRight: ']',
  Backslash: '\\',
  Semicolon: ';',
  Quote: "'",
  Comma: ',',
  Period: '.',
  Slash: '/',
};

const STANDALONE_KEYS = new Set([
  'F1', 'F2', 'F3', 'F4', 'F5', 'F6', 'F7', 'F8', 'F9', 'F10', 'F11', 'F12',
  'PrintScreen',
]);

export function keyEventToName(e: KeyboardEvent): string | null {
  const code = e.code || '';
  if (code in CODE_MAP) return CODE_MAP[code];
  if (code.startsWith('Key') && code.length === 4) return code.slice(3);
  if (code.startsWith('Digit') && code.length === 6) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (e.key === ' ') return 'Space';
  return null;
}

export function buildComboFromEvent(e: KeyboardEvent): { combo?: string; needMod?: boolean } {
  const mainKey = keyEventToName(e);
  if (!mainKey) return {};
  const mods: string[] = [];
  if (e.ctrlKey) mods.push('Ctrl');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');
  if (e.metaKey) mods.push('Win');
  if (mods.length === 0) {
    if (STANDALONE_KEYS.has(mainKey)) return { combo: mainKey };
    return { needMod: true };
  }
  // Never bind bare Shift + printable globally (would block typing uppercase letters system-wide).
  if (mods.length === 1 && mods[0] === 'Shift' && !STANDALONE_KEYS.has(mainKey)) {
    return { needMod: true };
  }
  return { combo: [...mods, mainKey].join('+') };
}

export type CoreHotkeySlot = 'main' | 'clipboard' | 'translate' | 'capture' | 'pin' | 'ocr' | 'record';

/** Assigns a core hotkey slot and swaps automatically if another enabled slot already holds it. */
export function assignCoreHotkeyWithSwap(
  cfg: {
    hotkey: string;
    clipboard: { hotkey: string };
    translate: { hotkey: string };
    capture: { hotkey: string; pin_hotkey: string; ocr_hotkey: string; record_hotkey?: string };
  },
  slot: CoreHotkeySlot,
  nextKey: string,
  enabledSlots: Record<CoreHotkeySlot, boolean>,
): CoreHotkeySlot | null {
  const get = (id: CoreHotkeySlot) =>
    id === 'main' ? cfg.hotkey : id === 'clipboard' ? cfg.clipboard.hotkey : id === 'translate' ? cfg.translate.hotkey
      : id === 'pin' ? cfg.capture.pin_hotkey : id === 'ocr' ? cfg.capture.ocr_hotkey
      : id === 'record' ? (cfg.capture.record_hotkey || '') : cfg.capture.hotkey;
  const set = (id: CoreHotkeySlot, v: string) => {
    if (id === 'main') cfg.hotkey = v;
    else if (id === 'clipboard') cfg.clipboard.hotkey = v;
    else if (id === 'translate') cfg.translate.hotkey = v;
    else if (id === 'pin') cfg.capture.pin_hotkey = v;
    else if (id === 'ocr') cfg.capture.ocr_hotkey = v;
    else if (id === 'record') cfg.capture.record_hotkey = v;
    else cfg.capture.hotkey = v;
  };
  const prev = get(slot);
  let swappedWith: CoreHotkeySlot | null = null;
  if (nextKey) {
    const low = nextKey.toLowerCase();
    for (const id of ['main', 'clipboard', 'translate', 'capture', 'pin', 'ocr', 'record'] as CoreHotkeySlot[]) {
      if (id !== slot && enabledSlots[id] && get(id).trim().toLowerCase() === low) {
        if (prev || id !== 'main') {
          set(id, prev);
          swappedWith = id;
        }
        break;
      }
    }
  }
  set(slot, nextKey);
  return swappedWith;
}

export interface PluginHotkeyLike extends PluginHotkeyDecl {
  default?: string;
}

export interface UnifiedPluginHotkeyRow {
  slotKey: string;
  pluginId: string;
  pluginName: string;
  pluginEnabled: boolean;
  hotkeyId: string;
  label: string;
  defaultSpec: string;
  activeSpec: string;
  overridden: boolean;
}

export function pluginHotkeySlotKey(pluginId: string, hotkeyId: string): string {
  return `${pluginId.trim().toLowerCase()}:${hotkeyId.trim().toLowerCase()}`;
}

export function resolvePluginHotkey(
  pluginHotkeys: Record<string, string> | undefined,
  pluginId: string,
  hk: { id: string; label?: string; default_hotkey?: string; default?: string },
): string {
  const key = pluginHotkeySlotKey(pluginId, hk.id);
  if (pluginHotkeys) {
    if (Object.prototype.hasOwnProperty.call(pluginHotkeys, key)) {
      return String(pluginHotkeys[key] ?? '').trim();
    }
    for (const [k, v] of Object.entries(pluginHotkeys)) {
      if (k.toLowerCase() === key) return String(v ?? '').trim();
    }
  }
  return String(hk.default_hotkey ?? hk.default ?? '').trim();
}

export function setPluginHotkeyOverride(
  pluginHotkeys: Record<string, string> | undefined,
  pluginId: string,
  hotkeyId: string,
  spec: string,
): Record<string, string> {
  const key = pluginHotkeySlotKey(pluginId, hotkeyId);
  const next: Record<string, string> = {};
  for (const [k, v] of Object.entries(pluginHotkeys || {})) {
    if (k.toLowerCase() !== key) next[k] = v;
  }
  next[key] = spec.trim();
  return next;
}

export function resetPluginHotkeyOverride(
  pluginHotkeys: Record<string, string> | undefined,
  pluginId: string,
  hotkeyId: string,
): Record<string, string> {
  const key = pluginHotkeySlotKey(pluginId, hotkeyId);
  const next: Record<string, string> = {};
  for (const [k, v] of Object.entries(pluginHotkeys || {})) {
    if (k.toLowerCase() !== key) next[k] = v;
  }
  return next;
}

export function collectUnifiedPluginHotkeys(
  plugins: Array<PluginEntry & { hotkeys?: PluginHotkeyLike[]; manifest?: { hotkeys?: PluginHotkeyLike[] } }>,
  cfg: Pick<TomoyoConfig, 'plugin_hotkeys' | 'disabled_plugins'>,
): UnifiedPluginHotkeyRow[] {
  const rows: UnifiedPluginHotkeyRow[] = [];
  for (const p of plugins) {
    const decls: PluginHotkeyLike[] = p.declared_hotkeys || p.hotkeys || p.manifest?.hotkeys || [];
    const pluginEnabled = isPluginEnabled(cfg, p.id);
    for (const hk of decls) {
      const slotKey = pluginHotkeySlotKey(p.id, hk.id);
      const defaultSpec = String(hk.default_hotkey ?? hk.default ?? '').trim();
      const activeSpec = resolvePluginHotkey(cfg.plugin_hotkeys, p.id, hk);
      rows.push({
        slotKey,
        pluginId: p.id,
        pluginName: p.name,
        pluginEnabled,
        hotkeyId: hk.id,
        label: hk.label,
        defaultSpec,
        activeSpec,
        overridden: activeSpec.toLowerCase() !== defaultSpec.toLowerCase(),
      });
    }
  }
  return rows;
}

/** Matches `CaptureToolHotkeys::normalize_key` in Rust (`A`–`Z`/`0`–`9` with optional `Ctrl`/`Alt`/`Shift`). */
export function normalizeCaptureToolKey(raw: string): string | null {
  const parts = raw.trim().split('+');
  if (parts.length === 0) return null;
  let ctrl = false, alt = false, shift = false, key = '';
  for (const part of parts) {
    const p = part.trim();
    if (!p) return null;
    const low = p.toLowerCase();
    if (low === 'ctrl' || low === 'control') ctrl = true;
    else if (low === 'alt') alt = true;
    else if (low === 'shift') shift = true;
    else if (/^[a-z0-9]$/i.test(p) && !key) key = p.toUpperCase();
    else return null;
  }
  if (!key) return null;
  return `${ctrl ? 'Ctrl+' : ''}${alt ? 'Alt+' : ''}${shift ? 'Shift+' : ''}${key}`;
}

export function captureToolComboFromEvent(e: KeyboardEvent): string | null {
  if (e.metaKey) return null;
  const code = e.code || '';
  let ch = '';
  if (code.startsWith('Key') && code.length === 4) ch = code.slice(3).toUpperCase();
  else if (code.startsWith('Digit') && code.length === 6) ch = code.slice(5);
  else if (/^[a-z0-9]$/i.test(e.key || '')) ch = e.key.toUpperCase();
  if (!ch) return null;
  return `${e.ctrlKey ? 'Ctrl+' : ''}${e.altKey ? 'Alt+' : ''}${e.shiftKey ? 'Shift+' : ''}${ch}`;
}
