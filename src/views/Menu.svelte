<script lang="ts">
  import ActionIcon from './ActionIcon.svelte';
  import HeadPicker from './HeadPicker.svelte';
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { LogicalSize } from '@tauri-apps/api/dpi';
  import {
    ArrowLeft,
    ChevronRight,
    SquareTerminal,
    BarChart3,
    BookOpenText,
    History,
    ListTodo,
    MessageCircle,
    Mic,
    MousePointer2,
    Settings,
  } from 'lucide-svelte';
  import {
    getSettings,
    inTauri,
    openAppWindow,
    listQuickActions,
    runLocalAction,
    setMousePassthrough,
    setPetHead,
    setVoiceInputMode,
    toggleProactiveEnabled,
    toggleStudyEnabled,
  } from '../lib/api';
  import { latestRead, subscriptionScope } from '../lib/events';
  import { errorText } from '../lib/format';
  import type { AppWindow, VoiceMode, QuickAction, PetHead } from '../lib/types';

  let menu: HTMLElement;
  let voiceInputMode = $state<VoiceMode>('disabled');
  let proactive = $state(false);
  let study = $state(false);
  let head = $state<PetHead>('hat');
  let error = $state('');
  let busy = $state(false);
  let request = 0;
  let quick = $state<QuickAction[]>([]);
  let showQuick = $state(false);
  let started = $state('');
  let clearStatus: number | undefined;
  const reloadQuick = latestRead(
    listQuickActions,
    (items) => {
      quick = items;
      if (!items.length) showQuick = false;
    },
    fail,
  );

  function closeQuick() {
    showQuick = false;
    started = '';
    error = '';
  }

  function refreshMenu() {
    closeQuick();
    void reloadQuick();
    void reload();
  }

  function launch(action: QuickAction) {
    if (action.running || busy) return;
    started = '';
    return run(async () => {
      try {
        await runLocalAction(action.id);
        started = '已启动';
        clearTimeout(clearStatus);
        clearStatus = window.setTimeout(() => (started = ''), 2200);
      } finally {
        await reloadQuick();
      }
    });
  }

  const nextMode: Record<VoiceMode, VoiceMode> = {
    disabled: 'continuous',
    continuous: 'push_to_talk',
    push_to_talk: 'disabled',
  };

  function resize() {
    if (!inTauri() || !menu) return;
    const { width, height } = menu.getBoundingClientRect();
    void getCurrentWindow()
      .setSize(new LogicalSize(Math.ceil(width), Math.ceil(height)))
      .catch(fail);
  }
  function fail(e: unknown) {
    error = errorText(e);
  }
  async function reload() {
    if (busy) return;
    const key = ++request;
    error = '';
    try {
      const s = await getSettings();
      if (request !== key) return;
      voiceInputMode = s.voice_input_mode;
      proactive = s.proactive_enabled;
      study = s.study_enabled;
      head = s.pet_head;
    } catch (e) {
      fail(e);
    }
  }
  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('quick-actions-changed', reloadQuick);
    events.on('voice-input-mode-changed', (v) => (voiceInputMode = v));
    events.on('proactive-enabled-changed', (v) => (proactive = v));
    events.on('study-enabled-changed', (v) => (study = v));
    events.on('pet-head-changed', (v) => (head = v));
    const observer = new ResizeObserver(resize);
    observer.observe(menu);
    refreshMenu();
    return () => {
      clearTimeout(clearStatus);
      events.close();
      observer.disconnect();
    };
  });
  async function run(action: () => Promise<unknown>, close = false) {
    if (busy) return;
    ++request;
    busy = true;
    error = '';
    try {
      await action();
      if (close && inTauri()) await getCurrentWindow().hide();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  function openWindow(label: AppWindow) {
    return run(() => openAppWindow(label), true);
  }
  function cycleVoiceInputMode() {
    return run(async () => {
      voiceInputMode = await setVoiceInputMode(nextMode[voiceInputMode]);
    });
  }
  function toggleProactiveFromMenu() {
    return run(async () => {
      proactive = await toggleProactiveEnabled();
    });
  }
  function toggleStudyFromMenu() {
    return run(async () => {
      study = await toggleStudyEnabled();
    });
  }
  function chooseHead(value: PetHead) {
    return run(async () => {
      head = await setPetHead(value);
    });
  }
  function enablePassthroughFromMenu() {
    return run(() => setMousePassthrough(true), true);
  }
</script>

<svelte:window
  onfocus={refreshMenu}
  onblur={closeQuick}
  oncontextmenu={(e) => e.preventDefault()}
/>
<main class="menu-window" bind:this={menu}>
  <div
    class="pet-menu"
    class:with-actions={quick.length > 0}
    role="group"
    aria-label="桌宠菜单"
    aria-busy={busy}
  >
    {#if showQuick && quick.length}
      <button class="back" onclick={closeQuick}>
        <ArrowLeft size={15} /><span>快捷动作</span>
      </button>
      <hr />
      <div class="quick-list">
        {#each quick as action (action.id)}
          <button
            title={action.name}
            disabled={busy || action.running}
            onclick={() => launch(action)}
          >
            <ActionIcon icon={action.icon} size={16} /><span>{action.name}</span>
            {#if action.running}<em>运行中</em>{/if}
          </button>
        {/each}
      </div>
      {#if started}<p class="started" role="status">{started}</p>{/if}
    {:else}
      <HeadPicker compact current={head} select={chooseHead} disabled={busy} />
      <hr />
      <button disabled={busy} onclick={cycleVoiceInputMode}
        ><Mic size={15} /><span>语音输入</span><em
          >{voiceInputMode === 'disabled'
            ? '关'
            : voiceInputMode === 'continuous'
              ? '持续'
              : '按键'}</em
        ></button
      >
      <button disabled={busy} onclick={toggleProactiveFromMenu}
        ><MessageCircle size={15} /><span>主动对话</span><em>{proactive ? '开' : '关'}</em></button
      >
      <button disabled={busy} onclick={toggleStudyFromMenu}
        ><BookOpenText size={15} /><span>日语学习</span><em>{study ? '开' : '关'}</em></button
      >
      {#if quick.length}
        <button
          disabled={busy}
          onclick={() => {
            showQuick = true;
            error = '';
          }}
        >
          <SquareTerminal size={15} /><span>快捷动作</span><ChevronRight size={14} />
        </button>
      {/if}
      <hr />
      <button disabled={busy} onclick={enablePassthroughFromMenu}
        ><MousePointer2 size={15} /><span>启用鼠标穿透</span></button
      >
      <button disabled={busy} onclick={() => openWindow('settings')}
        ><Settings size={15} /><span>打开设置</span></button
      >
      <button disabled={busy} onclick={() => openWindow('todos')}
        ><ListTodo size={15} /><span>查看待办</span></button
      >
      <button disabled={busy} onclick={() => openWindow('history')}
        ><History size={15} /><span>历史会话</span></button
      >
      <button disabled={busy} onclick={() => openWindow('usage')}
        ><BarChart3 size={15} /><span>消耗统计</span></button
      >
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
</main>

<style>
  .menu-window {
    display: flow-root;
    width: max-content;
    padding: 10px 17px 17px;
  }
  .pet-menu {
    min-width: 166px;
    max-width: 216px;
    padding: 5px;
    border-radius: 12px;
    background: #fffaf2;
    box-shadow: 0 6px 16px rgba(50, 35, 24, 0.18);
  }
  .pet-menu p {
    max-width: 190px;
    margin: 4px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .pet-menu button {
    width: 100%;
    display: grid;
    grid-template-columns: 18px max-content auto;
    align-items: center;
    gap: 6px;
    padding: 8px;
    border: 0;
    border-radius: 7px;
    color: #433a32;
    text-align: left;
    white-space: nowrap;
    background: transparent;
  }
  .pet-menu button > span {
    min-width: 0;
  }
  .pet-menu button:hover {
    background: #eee0d2;
  }
  .pet-menu em {
    color: #9b6047;
    font-size: 11px;
    font-style: normal;
  }
  .pet-menu.with-actions {
    width: 204px;
  }
  .with-actions button {
    grid-template-columns: 18px minmax(0, 1fr) max-content;
  }
  .with-actions button > span {
    text-overflow: ellipsis;
    overflow: hidden;
  }
  .quick-list {
    max-height: 185px;
    overflow-y: auto;
  }
  .pet-menu .back {
    color: #804a34;
    font-weight: 600;
  }
  .started {
    color: #386141;
    padding: 4px 8px;
  }
  .pet-menu hr {
    margin: 4px 5px;
    border: 0;
    border-top: 1px solid #e3d8cb;
  }
</style>
