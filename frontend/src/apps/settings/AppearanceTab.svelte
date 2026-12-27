<script lang="ts">
  import { tr, type Lang } from '../../lib/i18n';
  import { formatFontStack, postHost, resolveLiveFontFace, subscribeHost } from '../../lib/ipc';
  import type { TomoyoConfig, TypographyConfig } from '../../lib/types';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import SettingRow from './SettingRow.svelte';

  let { cfg = $bindable(), lang, systemFonts = [], onFontsUpdated, onThemePick, onSave }: {
    cfg: TomoyoConfig; lang: Lang; systemFonts?: string[]; onFontsUpdated?: (list: string[]) => void;
    onThemePick: (name: string) => void; onSave: (delayMs?: number) => void;
  } = $props();
  const t = (zh: string, en: string) => (lang === 'en' ? en : zh);

  const themes = [
    { id: 'light', nk: 'thm_light', dk: 'thm_light_d', bg: '#F4F5F8', card: '#FFF', txt: '#1E293B', bar: '#4F6AF5' },
    { id: 'dark', nk: 'thm_dark', dk: 'thm_dark_d', bg: '#16161B', card: '#222', txt: '#E2E8F0', bar: '#3B82F6' },
    { id: 'midnight', nk: 'thm_mid', dk: 'thm_mid_d', bg: '#0E111B', card: '#171C2D', txt: '#DCE2F2', bar: '#6366F1' },
  ];

  const DEF: TypographyConfig = { font_family: '', title_weight: 500, subtitle_weight: 400, title_size: 16 };
  const FONT_PRESETS = $derived([
    { id: 'native', label: t('系统原生', 'Native OS'), family: '', tw: 500, sw: 400, hint: '', dl: false },
    { id: 'modern', label: t('极简现代 · 思源/鸿蒙', 'Modern · Noto/Harmony'), family: 'HarmonyOS Sans SC, Noto Sans SC, Noto Sans CJK SC, Source Han Sans SC, MiSans, PingFang SC', tw: 500, sw: 400, hint: 'Noto Sans SC', dl: true },
    { id: 'tech', label: t('雅致正黑 · 正黑/MiSans', 'Hei · JhengHei/MiSans'), family: 'MiSans, OPPO Sans, Microsoft JhengHei UI, 微軟正黑體', tw: 600, sw: 400, hint: 'Microsoft JhengHei UI', dl: false },
    { id: 'geek', label: t('极客等宽 · 更纱/Maple', 'Geek · Sarasa/Maple'), family: 'Sarasa UI SC, Sarasa Gothic SC, Maple Mono NF CN, LXGW WenKai Mono Screen, Sarasa Term SC', tw: 500, sw: 400, hint: 'LXGW WenKai Mono Screen', dl: true },
    { id: 'wenkai', label: t('温润文楷 · 霞鹜文楷', 'Kai · LXGW WenKai'), family: 'LXGW WenKai Screen, LXGW WenKai GB Screen, LXGW WenKai', tw: 500, sw: 400, hint: 'LXGW WenKai Screen', dl: true },
  ]);

  let typo = $derived<TypographyConfig>({ ...DEF, ...(cfg.typography || {}) });
  let resolvedFace = $derived(resolveLiveFontFace(typo.font_family, systemFonts));
  let previewFont = $derived(typo.font_family && resolvedFace ? formatFontStack(resolvedFace) : 'var(--font-ui)');
  let activePreset = $derived(FONT_PRESETS.find((p) => p.family === typo.font_family));
  let presetWarn = $state(''), installingId = $state(''), installPct = $state(0), installMsg = $state('');
  let fontOpts = $derived([
    { value: '', label: t('跟随系统原生 UI（推荐）', 'System Native UI') },
    ...(activePreset && activePreset.family ? [{ value: typo.font_family, label: activePreset.label }] : []),
    ...systemFonts.filter((f) => f !== typo.font_family).map((f) => ({ value: f, label: f })),
  ]);

  $effect(() => subscribeHost((data) => {
    const ev = data.event as string | undefined;
    if (ev === 'font_install_progress') {
      installingId = String(data.preset_id || installingId); installPct = Number(data.percent || 0); installMsg = String(data.message || ''); presetWarn = '';
    } else if (ev === 'font_install_result') {
      const ok = !!data.ok, pid = String(data.preset_id || ''), fam = String(data.family || '');
      const list = Array.isArray(data.system_fonts) ? (data.system_fonts as string[]) : null;
      installingId = ''; installPct = 0;
      if (list) onFontsUpdated?.(ok && fam && !list.some((f) => f.toLowerCase() === fam.toLowerCase()) ? [fam, ...list] : list);
      if (ok) {
        const target = FONT_PRESETS.find((x) => x.id === pid);
        if (target) setTypo({ font_family: target.family, title_weight: target.tw, subtitle_weight: target.sw });
        installMsg = t(`已安装并启用「${fam}」`, `Applied "${fam}"`);
      } else { installMsg = ''; presetWarn = String(data.message || t('安装失败', 'Failed')); }
    }
  }));

  function setTypo(patch: Partial<TypographyConfig>) { presetWarn = ''; installMsg = ''; cfg.typography = { ...typo, ...patch }; onSave(0); }

  function pickPreset(p: (typeof FONT_PRESETS)[number]) {
    if (installingId) return;
    if (!(!p.family || systemFonts.length === 0 || !!resolveLiveFontFace(p.family, systemFonts))) {
      if (p.dl) {
        presetWarn = ''; installingId = p.id; installPct = 1; installMsg = t(`正在安装「${p.hint}」…`, `Installing "${p.hint}"…`);
        postHost({ cmd: 'install_font_preset', preset_id: p.id });
      } else presetWarn = t(`未装「${p.hint}」`, `Missing "${p.hint}"`);
      return;
    }
    setTypo({ font_family: p.family, title_weight: p.tw, subtitle_weight: p.sw });
  }

  let fontHintText = $derived(presetWarn || installMsg || (!typo.font_family ? t('当前：系统原生 UI', 'Native OS') : resolvedFace ? t(`命中：${resolvedFace}`, `Resolved: ${resolvedFace}`) : t('未命中，已回退默认', 'OS fallback')));
  const wOpts = $derived([['300', t('细 300', '300')], ['400', t('常规 400', '400')], ['500', t('中等 500', '500')], ['600', t('半粗 600', '600')], ['700', t('粗体 700', '700')]].map((x) => ({ value: x[0], label: x[1] })));
  const sOpts = [14, 15, 16, 17, 18].map((n) => ({ value: `${n}`, label: `${n}px` }));
</script>

<div class="tab-head"><h2>{tr(lang, 'h_appearance')}</h2><p class="tab-lead">{tr(lang, 'lead_appearance')}</p></div>

<div class="t-card">
  <div class="t-row col-row" data-setting="theme">
    <div class="t-label">{tr(lang, 'lbl_theme')}</div>
    <div class="thm-grid">
      {#each themes as th}
        <button class="thm-card {cfg.theme === th.id ? 'is-on' : ''}" onclick={() => onThemePick(th.id)}>
          <div class="thm-sw" style:background={th.bg}><div class="sw-b" style:background={th.bar}></div><div class="sw-r" style:background={th.card}><span style:background={th.txt}></span></div><div class="sw-r" style:background={th.card} style:opacity=".65"><span style:background={th.txt}></span></div></div>
          <div class="t-label">{tr(lang, th.nk)}</div><div class="t-desc">{tr(lang, th.dk)}</div>
        </button>
      {/each}
    </div>
  </div>
</div>

<div class="t-card" style="margin-top:14px">
  <SettingRow label={t('搜索结果字体与现代排版', 'Result Typography')} desc={t('自定义字体、字重与字号', 'Font, weight & size')}>
    <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => setTypo(DEF)}>{t('恢复默认', 'Reset')}</button>
  </SettingRow>
  <div class="t-row col-row">
    <div class="tp-box" style:font-family={previewFont}>
      {#each [{ on: true, i: 'T', bg: '', m: t('启动器 · 排版预览', 'Launcher · Preview'), s: t('系统应用 · 次像素', 'App · Subpixel'), k: 'Enter', hi: true }, { on: false, i: 'PDF', bg: 'background:#dc2626', m: t('2026 体验方案.pdf', 'Architecture.pdf'), s: 'Docs · 2.4 MB', k: 'Alt+2', hi: false }] as r}
        <div class="tp-r {r.on ? 'is-on' : ''}"><span class="tp-i" style={r.bg || undefined}>{r.i}</span><div class="tp-m"><div style:font-weight={typo.title_weight} style:font-size="{typo.title_size}px">{#if r.hi}<mark>Tomoyo</mark> {/if}{r.m}</div><div class="tp-s" style:font-weight={typo.subtitle_weight} style:font-size="{Math.max(11, typo.title_size - 3)}px">{r.s}</div></div><span class="t-kbd">{r.k}</span></div>
      {/each}
    </div>
  </div>
  <div class="t-row col-row">
    <div><div class="t-label">{t('一键字体方案', 'Font Presets')}</div><div class="t-desc" style:color={presetWarn ? 'var(--warn)' : installMsg ? 'var(--accent)' : undefined}>{fontHintText}</div></div>
    <div class="chip-grid">
      {#each FONT_PRESETS as p}
        {@const hit = !p.family || systemFonts.length === 0 || !!resolveLiveFontFace(p.family, systemFonts)}
        {@const busy = installingId === p.id}
        <button class="t-chip {typo.font_family === p.family ? 'is-on' : ''} {!hit ? 'is-miss' : ''}" disabled={!!installingId && !busy} title={p.hint || undefined} onclick={() => pickPreset(p)}>
          {p.label}{busy ? ` · ${installPct}%` : !hit ? ` · ${p.dl ? t('安装', 'Install') : t('未装', 'N/A')}` : ''}
        </button>
      {/each}
    </div>
  </div>
  <SettingRow setting="font" label={t('字体选择', 'Font Family')} desc={t('可搜索已装字体', 'Search installed fonts')}>
    <Select value={typo.font_family} options={fontOpts} searchable={true} align="right" minWidth="248px" onchange={(v) => setTypo({ font_family: v })} />
  </SettingRow>
  {#each [{ l: t('标题粗细', 'Title Weight'), o: wOpts, v: typo.title_weight, k: 'title_weight' as const }, { l: t('副标题粗细', 'Subtitle Weight'), o: wOpts.slice(0, 4), v: typo.subtitle_weight, k: 'subtitle_weight' as const }, { l: t('标题字号', 'Title Size'), o: sOpts, v: typo.title_size, k: 'title_size' as const }] as r}
    <SettingRow setting={r.k === 'title_size' ? 'font_size' : r.k === 'title_weight' ? 'font_weight' : undefined} label={r.l}><Segmented options={r.o} value={String(r.v)} onchange={(v) => setTypo({ [r.k]: Number(v) })} /></SettingRow>
  {/each}
</div>

<div class="t-card" style="margin-top:14px">
  <SettingRow setting="win_size" label={tr(lang, 'lbl_width')} desc={tr(lang, 'desc_width')} slider={[cfg.window.width_dip, 520, 1600, 20]} format={(v) => `${v} px`} onslide={(v) => { cfg.window.width_dip = v; onSave(120); }} />
  <SettingRow label={tr(lang, 'lbl_rows')} desc={tr(lang, 'desc_rows')} slider={[cfg.window.max_visible_rows, 4, 18, 1]} format={(v) => (lang === 'en' ? `${v}` : `${v} 行`)} onslide={(v) => { cfg.window.max_visible_rows = v; cfg.window.custom_height_dip = null; onSave(120); }} />
  <SettingRow label={tr(lang, 'lbl_preview_w')} desc={tr(lang, 'desc_preview_w')} slider={[cfg.window.preview_width_dip, 220, 620, 10]} format={(v) => `${v} px`} onslide={(v) => { cfg.window.preview_width_dip = v; onSave(120); }} />
  <SettingRow setting="win_pos" label={tr(lang, 'lbl_pos')} desc={cfg.window.custom_x !== null ? t(`已记忆(${cfg.window.custom_x},${cfg.window.custom_y})`, `Saved(${cfg.window.custom_x},${cfg.window.custom_y})`) : tr(lang, 'pos_auto')}>
    <button class="t-btn t-btn-secondary t-btn-sm" disabled={cfg.window.custom_x === null && (cfg.window.custom_height_dip ?? null) === null} onclick={() => { cfg.window.custom_x = null; cfg.window.custom_y = null; cfg.window.custom_height_dip = null; onSave(0); }}>{tr(lang, 'btn_reset_pos')}</button>
  </SettingRow>
</div>
