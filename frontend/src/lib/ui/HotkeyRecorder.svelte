<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from './Icon.svelte';
  import { buildComboFromEvent } from '../hotkeys';
  import { tr, type Lang } from '../i18n';
  import { postHost, subscribeHost } from '../ipc';
  import type { HotkeySlotStatus, SelectOption } from '../types';
  import Select from './Select.svelte';

  interface Props {
    value: string;
    presets: SelectOption[];
    lang?: Lang;
    allowDisable?: boolean;
    status?: HotkeySlotStatus;
    presetPlaceholder?: string;
    disabledLabel?: string;
    okLabel?: string;
    conflictLabel?: string;
    recordPrompt?: string;
    needModPrompt?: string;
    onchange: (next: string) => void;
    onJumpDoctor?: () => void;
  }

  let {
    value,
    presets,
    lang = 'zh',
    allowDisable = false,
    status = undefined,
    presetPlaceholder = undefined,
    disabledLabel = undefined,
    okLabel = undefined,
    conflictLabel = undefined,
    recordPrompt = undefined,
    needModPrompt = undefined,
    onchange,
    onJumpDoctor = undefined,
  }: Props = $props();

  let effPresetPh = $derived(presetPlaceholder ?? tr(lang, 'preset_opt'));
  let effDisabledLbl = $derived(disabledLabel ?? tr(lang, 'hk_off'));
  let effOkLbl = $derived(okLabel ?? tr(lang, 'hk_ok'));
  let effConflictLbl = $derived(conflictLabel ?? tr(lang, 'hk_conflict'));
  let effRecPrompt = $derived(recordPrompt ?? tr(lang, 'rec_prompt'));
  let effNeedMod = $derived(needModPrompt ?? tr(lang, 'rec_need_mod'));

  let recording = $state(false);
  let promptMsg = $state('');
  let recEl: HTMLDivElement | undefined = $state();
  let unsubHost: (() => void) | null = null;

  let parts = $derived(value ? value.split('+').map((p) => p.trim()).filter(Boolean) : []);
  let hasClear = $derived(allowDisable && !!value && !recording);

  let presetOptions = $derived.by(() => {
    const base = [...presets];
    if (allowDisable) base.push({ value: '__off__', label: effDisabledLbl });
    return base;
  });

  let showConflict = $derived(
    !!value && !!status && !status.disabled && !status.ok && status.spec.toLowerCase() === value.toLowerCase()
  );
  let showOk = $derived(
    !!value && !!status && !status.disabled && status.ok && status.spec.toLowerCase() === value.toLowerCase()
  );
  let showOverridden = $derived(showOk && !!status?.overridden);

  function startRecording() {
    if (recording) return;
    recording = true;
    promptMsg = effRecPrompt;
    recEl?.focus();
    unsubHost?.();
    unsubHost = subscribeHost((data) => {
      if (!recording || data.event !== 'hotkey_captured') return;
      if (data.cancelled) {
        stopRecording();
      } else if (data.need_mod) {
        promptMsg = effNeedMod;
      } else if (typeof data.combo === 'string' && data.combo) {
        const picked = data.combo;
        stopRecording();
        onchange(picked);
      }
    });
    postHost({ cmd: 'start_hotkey_capture' });
  }

  function stopRecording() {
    if (!recording) return;
    recording = false;
    promptMsg = '';
    unsubHost?.();
    unsubHost = null;
    postHost({ cmd: 'stop_hotkey_capture' });
  }

  onDestroy(() => {
    if (recording) postHost({ cmd: 'stop_hotkey_capture' });
    unsubHost?.();
  });

  function onKeyDown(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        startRecording();
      }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      stopRecording();
      return;
    }
    if (allowDisable && (e.key === 'Backspace' || e.key === 'Delete') && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      stopRecording();
      onchange('');
      return;
    }
    const res = buildComboFromEvent(e);
    if (res.needMod) {
      promptMsg = effNeedMod;
      return;
    }
    if (res.combo) {
      const picked = res.combo;
      stopRecording();
      onchange(picked);
    }
  }

  function pickPreset(v: string) {
    stopRecording();
    onchange(v === '__off__' ? '' : v);
  }
</script>

<div class="t-hk-col">
  <div class="t-hk-row">
    <!-- Key-capture exemption: live shortcut recorder requires direct keyboard focus. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      bind:this={recEl}
      role="button"
      tabindex="0"
      title={recording ? '按 Esc 取消录入' : '点击后直接按下快捷键录入'}
      class="t-hk-box {recording ? 'is-rec' : ''} {showConflict ? 'is-conflict' : ''} {hasClear ? 'has-clear' : ''}"
      onclick={startRecording}
      onblur={stopRecording}
      onkeydown={onKeyDown}
    >
      {#if recording}
        <span class="t-hk-rec-wrap">
          <span class="t-hk-dot" aria-hidden="true"></span>
          <span class="t-hk-prompt">{promptMsg}</span>
        </span>
      {:else}
        <span class="t-hk-ico" aria-hidden="true"><Icon name="Keyboard" size={13} /></span>
        {#if parts.length > 0}
          <span class="t-hk-keys">
            {#each parts as p, idx}
              {#if idx > 0}<span class="t-hk-plus">+</span>{/if}
              <kbd class="t-kbd t-hk-cap">{p}</kbd>
            {/each}
          </span>
        {:else}
          <span class="t-hk-off">{effDisabledLbl}</span>
        {/if}
      {/if}

      {#if hasClear}
        <button
          type="button"
          class="t-hk-clr"
          title={effDisabledLbl}
          onclick={(e) => { e.stopPropagation(); onchange(''); }}
        >
          <Icon name="X" size={12} />
        </button>
      {/if}
    </div>

    <Select
      value=""
      options={presetOptions}
      placeholder={effPresetPh}
      align="right"
      minWidth="106px"
      onchange={pickPreset}
    />
  </div>

  {#if showConflict}
    <div class="t-hk-status-line">
      <div class="t-hk-badge is-conflict" title={status?.reason || effConflictLbl}>
        <Icon name="AlertTriangle" size={12} />
        <span>{status?.reason || effConflictLbl}</span>
      </div>
      {#if onJumpDoctor}
        <button type="button" class="t-hk-jump" onclick={onJumpDoctor}>定位真凶 →</button>
      {/if}
    </div>
  {:else if showOverridden}
    <div class="t-hk-badge is-override" title={status?.reason || ''}>
      <Icon name="Zap" size={12} />
      <span>高优先级接管</span>
    </div>
  {:else if showOk}
    <div class="t-hk-badge is-ok">
      <Icon name="CheckCircle2" size={12} />
      <span>{effOkLbl}</span>
    </div>
  {/if}
</div>

