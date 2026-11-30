<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { tr, type Lang } from '../../lib/i18n';
  import type {
    HotkeyAuditReport,
    HotkeySlotStatus,
    SelectOption,
    SuspectProcess,
    TomoyoConfig,
  } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  type SlotId = 'main' | 'clipboard' | 'translate' | 'capture' | 'pin' | 'ocr' | 'record';
  interface SlotEntry {
    id: SlotId;
    label: string;
    spec: string;
    st?: HotkeySlotStatus;
    presets: SelectOption[];
  }

  interface Props {
    cfg: TomoyoConfig;
    lang: Lang;
    slots: SlotEntry[];
    audit: HotkeyAuditReport | null;
    probingSpec: string;
    onApplyFreeKey: (slot: SlotId, key: string) => void;
    onProbe: (spec: string) => void;
    onToggleOverride: (v: boolean) => void;
    onSelectSuspect: (spec: string, suspect: SuspectProcess) => void;
  }

  let {
    cfg, lang, slots, audit, probingSpec,
    onApplyFreeKey, onProbe, onToggleOverride, onSelectSuspect,
  }: Props = $props();

  let isEn = $derived(lang === 'en');

  function suspectsForSpec(spec: string): SuspectProcess[] {
    if (!spec || !audit) return [];
    return audit.items.find((it) => it.spec.toLowerCase() === spec.toLowerCase())?.suspects || [];
  }
</script>

<div class="t-card sec-card">
  <div class="sec-title">
    <Icon name="ShieldAlert" size={14} />
    <span>{isEn ? 'Tomoyo Core Hotkeys · Direct Edit, Auto-Rescue & Free Replacements' : 'Tomoyo 核心热键管理 · 点击直接修改、自动接管与一键换空闲键'}</span>
  </div>

  {#each slots as s}
    {@const isBad = !!s.spec && !!s.st && !s.st.disabled && !s.st.ok}
    {@const isOv = !!s.spec && !!s.st?.ok && !!s.st?.overridden}
    {@const freeList = audit?.recommended_free?.[s.id] || []}
    {@const suspects = (isBad || isOv) ? suspectsForSpec(s.spec) : []}
    <div class="slot-row">
      <div class="slot-head">
        <div class="slot-info">
          <div class="slot-top">
            <span class="t-label">{s.label}</span>
            {#if isBad}
              <span class="pill is-bad"><Icon name="AlertTriangle" size={11} /> {s.st?.reason || tr(lang, 'hk_conflict')}</span>
            {:else if isOv}
              <span class="pill is-override"><Icon name="Zap" size={11} /> {isEn ? 'Auto-Rescued' : '已高优接管'}</span>
            {:else if s.spec && s.st?.ok}
              <span class="pill is-ok"><Icon name="CheckCircle2" size={11} /> {tr(lang, 'hk_ok')}</span>
            {/if}
          </div>
          <div class="t-desc">
            {isEn
              ? 'Click the key box to press any shortcut directly, or choose from presets.'
              : '点击右侧热键框直接按键录入，或从快捷预设切换常用组合键。'}
          </div>
        </div>

        <div class="slot-ctrl">
          <HotkeyRecorder
            value={s.spec}
            presets={s.presets}
            allowDisable={s.id !== 'main'}
            presetPlaceholder={tr(lang, 'preset_opt')}
            disabledLabel={tr(lang, 'hk_off')}
            okLabel={tr(lang, 'hk_ok')}
            conflictLabel={tr(lang, 'hk_conflict')}
            recordPrompt={tr(lang, 'rec_prompt')}
            needModPrompt={tr(lang, 'rec_need_mod')}
            onchange={(next) => onApplyFreeKey(s.id, next)}
          />
        </div>
      </div>

      {#if isBad || isOv}
        <div class="slot-remedy">
          <div class="remedy-meta">
            {#if suspects.length > 0}
              <div class="rec-line">
                <span class="rec-hint">{isEn ? 'Suspected holder:' : '疑似外部占用：'}</span>
                {#each suspects as sus}
                  <button type="button" class="sus-tag" onclick={() => onSelectSuspect(s.spec, sus)}>
                    {sus.process_name} · {isEn ? 'How to fix' : '查看解除方案'}
                  </button>
                {/each}
              </div>
            {/if}
            {#if freeList.length > 0}
              <div class="rec-line">
                <span class="rec-hint">{isEn ? 'Zero-conflict free keys:' : '实测空闲可一键换无冲突键：'}</span>
                {#each freeList as fk}
                  <button type="button" class="free-chip" onclick={() => onApplyFreeKey(s.id, fk)}>{fk}</button>
                {/each}
              </div>
            {/if}
          </div>
          {#if s.spec}
            <div class="slot-acts">
              {#if isBad}
                <Button variant="primary" size="sm" class="btn-rescue-{s.id}" onclick={() => onToggleOverride(true)}>
                  <Icon name="Zap" size={12} />
                  {isEn ? 'Rescue Now' : '一键接管'}
                </Button>
              {/if}
              <Button variant="secondary" size="sm" disabled={!!probingSpec} onclick={() => onProbe(s.spec)}>
                <Icon name="Crosshair" size={13} />
                {probingSpec === s.spec ? (isEn ? 'Probing…' : '基线探测中…') : (isEn ? 'Catch Owner' : '抓现行')}
              </Button>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {/each}

  <div class="slot-row override-row">
    <div class="slot-info">
      <div class="slot-top">
        <Icon name="Zap" size={14} class="ov-ico" />
        <span class="t-label">{isEn ? 'Auto High-Priority Conflict Rescue' : '高优先级强行接管冲突热键'}</span>
      </div>
      <div class="t-desc">
        {isEn
          ? 'Claims conflicted global shortcuts cleanly (or mounts a rescue hook) when enabled; falls back without overriding when off.'
          : '开启时优先尝试从冲突软件（如 KRunner / 系统快捷键）接管绑定；关闭时保留外部占用并自动回退或仅告警。'}
      </div>
    </div>
    <Switch checked={!!cfg.override_conflict_hotkeys} onchange={onToggleOverride} />
  </div>
</div>

