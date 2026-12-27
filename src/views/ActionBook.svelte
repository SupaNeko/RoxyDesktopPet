<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Check, GripVertical, LoaderCircle, LocateFixed, Play, X } from 'lucide-svelte';
  import {
    dragActionBook,
    getActionBook,
    listQuickActions,
    resetActionBook,
    runLocalAction,
    setActionBookOpen,
  } from '../lib/api';
  import { latestRead, subscriptionScope } from '../lib/events';
  import { errorText } from '../lib/format';
  import type { QuickAction } from '../lib/types';
  import ActionIcon from './ActionIcon.svelte';

  let panel: HTMLElement;
  let open = $state(false);
  let quick = $state<QuickAction[]>([]);
  let starting = $state('');
  let started = $state('');
  let error = $state('');
  let clearTimer: number | undefined;

  function fail(e: unknown) {
    started = '';
    error = errorText(e);
  }

  const reload = latestRead(listQuickActions, (items) => (quick = items), fail);
  const refresh = latestRead(
    getActionBook,
    ({ available, open: visible }) => {
      const show = visible && available;
      if (show === open) return;
      open = show;
      error = started = '';
      if (open) {
        void reload();
        void tick().then(() => {
          if (open) panel.focus({ preventScroll: true });
        });
      }
    },
    fail,
  );

  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('quick-actions-changed', reload);
    events.on('action-book-changed', refresh);
    void reload();
    void refresh();
    return () => {
      events.close();
      clearTimeout(clearTimer);
    };
  });

  async function launch(action: QuickAction, e: MouseEvent) {
    if (!open || starting || action.running || e.detail > 1) return;
    starting = action.id;
    error = started = '';
    try {
      await runLocalAction(action.id);
      if (!open) return;
      started = action.id;
      clearTimeout(clearTimer);
      clearTimer = window.setTimeout(() => (started = ''), 1800);
    } catch (e) {
      fail(e);
    } finally {
      await reload();
      starting = '';
    }
  }

  function close() {
    if (open) void setActionBookOpen(false).catch(fail);
  }

  function drag(e: PointerEvent) {
    if (!open || e.button !== 0 || !e.isPrimary) return;
    void dragActionBook().catch(fail);
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape') close();
  }}
  oncontextmenu={(e) => e.preventDefault()}
/>
<main class="book-window" inert={!open}>
  <div
    class="palette"
    class:open
    bind:this={panel}
    role="dialog"
    aria-label="快捷动作"
    tabindex="-1"
  >
    <header>
      <div class="drag" role="presentation" onpointerdown={drag} title="按住拖动，松开后记住位置">
        <GripVertical size={16} />
        <h1>快捷动作</h1>
        {#if started}<span role="status"><Check size={13} />已启动</span>{/if}
      </div>
      <button
        class="control"
        title="回到桌宠上方"
        aria-label="回到桌宠上方"
        onclick={() => resetActionBook().catch(fail)}><LocateFixed size={16} /></button
      >
      <button class="control" title="合上魔法书" aria-label="合上魔法书" onclick={close}
        ><X size={17} /></button
      >
    </header>
    <div class="actions" class:single={quick.length === 1} class:pair={quick.length === 2}>
      {#each quick as action (action.id)}
        {@const running = starting === action.id || action.running}
        <button
          class="spell"
          class:running
          aria-busy={running}
          aria-label={action.name + (running ? '，运行中' : '')}
          title={action.name + (running ? ' · 运行中' : '')}
          disabled={!!starting || running}
          onclick={(e) => launch(action, e)}
        >
          <span class="picture"
            ><ActionIcon icon={action.icon} size={quick.length === 1 ? 34 : 28} /></span
          >
          <span class="label">{action.name}</span>
          {#if running}
            <span class="working"><LoaderCircle size={14} /><span>运行中</span></span>
          {:else if quick.length === 1}
            <span class="play"><Play size={16} /></span>
          {/if}
        </button>
      {:else}
        <p>暂无可用动作</p>
      {/each}
    </div>
    {#if error}
      <div class="problem" role="alert">
        <span>{error}</span>
        <button aria-label="关闭提示" class="control" onclick={() => (error = '')}
          ><X size={15} /></button
        >
      </div>
    {/if}
  </div>
</main>

<style>
  :global(html:has(.book-window)) {
    overflow: hidden;
  }
  .book-window {
    height: 100vh;
    padding: 7px 9px 11px;
    user-select: none;
  }
  .palette {
    --bronze: #76442c;
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    border-radius: 15px;
    background: rgb(255 248 233 / 84%);
    color: #433225;
    box-shadow:
      0 4px 10px rgb(38 25 22 / 22%),
      inset 0 0 0 1px rgb(255 253 239 / 94%);
    opacity: 0;
    transform-origin: center bottom;
    transform: translateY(7px) scale(0.93, 0.83);
    transition:
      transform 180ms ease-in,
      opacity 140ms ease-in;
    overflow: hidden;
    outline: none;
  }
  .palette.open {
    opacity: 1;
    transform: none;
    transition:
      transform 310ms cubic-bezier(0.18, 0.8, 0.24, 1),
      opacity 170ms ease-out;
  }
  @starting-style {
    .palette.open {
      opacity: 0;
      transform: translateY(7px) scale(0.93, 0.83);
    }
  }
  header {
    height: 39px;
    flex: none;
    display: flex;
    align-items: center;
    padding: 0 6px 0 0;
    position: relative;
  }
  header::after {
    content: '';
    position: absolute;
    bottom: 0;
    height: 1px;
    left: 12px;
    right: 12px;
    background: #b78e5d66;
    pointer-events: none;
  }
  .drag {
    display: flex;
    flex: 1;
    height: 100%;
    align-items: center;
    gap: 5px;
    padding-left: 10px;
    color: var(--bronze);
    cursor: grab;
    touch-action: none;
  }
  .drag:active {
    cursor: grabbing;
  }
  h1 {
    font-size: 14px;
    font-weight: 650;
    margin: 0;
    color: #503722;
  }
  .drag span {
    display: inline-flex;
    gap: 2px;
    align-items: center;
    margin-left: 6px;
    font-size: 12px;
    color: #2c5e44;
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    color: inherit;
    background: none;
    padding: 0;
    border: none;
    border-radius: 9px;
  }
  button:focus-visible {
    outline-offset: -2px;
  }
  .control {
    width: 31px;
    height: 30px;
    flex: none;
    color: var(--bronze);
  }
  .actions {
    flex: 1;
    min-height: 0;
    padding: 4px 6px 5px;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    grid-auto-rows: 80px;
    gap: 2px;
    overflow: auto;
    overscroll-behavior: contain;
  }
  .actions.pair {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .actions.single {
    grid-template-columns: minmax(0, 1fr);
  }
  .actions p {
    grid-column: 1/-1;
    text-align: center;
    font-size: 13px;
  }
  .spell {
    flex-direction: column;
    gap: 4px;
    padding: 4px 5px;
    position: relative;
    font-size: 12px;
    line-height: 1.35;
    font-weight: 500;
    transition: background-color 120ms ease-out;
  }
  .spell:hover:not(:disabled),
  .control:hover {
    background: rgb(157 98 51 / 13%);
  }
  .spell:active:not(:disabled),
  .control:active {
    background: rgb(157 98 51 / 23%);
  }
  .picture {
    display: grid;
    place-items: center;
    height: 30px;
    flex: none;
  }
  .label {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow-wrap: anywhere;
    overflow: hidden;
    min-width: 0;
    max-width: 100%;
  }
  .single .spell {
    flex-direction: row;
    justify-content: flex-start;
    gap: 14px;
    padding-inline: 14px;
    text-align: left;
    font-size: 14px;
  }
  .single .picture {
    height: 38px;
  }
  .play {
    display: grid;
    color: var(--bronze);
    margin-left: auto;
  }
  .spell.running {
    color: #44371e;
    background: rgb(249 225 176 / 52%);
    opacity: 1;
  }
  .working {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
    font-size: 11px;
    color: #624316;
  }
  .single .working {
    margin-left: auto;
  }
  .working :global(svg) {
    animation: turn 1.3s linear infinite;
  }
  .actions:not(.single) .running .label {
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  .problem {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 6px 7px 6px 12px;
    position: absolute;
    inset: 40px 5px auto;
    max-height: calc(100% - 46px);
    border-radius: 9px;
    color: #8b362c;
    background: #fff1e8;
    font-size: 12px;
    line-height: 1.5;
    overflow: auto;
    overflow-wrap: anywhere;
  }
  @media (prefers-reduced-motion: reduce) {
    .palette,
    .palette.open {
      transform: none;
      transition: opacity 90ms ease-out;
    }
    .working :global(svg) {
      animation: none;
    }
  }
</style>
