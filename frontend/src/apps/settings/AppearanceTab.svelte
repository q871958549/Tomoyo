<script lang="ts">
  import { tr, type Lang } from '../../lib/i18n';
  import { formatFontStack, postHost, resolveLiveFontFace, subscribeHost } from '../../lib/ipc';
  import type { TomoyoConfig, TypographyConfig } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Slider from '../../lib/ui/Slider.svelte';

  interface Props { cfg: TomoyoConfig; lang: Lang; systemFonts?: string[]; onFontsUpdated?: (list: string[]) => void; onThemePick: (name: string) => void; onSave: (delayMs?: number) => void; }
  let { cfg = $bindable(), lang, systemFonts = [], onFontsUpdated, onThemePick, onSave }: Props = $props();
  const t = (zh: string, en: string) => (lang === 'en' ? en : zh);

  const themes = [
    { id: 'light', nameKey: 'thm_light', descKey: 'thm_light_d', bg: '#F4F5F8', card: '#FFF', txt: '#1E293B', bar: '#4F6AF5' },
    { id: 'dark', nameKey: 'thm_dark', descKey: 'thm_dark_d', bg: '#16161B', card: '#222', txt: '#E2E8F0', bar: '#3B82F6' },
    { id: 'midnight', nameKey: 'thm_mid', descKey: 'thm_mid_d', bg: '#0E111B', card: '#171C2D', txt: '#DCE2F2', bar: '#6366F1' },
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
  let presetWarn = $state('');
  let installingId = $state(''), installPct = $state(0), installMsg = $state('');
  let fontOpts = $derived([
    { value: '', label: t('跟随系统原生 UI（推荐）', 'System Native UI (Recommended)') },
    ...(activePreset && activePreset.family ? [{ value: typo.font_family, label: activePreset.label }] : []),
    ...systemFonts.filter((f) => f !== typo.font_family).map((f) => ({ value: f, label: f })),
  ]);

  $effect(() => subscribeHost((data) => {
    const ev = data.event as string | undefined;
    if (ev === 'font_install_progress') {
      installingId = String(data.preset_id || installingId);
      installPct = Number(data.percent || 0);
      installMsg = String(data.message || '');
      presetWarn = '';
    } else if (ev === 'font_install_result') {
      const ok = !!data.ok;
      const pid = String(data.preset_id || '');
      const list = Array.isArray(data.system_fonts) ? (data.system_fonts as string[]) : null;
      installingId = '';
      installPct = 0;
      const fam = String(data.family || '');
      if (list) onFontsUpdated?.(ok && fam && !list.some((f) => f.toLowerCase() === fam.toLowerCase()) ? [fam, ...list] : list);
      if (ok) {
        const target = FONT_PRESETS.find((x) => x.id === pid);
        if (target) setTypo({ font_family: target.family, title_weight: target.tw, subtitle_weight: target.sw });
        installMsg = t(`已安装并启用「${String(data.family || '')}」`, `Installed & applied "${String(data.family || '')}"`);
      } else {
        installMsg = '';
        presetWarn = String(data.message || t('字体安装失败，已保持当前字体', 'Font install failed'));
      }
    }
  }));

  function setTypo(patch: Partial<TypographyConfig>) {
    presetWarn = '';
    installMsg = '';
    cfg.typography = { ...typo, ...patch };
    onSave(0);
  }

  function pickPreset(p: (typeof FONT_PRESETS)[number]) {
    if (installingId) return;
    const hit = !p.family || systemFonts.length === 0 || !!resolveLiveFontFace(p.family, systemFonts);
    if (!hit) {
      if (p.dl) {
        presetWarn = '';
        installingId = p.id;
        installPct = 1;
        installMsg = t(`正在免重启安装「${p.hint}」…`, `Installing "${p.hint}"…`);
        postHost({ cmd: 'install_font_preset', preset_id: p.id });
      } else {
        presetWarn = t(`未装「${p.hint}」，已保持当前字体`, `Missing "${p.hint}"; kept current`);
      }
      return;
    }
    setTypo({ font_family: p.family, title_weight: p.tw, subtitle_weight: p.sw });
  }

  const wOpts = $derived([
    ['300', t('细 300', '300')], ['400', t('常规 400', '400')],
    ['500', t('中等 500', '500')], ['600', t('半粗 600', '600')],
    ['700', t('粗体 700', '700')],
  ].map(([value, label]) => ({ value, label })));
  const sOpts = [14, 15, 16, 17, 18].map((n) => ({ value: `${n}`, label: `${n}px` }));
  const posText = $derived(t(`已记忆(${cfg.window.custom_x},${cfg.window.custom_y})`, `Saved(${cfg.window.custom_x},${cfg.window.custom_y})`));
</script>

<div class="tab-head"><h2>{tr(lang, 'h_appearance')}</h2><p class="tab-lead">{tr(lang, 'lead_appearance')}</p></div>

<div class="t-card">
  <div class="t-row col-row">
    <div class="t-label">{tr(lang, 'lbl_theme')}</div>
    <div class="thm-grid">
      {#each themes as th}
        <button type="button" class="thm-card {cfg.theme === th.id ? 'is-on' : ''}" onclick={() => onThemePick(th.id)}>
          <div class="thm-sw" style:background={th.bg}><div class="sw-b" style:background={th.bar}></div><div class="sw-r" style:background={th.card}><span style:background={th.txt}></span></div><div class="sw-r" style:background={th.card} style:opacity=".65"><span style:background={th.txt}></span></div></div>
          <div class="t-label">{tr(lang, th.nameKey)}</div><div class="t-desc">{tr(lang, th.descKey)}</div>
        </button>
      {/each}
    </div>
  </div>
</div>

<div class="t-card" style="margin-top:14px">
  <div class="t-row">
    <div><div class="t-label">{t('搜索结果字体与现代排版', 'Result Typography')}</div><div class="t-desc">{t('自定义字体、字重与字号', 'Font, weight & size')}</div></div>
    <Button size="sm" variant="secondary" onclick={() => setTypo(DEF)}>{t('恢复默认', 'Reset')}</Button>
  </div>
  <div class="t-row col-row">
    <div class="tp-box" style:font-family={previewFont}>
      <div class="tp-r is-on"><span class="tp-i">T</span><div class="tp-m"><div style:font-weight={typo.title_weight} style:font-size="{typo.title_size}px"><mark>Tomoyo</mark> {t('启动器 · 排版预览', 'Launcher · Preview')}</div><div class="tp-s" style:font-weight={typo.subtitle_weight} style:font-size="{Math.max(11, typo.title_size - 3)}px">{t('系统应用 · 次像素', 'App · Subpixel')}</div></div><span class="t-kbd">Enter</span></div>
      <div class="tp-r"><span class="tp-i" style:background="#dc2626">PDF</span><div class="tp-m"><div style:font-weight={typo.title_weight} style:font-size="{typo.title_size}px">{t('2026 体验方案.pdf', 'Architecture.pdf')}</div><div class="tp-s" style:font-weight={typo.subtitle_weight} style:font-size="{Math.max(11, typo.title_size - 3)}px">D:\Docs · 2.4 MB</div></div><span class="t-kbd">Alt+2</span></div>
    </div>
  </div>
  <div class="t-row col-row">
    <div>
      <div class="t-label">{t('一键字体方案', 'Quick Font Presets')}</div>
      <div class="t-desc" style:color={presetWarn ? 'var(--warn)' : installMsg ? 'var(--accent)' : undefined}>
        {#if presetWarn}{presetWarn}
        {:else if installMsg}{installMsg}
        {:else if !typo.font_family}{t('当前：系统原生 UI', 'Active: Native OS')}
        {:else if resolvedFace}{t(`本机命中：${resolvedFace}`, `Resolved: ${resolvedFace}`)}
        {:else}{t('未命中中文字体，已回退系统默认', 'Fallback: OS default')}{/if}
      </div>
    </div>
    <div class="chip-grid">
      {#each FONT_PRESETS as p}
        {@const hit = !p.family || systemFonts.length === 0 || !!resolveLiveFontFace(p.family, systemFonts)}
        {@const busy = installingId === p.id}
        <button type="button" class="t-chip {typo.font_family === p.family ? 'is-on' : ''} {!hit ? 'is-miss' : ''}" disabled={!!installingId && !busy} title={p.hint || undefined} onclick={() => pickPreset(p)}>
          {p.label}{#if busy} · {installPct}%{:else if !hit} · {p.dl ? t('点击安装', 'Install') : t('未装', 'N/A')}{/if}
        </button>
      {/each}
    </div>
  </div>
  <div class="t-row">
    <div><div class="t-label">{t('字体选择', 'Font Family')}</div><div class="t-desc">{t('可搜索本机已装字体', 'Search installed fonts')}</div></div>
    <Select value={typo.font_family} options={fontOpts} searchable={true} align="right" minWidth="248px" onchange={(v) => setTypo({ font_family: v })} />
  </div>
  <div class="t-row"><div class="t-label">{t('标题粗细', 'Title Weight')}</div><Segmented options={wOpts} value={String(typo.title_weight)} onchange={(v) => setTypo({ title_weight: Number(v) })} /></div>
  <div class="t-row"><div class="t-label">{t('副标题粗细', 'Subtitle Weight')}</div><Segmented options={wOpts.slice(0, 4)} value={String(typo.subtitle_weight)} onchange={(v) => setTypo({ subtitle_weight: Number(v) })} /></div>
  <div class="t-row"><div class="t-label">{t('标题字号', 'Title Size')}</div><Segmented options={sOpts} value={String(typo.title_size)} onchange={(v) => setTypo({ title_size: Number(v) })} /></div>
</div>

<div class="t-card" style="margin-top:14px">
  <div class="t-row"><div><div class="t-label">{tr(lang, 'lbl_width')}</div><div class="t-desc">{tr(lang, 'desc_width')}</div></div><Slider value={cfg.window.width_dip} min={520} max={1600} step={20} format={(v) => `${v} px`} oninput={(v) => { cfg.window.width_dip = v; onSave(120); }} /></div>
  <div class="t-row"><div><div class="t-label">{tr(lang, 'lbl_rows')}</div><div class="t-desc">{tr(lang, 'desc_rows')}</div></div><Slider value={cfg.window.max_visible_rows} min={4} max={18} step={1} format={(v) => (lang === 'en' ? `${v}` : `${v} 行`)} oninput={(v) => { cfg.window.max_visible_rows = v; cfg.window.custom_height_dip = null; onSave(120); }} /></div>
  <div class="t-row"><div><div class="t-label">{tr(lang, 'lbl_preview_w')}</div><div class="t-desc">{tr(lang, 'desc_preview_w')}</div></div><Slider value={cfg.window.preview_width_dip} min={220} max={620} step={10} format={(v) => `${v} px`} oninput={(v) => { cfg.window.preview_width_dip = v; onSave(120); }} /></div>
  <div class="t-row"><div><div class="t-label">{tr(lang, 'lbl_pos')}</div><div class="t-desc">{cfg.window.custom_x !== null ? posText : tr(lang, 'pos_auto')}</div></div><Button size="sm" disabled={cfg.window.custom_x === null && (cfg.window.custom_height_dip ?? null) === null} onclick={() => { cfg.window.custom_x = null; cfg.window.custom_y = null; cfg.window.custom_height_dip = null; onSave(0); }}>{tr(lang, 'btn_reset_pos')}</Button></div>
</div>
