<script lang="ts">
  import { onMount } from 'svelte';
  import { Check, RefreshCw } from 'lucide-svelte';
  import { listMemories, updateMemoryDocument } from '../../lib/api';
  import { subscriptionScope, latestRead } from '../../lib/events';
  import { errorText, formatDue } from '../../lib/format';
  import {
    adoptVersion,
    dirty,
    documentLength,
    reconcileEditors,
    startEditor,
    type Editor,
  } from '../../lib/memory';
  import type { AppSettings, MemoryDocument } from '../../lib/types';

  let { settings = $bindable() }: { settings: AppSettings } = $props();
  let editors = $state<Editor[]>([]);
  let selected = $state<MemoryDocument['id']>('profile');
  let loading = $state(true);
  let saving = $state(false);
  let error = $state('');
  let saved = $state(false);

  const current = $derived(editors.find((item) => item.base.id === selected));
  const sourceLabel: Record<MemoryDocument['source'], string> = {
    manual: '手动编辑',
    migration: '旧记忆导入',
    observer: '自动整理',
    initial: '暂无记录',
  };

  function fail(e: unknown) {
    error = errorText(e);
    loading = false;
  }
  const reload = latestRead(
    listMemories,
    (documents) => {
      editors = reconcileEditors(editors, documents);
      loading = false;
    },
    fail,
  );

  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('memory-documents-changed', reload);
    void reload();
    return events.close;
  });

  function select(id: MemoryDocument['id']) {
    selected = id;
    error = '';
    saved = false;
  }

  function resolve(keepDraft: boolean) {
    editors = editors.map((editor) =>
      editor.base.id === selected ? adoptVersion(editor, keepDraft) : editor,
    );
    error = '';
    saved = false;
  }

  async function save() {
    if (!current || saving || current.newer || !dirty(current)) return;
    const { base, draft } = current;
    saving = true;
    error = '';
    saved = false;
    try {
      const doc = await updateMemoryDocument(base.id, draft, base.revision);
      editors = editors.map((e) =>
        e.base.id === doc.id && (e.newer ?? e.base).revision <= doc.revision ? startEditor(doc) : e,
      );
      saved = true;
    } catch (e) {
      fail(e);
      await reload();
    } finally {
      saving = false;
    }
  }
</script>

<section class="documents">
  <div class="heading">
    <h2>记忆文档</h2>
    <button
      class="reload"
      aria-label="重新读取记忆"
      title="重新读取记忆"
      disabled={loading || saving}
      onclick={() => {
        error = '';
        void reload();
      }}><RefreshCw size={15} /></button
    >
  </div>
  <p class="note">
    文档保存在本机。聊天时会把相关片段发给当前模型。每行写一件事，删除内容后保存即可清除这条记录。
  </p>
  {#if loading}
    <p class="note">正在读取文档…</p>
  {:else if current}
    {@const count = documentLength(current.draft)}
    {@const max = Math.max(32000, documentLength(current.base.body))}
    <nav class="chapters" aria-label="记忆分类">
      {#each editors as editor (editor.base.id)}
        <button
          class:chosen={selected === editor.base.id}
          aria-pressed={selected === editor.base.id}
          onclick={() => select(editor.base.id)}
          disabled={saving}>{editor.base.title}{dirty(editor) ? ' *' : ''}</button
        >
      {/each}
    </nav>
    <textarea
      aria-label={current.base.title}
      value={current.draft}
      rows="7"
      disabled={saving}
      oninput={(e) => {
        if (current) {
          current.draft = e.currentTarget.value;
          saved = false;
          error = '';
        }
      }}
      placeholder={'还没有记录。可以写下' + current.base.title + '，也可以在聊天中告诉洛琪希。'}
    ></textarea>
    <div class="meta">
      <span
        >{sourceLabel[current.base.source]}
        {current.base.updated_at ? formatDue(current.base.updated_at) : ''}</span
      >
      <span class:excess={count > max}
        >{count.toLocaleString('zh-CN')} / {max.toLocaleString('zh-CN')} 字</span
      >
    </div>
    {#if current.newer}
      <div class="conflict" role="alert">
        <strong>文档已更新，草稿已保留</strong>
        <p>请对照最新记录修改。保留草稿后，仍需手动保存才会覆盖最新记录。</p>
        <pre>{current.newer.body || '最新文档为空'}</pre>
        <button class="ghost-button" onclick={() => resolve(false)}>放弃草稿，使用最新记录</button>
        <button class="ghost-button" onclick={() => resolve(true)}>保留我的草稿</button>
      </div>
    {:else}
      <div class="actions">
        {#if saved}<span role="status"><Check size={14} />文档已保存</span>{/if}
        {#if dirty(current)}<button
            class="ghost-button"
            disabled={saving}
            onclick={() => resolve(false)}>撤销修改</button
          >{/if}
        <button
          class="test-button"
          disabled={saving || !dirty(current) || count > max}
          onclick={save}>{saving ? '保存中…' : '保存此文档'}</button
        >
      </div>
    {/if}
  {/if}
  {#if error}<p role="alert" class="error">{error}</p>{/if}
</section>
<section>
  <h2>自动整理</h2>
  <button
    class="option"
    class:on={settings.memory_observer_enabled}
    aria-pressed={settings.memory_observer_enabled}
    onclick={() => (settings.memory_observer_enabled = !settings.memory_observer_enabled)}
  >
    <span
      ><strong>整理主会话中的新信息</strong><small
        >{settings.memory_observer_enabled
          ? '定期让当前模型根据你说过的话更新文档'
          : '仅手动编辑，现有记忆仍用于聊天'}</small
      ></span
    >
  </button>
  <label
    >每隔多少条消息整理一次
    <input
      type="number"
      min="2"
      max="500"
      bind:value={settings.memory_observer_interval}
      disabled={!settings.memory_observer_enabled}
    />
  </label>
  <p class="note">
    整理时会将主会话中的用户发言与部分已有文档发给当前模型，不含隔离的学习会话。修改开关或间隔后点“保存设置”，文档内容请单独保存。
  </p>
</section>

<style>
  .heading,
  .meta,
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    justify-content: space-between;
  }
  .documents h2 {
    margin: 0;
  }
  .reload {
    display: grid;
    place-items: center;
    padding: 6px;
    color: var(--accent);
    background: transparent;
    border: 0;
    border-radius: 6px;
  }
  .reload:hover {
    background: #ede1d2;
  }
  .chapters {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin: 16px 0 8px;
  }
  .chapters button {
    border: 0;
    border-radius: 7px;
    background: none;
    padding: 6px 8px;
    color: var(--muted);
    font-size: 12px;
  }
  .chapters button:hover {
    background: #eee4d7;
  }
  .chapters button.chosen {
    background: #eadaca;
    color: #773b29;
    font-weight: 650;
  }
  .documents textarea {
    display: block;
    resize: vertical;
    min-height: 114px;
    line-height: 1.7;
    font-size: 13px;
  }
  .meta {
    font-variant-numeric: tabular-nums;
    margin: 6px 0 12px;
    color: var(--muted);
    font-size: 12px;
  }
  .excess {
    color: #862e21;
  }
  .actions {
    justify-content: flex-end;
  }
  .actions span {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: #38663c;
    margin-right: auto;
  }
  .conflict {
    font-size: 12px;
  }
  .conflict pre {
    max-height: 160px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: inherit;
  }
</style>
