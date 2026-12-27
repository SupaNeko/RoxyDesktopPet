<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    Copy,
    Pencil,
    Pin,
    PinOff,
    Play,
    Plus,
    Square,
    SquareTerminal,
    Trash2,
  } from 'lucide-svelte';
  import {
    cancelLocalAction,
    getLocalActions,
    inTauri,
    runLocalAction,
    updateLocalActions,
  } from '../../lib/api';
  import { latestRead, subscriptionScope } from '../../lib/events';
  import { errorText } from '../../lib/format';
  import { runLabels, workingDirectory, writingGuide } from '../../lib/localActions';
  import type { LocalAction, LocalActionChange, LocalActionSnapshot } from '../../lib/types';
  import ActionIcon from '../ActionIcon.svelte';
  import LocalActionForm from './LocalActionForm.svelte';

  type Panel =
    | { kind: 'edit'; action?: LocalAction; revision: number }
    | { kind: 'trust' | 'remove'; action: LocalAction; revision: number };

  let snapshot = $state<LocalActionSnapshot>();
  let panel = $state<Panel | null>(null);
  let busy = $state(false);
  let error = $state('');
  let feedback = $state('');
  let manualCopy = $state(false);
  let copyBox = $state<HTMLTextAreaElement>();
  let clearTimer: number | undefined;
  const list = $derived(
    [...(snapshot?.actions ?? [])].sort((a, b) => Number(b.pinned) - Number(a.pinned)),
  );

  function fail(e: unknown) {
    error = errorText(e);
    feedback = '';
  }

  const refresh = latestRead(getLocalActions, (next) => (snapshot = next), fail);

  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('local-actions-changed', refresh);
    window.addEventListener('focus', refresh);
    void refresh();
    return () => {
      window.removeEventListener('focus', refresh);
      events.close();
      clearTimeout(clearTimer);
    };
  });

  function flash(text: string) {
    clearTimeout(clearTimer);
    feedback = text;
    clearTimer = window.setTimeout(() => (feedback = ''), 3200);
  }

  function open(next: Panel | null) {
    panel = next;
    feedback = error = '';
    manualCopy = false;
    window.scrollTo(0, 0);
  }

  async function copyGuide() {
    error = '';
    try {
      await navigator.clipboard.writeText(writingGuide);
      manualCopy = false;
      flash('编写说明已复制');
    } catch {
      manualCopy = true;
      await tick();
      copyBox?.select();
    }
  }

  async function perform(task: () => Promise<void>, done?: () => void) {
    if (busy) return;
    error = feedback = '';
    busy = true;
    try {
      await task();
      done?.();
    } catch (e) {
      fail(e);
    } finally {
      await refresh();
      busy = false;
    }
  }

  async function change(value: LocalActionChange) {
    if (!snapshot || busy) return;
    // 用户看到的确认页与登记修订号绑定。切焦点或收到通知时，不能暗中换掉待确认的运行目标。
    const revision = panel?.revision ?? snapshot.revision;
    await perform(
      () => updateLocalActions(revision, value),
      () => {
        if (panel) open(null);
        if (value.type === 'remove') flash('已移除登记，原文件已保留');
        if (value.type === 'save') flash('动作已保存');
        if (value.type === 'trust') flash('动作已启用');
      },
    );
  }

  function run(action: LocalAction) {
    return perform(() => runLocalAction(action.id));
  }
</script>

{#snippet details(action: LocalAction)}
  <dl class="configuration">
    <dt>程序</dt>
    <dd><code>{action.program}</code></dd>
    <dt>参数</dt>
    <dd>
      {#if action.args.length}
        <ol>
          {#each action.args as arg}
            <li>
              {#if arg === ''}<em>空字符串</em>{:else}<code>{arg}</code>{/if}
            </li>
          {/each}
        </ol>
      {:else}无参数{/if}
    </dd>
    <dt>工作目录</dt>
    <dd>
      <code>{workingDirectory(action)}</code>{#if !action.cwd}<small>程序所在目录</small>{/if}
    </dd>
    <dt>超时</dt>
    <dd>{action.timeoutSec} 秒</dd>
  </dl>
{/snippet}

<section class="local-actions" aria-label="本地插件" aria-busy={busy}>
  {#if error}
    <p class="error" role="alert">{error}</p>
    {#if !snapshot}<button
        class="ghost-button"
        onclick={() => {
          error = '';
          void refresh();
        }}>重试</button
      >{/if}
  {:else if feedback}
    <p class="success" role="status">{feedback}</p>
  {/if}
  {#if !snapshot}
    {#if !error}<p class="note">正在读取本机登记…</p>{/if}
  {:else if panel?.kind === 'edit'}
    <LocalActionForm
      original={panel.action}
      {busy}
      back={() => open(null)}
      save={(draft) => change({ type: 'save', draft })}
    />
  {:else if panel}
    {@const action = panel.action}
    {@const trust = panel.kind === 'trust'}
    <h2>{trust ? '确认信任' : '移除动作'} · {action.name}</h2>
    {#if trust}
      <p class="caution">
        程序和脚本会以你的 Windows
        用户权限运行，可以访问文件和网络。桌宠不提供沙箱。信任包括这些路径以后被替换或修改的内容。
      </p>
    {:else}
      <p class="note">只移除这条登记和最近结果。程序、脚本和它们的文件都会保留。</p>
    {/if}
    {@render details(action)}
    {#if trust}
      <p class="note">
        请核对完整参数和工作目录，确认已在终端验证过脚本。程序、参数或工作目录变动后需重新确认。
      </p>
    {/if}
    <div class="buttons confirm">
      <button class="ghost-button" disabled={busy} onclick={() => open(null)}>返回</button>
      <button
        class="save"
        disabled={busy}
        onclick={() => change({ type: trust ? 'trust' : 'remove', id: action.id })}
        >{trust ? '确认信任并启用' : '确认移除'}</button
      >
    </div>
  {:else}
    {@const revision = snapshot.revision}
    {@const enabled = snapshot.enabled}
    <button
      class="option master"
      class:on={enabled}
      disabled={busy}
      aria-pressed={enabled}
      onclick={() => change({ type: 'master', enabled: !enabled })}
    >
      <span
        >启用本地插件<small
          >{enabled
            ? '点桌宠旁的魔法书或右键菜单运行。关闭会取消所有运行中的动作。'
            : '已关闭。可先登记和核对动作，打开后才能试运行。'}</small
        ></span
      >
    </button>
    {#if !list.length}
      <div class="empty">
        <SquareTerminal size={29} strokeWidth={1.6} />
        <h2>还没有快捷动作</h2>
        <p>添加已在终端验证过的脚本。启用动作和总开关后，点击桌宠旁的魔法书就能运行。</p>
      </div>
    {/if}
    <div class="buttons toolbar" class:center={!list.length}>
      <button class="test-button" disabled={busy} onclick={() => open({ kind: 'edit', revision })}
        ><Plus size={15} />添加动作</button
      >
      <button class="ghost-button" disabled={busy} onclick={copyGuide}
        ><Copy size={14} />复制给 AI 的编写说明</button
      >
    </div>
    {#if manualCopy}
      <label
        >请按 Ctrl+C 复制说明<textarea readonly rows="6" bind:this={copyBox} value={writingGuide}
        ></textarea></label
      >
    {/if}

    {#each list as action (action.id)}
      {@const last = action.lastRun}
      {@const running = last?.status === 'running'}
      <article class="local-action" aria-label={action.name}>
        <div class="heading">
          <ActionIcon icon={action.icon} size={20} />
          <strong>{action.name}</strong>
          <small class:enabled={action.enabled}>{action.enabled ? '已启用' : '未启用'}</small>
          <div class="tools">
            <button
              class="icon"
              aria-pressed={action.pinned}
              title={action.pinned ? '取消置顶' : '置顶'}
              aria-label={action.pinned ? '取消置顶' : '置顶'}
              disabled={busy}
              onclick={() => change({ type: 'pin', id: action.id, pinned: !action.pinned })}
            >
              {#if action.pinned}<PinOff size={15} />{:else}<Pin size={15} />{/if}
            </button>
            <button
              class="icon"
              title="编辑"
              aria-label="编辑"
              disabled={busy || running}
              onclick={() => open({ kind: 'edit', action, revision })}><Pencil size={15} /></button
            >
            <button
              class="icon"
              title="移除"
              aria-label="移除"
              disabled={busy || running}
              onclick={() => open({ kind: 'remove', action, revision })}
              ><Trash2 size={15} /></button
            >
          </div>
        </div>
        <details>
          <summary>查看运行配置</summary>
          {@render details(action)}
        </details>
        {#if last}
          <div
            class="recent"
            class:bad={last.status === 'failed' || last.status === 'timedOut'}
            role="status"
          >
            <div>
              <strong>{runLabels[last.status]}</strong><small
                >{new Date(last.finishedAt ?? last.startedAt).toLocaleString()}</small
              >
            </div>
            <p>{last.message}</p>
            {#if last.status === 'failed' || last.status === 'timedOut'}
              <p class="note">请在终端使用相同的程序、参数和工作目录复现，并检查脚本依赖。</p>
            {/if}
          </div>
        {/if}
        <div class="buttons controls">
          {#if running && last}
            <button
              class="ghost-button"
              disabled={busy}
              onclick={() => perform(() => cancelLocalAction(action.id, last.runId))}
              ><Square size={13} />取消运行</button
            >
          {:else if action.enabled}
            <button
              class="test-button"
              disabled={busy || !enabled || !inTauri()}
              title={!enabled
                ? '请先打开总开关'
                : !inTauri()
                  ? '请在桌面应用中试运行'
                  : '使用已登记的固定参数运行'}
              onclick={() => run(action)}><Play size={14} />试运行</button
            >
          {/if}
          {#if action.enabled}
            <button
              class="ghost-button"
              disabled={busy}
              onclick={() => change({ type: 'disable', id: action.id })}>停用</button
            >
          {:else}
            <button
              class="test-button"
              disabled={busy || running}
              onclick={() => open({ kind: 'trust', action, revision })}>核对并启用</button
            >
          {/if}
        </div>
      </article>
    {/each}
    <aside>
      <p>只添加可信脚本。它们拥有你当前的用户权限，解释器、依赖和更新由你管理。</p>
      <p>最多同时运行两个动作。取消、停用或退出桌宠只会停止直接启动的进程，无法撤销已有操作。</p>
      {#if list.length}<p>最近结果只保留到桌宠退出。脚本输出不会进入聊天、记忆或语音。</p>{/if}
    </aside>
  {/if}
</section>

<style>
  .local-actions {
    padding-bottom: 20px;
  }
  .master small {
    color: var(--muted);
    font-size: 12px;
  }
  .empty {
    text-align: center;
    padding: 42px 12px 0;
    color: var(--accent);
  }
  .empty h2 {
    margin: 10px 0 5px;
    font-size: 16px;
    color: var(--ink);
  }
  .empty p {
    margin: 0 auto;
    max-width: 305px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.7;
  }
  .buttons,
  .tools,
  .heading,
  .buttons button,
  .icon,
  .recent div {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .buttons {
    flex-wrap: wrap;
  }
  .buttons button,
  .icon {
    gap: 5px;
    justify-content: center;
  }
  .center {
    justify-content: center;
  }
  .toolbar {
    margin: 17px 0 12px;
  }
  .confirm {
    margin-top: 20px;
    justify-content: flex-end;
  }
  .caution {
    padding: 12px 14px;
    font-size: 13px;
    line-height: 1.65;
    border-radius: 9px;
    background: #efe1cd;
    color: #704725;
  }
  .local-action {
    border: 1px solid var(--border);
    background: var(--field);
    padding: 12px 14px;
    border-radius: 11px;
    margin-top: 12px;
  }
  .heading :global(svg),
  .heading :global(img) {
    flex-shrink: 0;
  }
  .heading strong {
    font-size: 15px;
    min-width: 0;
  }
  .heading small {
    color: var(--muted);
    flex: none;
  }
  .heading .enabled {
    color: #376143;
  }
  .tools {
    margin-left: auto;
    gap: 2px;
  }
  .icon {
    background: none;
    color: var(--muted);
    border: 0;
    padding: 7px;
    border-radius: 7px;
  }
  .icon:hover,
  .icon[aria-pressed='true'] {
    background: #eee2d4;
    color: var(--accent);
  }
  summary {
    cursor: pointer;
    font-size: 12px;
    color: var(--accent);
    padding: 6px 0;
  }
  .configuration {
    display: grid;
    grid-template-columns: 4.5em minmax(0, 1fr);
    gap: 10px 8px;
    padding: 14px;
    margin: 12px 0;
    border: 1px solid var(--line);
    background: var(--field);
    border-radius: 9px;
    font-size: 13px;
  }
  details .configuration {
    background: var(--paper);
    margin-top: 3px;
  }
  dt,
  dd small,
  .recent small,
  aside {
    color: var(--muted);
  }
  dd {
    margin: 0;
    min-width: 0;
  }
  dd small {
    display: block;
    font-size: 11px;
  }
  dd code {
    white-space: break-spaces;
    overflow-wrap: anywhere;
    unicode-bidi: plaintext;
    font-family: Consolas, 'Microsoft YaHei UI', monospace;
  }
  dd ol {
    margin: 0;
    padding-left: 1.8em;
  }
  dd li + li {
    margin-top: 6px;
  }
  .controls {
    justify-content: flex-end;
    margin-top: 8px;
  }
  .controls button {
    font-size: 12px;
    padding: 6px 11px;
  }
  .recent {
    padding: 9px 11px;
    background: #efece1;
    font-size: 13px;
    margin-top: 5px;
    border-radius: 7px;
  }
  .recent small {
    font-size: 11px;
  }
  .recent p,
  aside p {
    margin: 4px 0;
  }
  .recent.bad {
    background: #f5e4da;
    color: #843e28;
  }
  aside {
    border-top: 1px solid var(--line);
    margin-top: 22px;
    padding-top: 10px;
    font-size: 12px;
    line-height: 1.65;
  }
  @media (max-width: 395px) {
    .toolbar button {
      font-size: 12px;
      padding: 8px 10px;
    }
    .configuration {
      grid-template-columns: minmax(0, 1fr);
      gap: 4px;
    }
    dt:not(:first-child) {
      margin-top: 7px;
    }
  }
</style>
