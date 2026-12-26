<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import type { IconName } from '../../lib/ui/iconNodes';
  import tomoyoLogo from '../../assets/tomoyo-logo.png';
  import type { SettingsTabId as TabId } from '../../lib/settings_search';
  import { tr, type Lang } from '../../lib/i18n';

  export type SettingsTabId = TabId;

  interface Props {
    lang: Lang;
    activeTab: SettingsTabId;
    conflictCount: number;
    pluginUpdateCount?: number;
    onSelectTab: (tab: SettingsTabId) => void;
  }

  let { lang, activeTab, conflictCount, pluginUpdateCount = 0, onSelectTab }: Props = $props();

  const navItems: { id: SettingsTabId; key: string; icon: IconName }[] = [
    { id: 'core', key: 'nav_core', icon: 'SlidersHorizontal' },
    { id: 'search', key: 'nav_search', icon: 'Search' },
    { id: 'hotkeys', key: 'nav_hotkeys', icon: 'Keyboard' },
    { id: 'flows', key: 'nav_flows', icon: 'Workflow' },
    { id: 'plugins', key: 'nav_plugins', icon: 'Package' },
    { id: 'system', key: 'nav_system', icon: 'RefreshCw' },
  ];
</script>

<aside class="sidebar">
  <div class="brand">
    <img class="brand-logo" src={tomoyoLogo} alt="Tomoyo" width="32" height="32" draggable="false" />
    <div>
      <div class="brand-name">Tomoyo</div>
      <div class="brand-sub">{tr(lang, 'brand_sub')}</div>
    </div>
  </div>

  <nav class="nav">
    {#each navItems as item}
      <button type="button" data-tab={item.id} class="nav-item {activeTab === item.id ? 'is-active' : ''}" onclick={() => onSelectTab(item.id)}>
        <span class="nav-ico"><Icon name={item.icon} size={15} /></span>
        <span>{tr(lang, item.key)}</span>
        {#if item.id === 'hotkeys' && conflictCount > 0}
          <span class="nav-badge">{conflictCount}</span>
        {:else if item.id === 'plugins' && pluginUpdateCount > 0}
          <span class="nav-badge upd-pill">{pluginUpdateCount}</span>
        {/if}
      </button>
    {/each}
  </nav>

  <div class="side-foot">{tr(lang, 'sidebar_foot')}</div>
</aside>
