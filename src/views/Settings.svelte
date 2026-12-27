<script lang="ts">
  import { onMount } from 'svelte';
  import { getSettings, saveSettings, inTauri } from '../lib/api';
  import type { AppSettings } from '../lib/types';
  import { createSettings, displaySetting, displayValue, validateSettings } from '../lib/settings';
  import { subscriptionScope } from '../lib/events';
  import { errorText } from '../lib/format';
  import { onWindowActive } from '../lib/window';
  import General from './settings/General.svelte';
  import Memory from './settings/Memory.svelte';
  import Voice from './settings/Voice.svelte';
  import Study from './settings/Study.svelte';
  import ToolHook from './settings/ToolHook.svelte';
  import Mcp from './settings/Mcp.svelte';
  import LocalActions from './settings/LocalActions.svelte';

  const tabs = {
    general: '常规',
    memory: '记忆',
    voice: '语音',
    study: '日语学习',
    toolhook: '编程联动',
    mcp: 'MCP',
    actions: '本地插件',
  };
  type Tab = keyof typeof tabs;
  const keys = Object.keys(tabs) as Tab[];
  let tab = $state<Tab>('general');
  let visited = $state<Partial<Record<Tab, boolean>>>({});
  let settings = $state<AppSettings>(createSettings());
  let bubbleDisplaySeconds = $state(displaySetting('bubbleDisplaySeconds'));
  let loaded = $state(false);
  let saving = $state(false);
  let saved = $state(false);
  let error = $state('');
  let clearTimer: number | undefined;
  function fail(e: unknown) {
    error = errorText(e);
    saved = false;
  }

  async function load() {
    if (loaded) return;
    error = '';
    try {
      settings = await getSettings();
      loaded = true;
    } catch (e) {
      fail(e);
    }
  }

  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('proactive-enabled-changed', (value) => (settings.proactive_enabled = value));
    events.on('study-enabled-changed', (value) => (settings.study_enabled = value));
    events.on('voice-input-mode-changed', (value) => (settings.voice_input_mode = value));
    events.on('pet-outfit-changed', (value) => (settings.pet_outfit = value));
    events.on('pet-head-changed', (value) => (settings.pet_head = value));
    const stop = onWindowActive(load);
    return () => {
      stop();
      events.close();
      window.clearTimeout(clearTimer);
    };
  });

  function select(next: Tab) {
    tab = next;
    visited[next] = true;
    error = '';
    saved = false;
    window.scrollTo(0, 0);
  }

  async function persist(): Promise<boolean> {
    if (saving || !loaded) return false;
    window.clearTimeout(clearTimer);
    saving = true;
    saved = false;
    error = '';
    try {
      validateSettings(settings, bubbleDisplaySeconds);
      settings = await saveSettings($state.snapshot(settings));
      bubbleDisplaySeconds = displayValue('bubbleDisplaySeconds', bubbleDisplaySeconds);
      localStorage.setItem('bubbleDisplaySeconds', String(bubbleDisplaySeconds));
      saved = true;
      clearTimer = window.setTimeout(() => (saved = false), 3000);
      return true;
    } catch (e) {
      fail(e);
      return false;
    } finally {
      saving = false;
    }
  }
</script>

<main class="page settings-page">
  <header>
    <h1>设置</h1>
    {#if !inTauri()}<small>浏览器预览 · 仅当前页面有效</small>{/if}
  </header>
  <nav class="settings-tabs" aria-label="设置分类">
    {#each keys as key}
      <button class:on={tab === key} aria-pressed={tab === key} onclick={() => select(key)}
        >{tabs[key]}</button
      >
    {/each}
  </nav>
  {#if !loaded}
    {#if error}<p class="error" role="alert">{error}</p>
      <button class="ghost-button" onclick={load}>重试</button>
    {:else}<p class="note">正在读取设置…</p>{/if}
  {:else}
    <fieldset disabled={saving}>
      {#if tab === 'general'}
        <General bind:settings bind:bubbleDisplaySeconds {persist} bind:error />
      {:else if tab === 'voice'}
        <Voice bind:settings {persist} bind:error />
      {:else if tab === 'toolhook'}
        <ToolHook bind:settings {persist} bind:error />
      {/if}
      <!-- 只在首次访问时加载。切换分类时保留词条、文档和服务草稿。 -->
      {#if visited.study}<div hidden={tab !== 'study'}><Study bind:settings /></div>{/if}
      {#if visited.memory}<div hidden={tab !== 'memory'}><Memory bind:settings /></div>{/if}
      {#if visited.actions}<div hidden={tab !== 'actions'}><LocalActions /></div>{/if}
      {#if visited.mcp}<div hidden={tab !== 'mcp'}><Mcp /></div>{/if}
    </fieldset>
    {#if tab !== 'mcp' && tab !== 'actions'}
      <footer>
        {#if error}<p class="error" role="alert">{error}</p>{:else if saved}<p
            class="success"
            role="status"
          >
            设置已保存
          </p>{/if}
        <button class="save" onclick={persist} disabled={saving}
          >{saving ? '保存中…' : '保存设置'}</button
        >
      </footer>
    {/if}
  {/if}
</main>

<style>
  .settings-page {
    display: flex;
    flex-direction: column;
    padding-bottom: 0;
  }
  .settings-page header {
    margin-bottom: 12px;
  }
  .settings-tabs {
    position: sticky;
    top: 0;
    z-index: 4;
    background: var(--paper);
  }
  @media (max-width: 555px) {
    .settings-tabs {
      justify-content: space-between;
      gap: 0;
    }
    .settings-tabs button {
      padding-inline: clamp(3px, 1.2vw, 7px);
    }
  }
  @media (max-width: 359px) {
    .settings-tabs {
      justify-content: flex-start;
    }
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    min-inline-size: 0;
    flex: 1;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 10px;
    position: sticky;
    bottom: 0;
    background: var(--paper);
    padding: 12px 0 15px;
    border-top: 1px solid var(--line);
    z-index: 3;
  }
  footer p {
    margin: 0 auto 0 0;
    max-height: 96px;
    overflow: auto;
  }
  footer button {
    flex-shrink: 0;
  }
</style>
