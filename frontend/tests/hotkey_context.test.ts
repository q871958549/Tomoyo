import { afterEach, describe, expect, it } from 'vitest';
import { hydrateSettingsInit, normalizeExcludedAppToken } from '../src/lib/defaults';

describe('hotkey context defaults and process normalization', () => {
  afterEach(() => {
    delete (window as { __TOMOYO_SETTINGS_INIT__?: unknown }).__TOMOYO_SETTINGS_INIT__;
  });

  it('hydrates defaults and preserves explicit disabled Host Key', () => {
    const def = hydrateSettingsInit();
    expect(def.config.hotkey_local_toggle).toBe('Ctrl+Alt+Space');
    expect(def.config.hotkey_yield_taskbar_restore).toBe(true);

    (window as { __TOMOYO_SETTINGS_INIT__?: unknown }).__TOMOYO_SETTINGS_INIT__ = {
      config: { hotkey_local_toggle: '', hotkey_yield_taskbar_restore: false },
    };
    const disabled = hydrateSettingsInit();
    expect(disabled.config.hotkey_local_toggle).toBe('');
    expect(disabled.config.hotkey_yield_taskbar_restore).toBe(false);
  });

  it('normalizes excluded app names per OS without forcing .exe on Linux', () => {
    expect(normalizeExcludedAppToken('RustDesk', true)).toBe('rustdesk');
    expect(normalizeExcludedAppToken('org.kde.krdc', true)).toBe('org.kde.krdc');
    expect(normalizeExcludedAppToken('../bad', true)).toBeNull();
    expect(normalizeExcludedAppToken('RustDesk', false)).toBe('rustdesk.exe');
    expect(normalizeExcludedAppToken('raylink.exe', false)).toBe('raylink.exe');
  });
});
