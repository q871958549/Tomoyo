<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from './Icon.svelte';
  import { buildComboFromEvent } from '../hotkeys';
  import { tr, type Lang } from '../i18n';
  import { postHost, subscribeHost } from '../ipc';
  import type { HotkeySlotStatus, SelectOption } from '../types';
  import Select from './Select.svelte';

  let {
    value, presets, lang = 'zh', allowDisable = false, status = undefined, disabledLabel = undefined, onchange, onJumpDoctor = undefined,
  }: {
    value: string; presets: SelectOption[]; lang?: Lang; allowDisable?: boolean;
    status?: HotkeySlotStatus; disabledLabel?: string; onchange: (next: string) => void; onJumpDoctor?: () => void;
  } = $props();

  let offLbl = $derived(disabledLabel ?? tr(lang, 'hk_off'));
  let recording = $state(false), promptMsg = $state(''), recEl: HTMLDivElement | undefined = $state();
  let unsub: (() => void) | null = null;
  let parts = $derived(value ? value.split('+').map((p) => p.trim()).filter(Boolean) : []);
  let hasClear = $derived(allowDisable && !!value && !recording);
  let presetOptions = $derived(allowDisable ? [...presets, { value: '__off__', label: offLbl }] : presets);
  let matchSpec = $derived(!!value && !!status && !status.disabled && status.spec.toLowerCase() === value.toLowerCase());
  let showConflict = $derived(matchSpec && !status!.ok);
  let showOk = $derived(matchSpec && status!.ok);

  function stop() {
    if (!recording) return;
    recording = false; promptMsg = ''; unsub?.(); unsub = null;
    postHost({ cmd: 'stop_hotkey_capture' });
  }

  function start() {
    if (recording) return;
    recording = true; promptMsg = tr(lang, 'rec_prompt'); recEl?.focus(); unsub?.();
    unsub = subscribeHost((data) => {
      if (!recording || data.event !== 'hotkey_captured') return;
      if (data.cancelled) stop();
      else if (data.need_mod) promptMsg = tr(lang, 'rec_need_mod');
      else if (typeof data.combo === 'string' && data.combo) { const c = data.combo; stop(); onchange(c); }
    });
    postHost({ cmd: 'start_hotkey_capture' });
  }

  onDestroy(() => { if (recording) postHost({ cmd: 'stop_hotkey_capture' }); unsub?.(); });

  function onKeyDown(e: KeyboardEvent) {
    if (!recording) { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); start(); } return; }
    e.preventDefault(); e.stopPropagation();
    if (e.key === 'Escape') { stop(); return; }
    if (allowDisable && (e.key === 'Backspace' || e.key === 'Delete') && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) { stop(); onchange(''); return; }
    const res = buildComboFromEvent(e);
    if (res.needMod) promptMsg = tr(lang, 'rec_need_mod');
    else if (res.combo) { const c = res.combo; stop(); onchange(c); }
  }
</script>

<div class="t-hk-col">
  <div class="t-hk-row">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div bind:this={recEl} role="button" tabindex="0" class="t-hk-box {recording ? 'is-rec' : ''} {showConflict ? 'is-conflict' : ''} {hasClear ? 'has-clear' : ''}" onclick={start} onblur={stop} onkeydown={onKeyDown}>
      {#if recording}
        <span class="t-hk-rec-wrap"><span class="t-hk-dot"></span><span class="t-hk-prompt">{promptMsg}</span></span>
      {:else}
        <span class="t-hk-ico"><Icon name="Keyboard" /></span>
        {#if parts.length > 0}
          <span class="t-hk-keys">{#each parts as p, i}{#if i > 0}<span class="t-hk-plus">+</span>{/if}<kbd class="t-kbd t-hk-cap">{p}</kbd>{/each}</span>
        {:else}
          <span class="t-hk-off">{offLbl}</span>
        {/if}
      {/if}
      {#if hasClear}
        <button class="t-hk-clr" title={offLbl} onclick={(e) => { e.stopPropagation(); onchange(''); }}><Icon name="X" size={12} /></button>
      {/if}
    </div>
    <Select value="" options={presetOptions} placeholder={tr(lang, 'preset_opt')} align="right" minWidth="106px" onchange={(v) => { stop(); onchange(v === '__off__' ? '' : v); }} />
  </div>

  {#if showConflict}
    <div class="t-hk-status-line">
      <div class="t-hk-badge is-conflict"><Icon name="AlertTriangle" size={12} /><span>{status?.reason || tr(lang, 'hk_conflict')}</span></div>
      {#if onJumpDoctor}<button class="t-hk-jump" onclick={onJumpDoctor}>定位真凶 →</button>{/if}
    </div>
  {:else if showOk && status?.overridden}
    <div class="t-hk-badge is-override"><Icon name="Zap" size={12} /><span>高优先级接管</span></div>
  {:else if showOk}
    <div class="t-hk-badge is-ok"><Icon name="CheckCircle2" size={12} /><span>{tr(lang, 'hk_ok')}</span></div>
  {/if}
</div>
