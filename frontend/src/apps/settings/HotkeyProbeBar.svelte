<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from '../../lib/ui/Icon.svelte';
  import { buildComboFromEvent } from '../../lib/hotkeys';
  import type { Lang } from '../../lib/i18n';
  import { postHost, subscribeHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';

  interface Props {
    lang: Lang;
    probingSpec: string;
    onProbe: (spec: string) => void;
  }

  let { lang, probingSpec, onProbe }: Props = $props();

  let isEn = $derived(lang === 'en');
  let mode = $state<'capture' | 'text'>('capture');
  let spec = $state('');
  let recording = $state(false);
  let hint = $state('');
  let boxEl: HTMLDivElement | undefined = $state();
  let inputEl: HTMLInputElement | undefined = $state();
  let unsubHost: (() => void) | null = null;

  let parts = $derived(spec.trim() ? spec.trim().split('+').map((p) => p.trim()).filter(Boolean) : []);
  let canProbe = $derived(!!spec.trim() && !probingSpec);
  let isProbingThis = $derived(!!probingSpec && probingSpec.toLowerCase() === spec.trim().toLowerCase());

  function stopCapture() {
    if (!recording) return;
    recording = false;
    hint = '';
    unsubHost?.();
    unsubHost = null;
    postHost({ cmd: 'stop_hotkey_capture' });
  }

  function startCapture() {
    if (mode !== 'capture' || recording) return;
    recording = true;
    hint = isEn
      ? 'Listening… press any shortcut (Esc to cancel)'
      : '独占监听中，请直接按下任意组合键（Esc 取消）…';
    boxEl?.focus();
    unsubHost?.();
    unsubHost = subscribeHost((data) => {
      if (!recording || data.event !== 'hotkey_captured') return;
      if (data.cancelled) {
        stopCapture();
      } else if (data.need_mod) {
        hint = isEn
          ? 'Add Ctrl / Alt / Shift / Win (F1–F12 / PrintScreen can be standalone)'
          : '普通键需加修饰键（F1–F12 / PrintScreen 可单键）';
      } else if (typeof data.combo === 'string' && data.combo) {
        spec = data.combo;
        stopCapture();
      }
    });
    postHost({ cmd: 'start_hotkey_capture' });
  }

  function toggleMode(e: MouseEvent) {
    e.stopPropagation();
    stopCapture();
    mode = mode === 'capture' ? 'text' : 'capture';
    if (mode === 'text') {
      queueMicrotask(() => inputEl?.focus());
    }
  }

  function clearSpec(e: MouseEvent) {
    e.stopPropagation();
    stopCapture();
    spec = '';
  }

  function runProbe() {
    stopCapture();
    const clean = spec.trim();
    if (!clean || probingSpec) return;
    onProbe(clean);
  }

  function onCaptureKeyDown(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === 'Enter' && spec.trim()) {
        e.preventDefault();
        runProbe();
      } else if (e.key === ' ') {
        e.preventDefault();
        startCapture();
      } else if ((e.key === 'Backspace' || e.key === 'Delete') && spec) {
        e.preventDefault();
        spec = '';
      }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      stopCapture();
      return;
    }
    const res = buildComboFromEvent(e);
    if (res.needMod) {
      hint = isEn
        ? 'Add Ctrl / Alt / Shift / Win (F1–F12 / PrintScreen can be standalone)'
        : '普通键需加修饰键（F1–F12 / PrintScreen 可单键）';
      return;
    }
    if (res.combo) {
      spec = res.combo;
      stopCapture();
    }
  }

  onDestroy(() => {
    if (recording) postHost({ cmd: 'stop_hotkey_capture' });
    unsubHost?.();
  });
</script>

<div class="probe-bar">
  {#if mode === 'capture'}
    <!-- Key-capture exemption: live shortcut probe requires direct keyboard focus. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      bind:this={boxEl}
      role="button"
      tabindex="0"
      class="probe-box is-capture {recording ? 'is-rec' : ''}"
      title={isEn ? 'Click and press any shortcut to probe' : '点击后直接按下任意快捷键实测'}
      onclick={startCapture}
      onblur={stopCapture}
      onkeydown={onCaptureKeyDown}
    >
      {#if recording}
        <span class="probe-dot" aria-hidden="true"></span>
        <span class="probe-rec-txt">{hint}</span>
      {:else}
        <span class="probe-ico" aria-hidden="true"><Icon name="Keyboard" size={14} /></span>
        {#if parts.length > 0}
          <span class="probe-keys">
            {#each parts as p, idx}
              {#if idx > 0}<span class="probe-plus">+</span>{/if}
              <kbd class="t-kbd probe-cap">{p}</kbd>
            {/each}
          </span>
          <span class="probe-ready">{isEn ? 'Press Enter or click Probe' : '按 Enter 或点右侧探测'}</span>
        {:else}
          <span class="probe-ph">
            {isEn
              ? 'Click and press any shortcut to test (supports F1–F12, PrintScreen, occupied keys)…'
              : '点击此处直接按下任意组合键实测是否空闲或抓占用真凶（支持已被占用键）…'}
          </span>
        {/if}
      {/if}

      <div class="probe-tools">
        {#if spec && !recording}
          <button type="button" class="probe-clr" title={isEn ? 'Clear' : '清空'} onclick={clearSpec}>
            <Icon name="X" size={13} />
          </button>
        {/if}
        <button
          type="button"
          class="mode-btn"
          title={isEn ? 'Switch to manual text input' : '切换为手动输入热键文本'}
          onclick={toggleMode}
        >
          <Icon name="Pencil" size={11} />
          <span>{isEn ? 'Type' : '手输'}</span>
        </button>
      </div>
    </div>
  {:else}
    <div class="probe-box is-text">
      <span class="probe-ico" aria-hidden="true"><Icon name="Pencil" size={13} /></span>
      <input
        bind:this={inputEl}
        type="text"
        class="probe-inp"
        autocomplete="off"
        spellcheck="false"
        placeholder={isEn ? 'Type shortcut (e.g. Alt+C, Ctrl+Alt+V, F1)…' : '手动输入组合键（如 Alt+C、Ctrl+Alt+V、F1）…'}
        bind:value={spec}
        onkeydown={(e) => e.key === 'Enter' && runProbe()}
      />
      <div class="probe-tools">
        {#if spec}
          <button type="button" class="probe-clr" title={isEn ? 'Clear' : '清空'} onclick={clearSpec}>
            <Icon name="X" size={13} />
          </button>
        {/if}
        <button
          type="button"
          class="mode-btn"
          title={isEn ? 'Switch to press-to-capture' : '切换为直接按键捕获'}
          onclick={toggleMode}
        >
          <Icon name="Keyboard" size={11} />
          <span>{isEn ? 'Press' : '按键'}</span>
        </button>
      </div>
    </div>
  {/if}

  <Button variant={canProbe ? 'primary' : 'secondary'} size="md" disabled={!canProbe} onclick={runProbe}>
    <Icon name="Crosshair" size={13} />
    {isProbingThis ? (isEn ? 'Probing…' : '探测中…') : (isEn ? 'Probe Key' : '探测此键')}
  </Button>
</div>

