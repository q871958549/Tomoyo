<script lang="ts">
  import {
    AppWindow, Code2, FileText, FolderOpen, Hash, Image, Layers, Link2, Palette, Star,
  } from '@lucide/svelte';
  import type { AppCount, ClipCounts, TagCount } from './clipTypes';

  interface Props {
    typeFilter: string;
    pinnedOnly: boolean;
    timeFilter: string;
    appFilter: string;
    tagFilter: string;
    counts: ClipCounts;
    apps: AppCount[];
    tags: TagCount[];
    onSelectType: (tok: string) => void;
    onTogglePinned: () => void;
    onSelectTime: (tok: string) => void;
    onSelectApp: (app: string) => void;
    onSelectTag: (tag: string) => void;
  }

  let {
    typeFilter,
    pinnedOnly,
    timeFilter,
    appFilter,
    tagFilter,
    counts,
    apps,
    tags,
    onSelectType,
    onTogglePinned,
    onSelectTime,
    onSelectApp,
    onSelectTag,
  }: Props = $props();

  const typeFilters: { tok: string; label: string; key: keyof ClipCounts; icon: typeof Layers }[] = [
    { tok: '', label: '全部记录', key: 'all', icon: Layers },
    { tok: '@text', label: '纯文本', key: 'text', icon: FileText },
    { tok: '@img', label: '图片截图', key: 'image', icon: Image },
    { tok: '@link', label: '网址链接', key: 'link', icon: Link2 },
    { tok: '@file', label: '文件 / 路径', key: 'files', icon: FolderOpen },
    { tok: '@code', label: '代码 JSON', key: 'code', icon: Code2 },
    { tok: '@color', label: '色值', key: 'color', icon: Palette },
  ];

  const timeOptions = [
    { tok: '', label: '全部' },
    { tok: '@today', label: '今天' },
    { tok: '@7d', label: '7天' },
    { tok: '@30d', label: '30天' },
  ];
</script>

<aside class="cb-rail">
  <button
    type="button"
    class="rail-btn pin-toggle {pinnedOnly ? 'is-active' : ''}"
    onclick={onTogglePinned}
  >
    <Star size={14} />
    <span class="lbl">仅看置顶</span>
    {#if counts.pinned > 0}<span class="cnt">{counts.pinned}</span>{/if}
  </button>

  <div class="rail-grp">类型</div>
  {#each typeFilters as f}
    {@const Icon = f.icon}
    {@const n = counts[f.key]}
    <button
      type="button"
      class="rail-btn {typeFilter === f.tok ? 'is-active' : ''}"
      onclick={() => onSelectType(f.tok)}
    >
      <Icon size={14} />
      <span class="lbl">{f.label}</span>
      {#if n > 0}<span class="cnt">{n}</span>{/if}
    </button>
  {/each}

  <div class="rail-grp">时间范围</div>
  <div class="time-grid">
    {#each timeOptions as t}
      <button
        type="button"
        class="time-pill {timeFilter === t.tok ? 'is-active' : ''}"
        onclick={() => onSelectTime(t.tok)}
      >
        {t.label}{#if t.tok === '@today' && counts.today > 0} ({counts.today}){/if}
      </button>
    {/each}
  </div>

  {#if apps.length > 0}
    <div class="rail-grp">来源应用</div>
    <div class="facet-list">
      {#each apps as a}
        <button
          type="button"
          class="rail-btn {appFilter === a.app ? 'is-active' : ''}"
          onclick={() => onSelectApp(appFilter === a.app ? '' : a.app)}
          title={a.app}
        >
          <AppWindow size={13} />
          <span class="lbl">{a.app}</span>
          <span class="cnt">{a.count}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="rail-grp">标签</div>
  {#if tags.length > 0}
    <div class="facet-list">
      {#each tags as t}
        <button
          type="button"
          class="rail-btn {tagFilter === t.tag ? 'is-active' : ''}"
          onclick={() => onSelectTag(tagFilter === t.tag ? '' : t.tag)}
          title={`#${t.tag}`}
        >
          <Hash size={13} />
          <span class="lbl">{t.tag}</span>
          <span class="cnt">{t.count}</span>
        </button>
      {/each}
    </div>
  {:else}
    <div class="t-desc" style="padding:4px 8px">暂无标签</div>
  {/if}
</aside>

<style>
  .cb-rail {
    width: 172px; flex-shrink: 0; background: var(--sidebar); border-right: 1px solid var(--border);
    padding: 10px 8px; overflow-y: auto; display: flex; flex-direction: column; gap: 2px;
  }
  .rail-grp { font-size: 11px; font-weight: 600; color: var(--muted); padding: 8px 8px 3px; }
  .rail-btn {
    display: flex; align-items: center; gap: 7px; height: 29px; padding: 0 8px; border: 0;
    border-radius: 6px; background: transparent; color: var(--text-secondary); font-family: inherit;
    font-size: 12.5px; text-align: left; white-space: nowrap; cursor: pointer; width: 100%;
  }
  .pin-toggle { border: 1px solid var(--border); background: var(--surface); margin-bottom: 2px; }
  .rail-btn:hover:not(.is-active) { background: var(--hover); color: var(--text); }
  .rail-btn.is-active { background: var(--accent-soft); color: var(--accent); font-weight: 500; border-color: transparent; }
  .lbl { flex: 1; overflow: hidden; text-overflow: ellipsis; }
  .cnt { font-size: 11px; opacity: 0.72; font-variant-numeric: tabular-nums; }
  .time-grid { display: grid; grid-template-columns: repeat(2, 1fr); gap: 4px; padding: 2px 4px; }
  .time-pill {
    height: 25px; padding: 0 6px; border-radius: 6px; border: 1px solid var(--border);
    background: var(--surface); color: var(--text-secondary); font-family: inherit; font-size: 11.5px; cursor: pointer;
  }
  .time-pill:hover:not(.is-active) { background: var(--hover); color: var(--text); }
  .time-pill.is-active { background: var(--accent-soft); border-color: var(--accent); color: var(--accent); font-weight: 500; }
  .facet-list { display: flex; flex-direction: column; gap: 1px; }
</style>
