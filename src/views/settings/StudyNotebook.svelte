<script lang="ts">
  import { Plus, Trash2, Pencil, RefreshCw } from 'lucide-svelte';
  import {
    applyStudyChange,
    listGroupWords,
    setStudyGroup,
    reimportWordGroups,
    inTauri,
  } from '../../lib/api';
  import {
    entryChange,
    entryFields,
    filterWords,
    masteryLabels,
    mergeEntry,
    describeVersion,
    type StudyAction,
  } from '../../lib/learning';
  import { errorText, formatDue } from '../../lib/format';
  import type { EntryFields, LearningHome, Mastery, WordItem } from '../../lib/types';
  let { home, busy, run }: { home: LearningHome; busy: boolean; run: StudyAction } = $props();
  const PAGE = 25;
  let selected = $state('');
  let words = $state<WordItem[]>([]);
  let query = $state('');
  let mastery = $state<Mastery | 'all'>('all');
  let shown = $state(PAGE);
  let loading = $state(false);
  let failed = $state('');
  let draft = $state<{ group: string; initial?: WordItem; fields: EntryFields }>();
  let editor = $state<HTMLFormElement>();
  const group = $derived(
    home.groups.find((g) => g.id === selected) ??
      home.groups.find((g) => g.enabled) ??
      home.groups[0],
  );
  const filtered = $derived(filterWords(words, query, mastery));
  const latest = $derived(
    draft?.initial ? words.find((w) => w.id === draft?.initial?.id) : undefined,
  );
  const stale = $derived(
    !!draft?.initial && !loading && latest?.revision !== draft?.initial?.revision,
  );

  function reconcile(keep: boolean) {
    if (!draft?.initial || !latest) return;
    draft.fields = keep ? mergeEntry(draft.initial, draft.fields, latest) : entryFields(latest);
    draft.initial = latest;
  }
  let version = 0;
  async function load(id: string) {
    const request = ++version;
    loading = true;
    failed = '';
    try {
      const list = await listGroupWords(id);
      if (version === request) words = list;
    } catch (e) {
      if (version === request) failed = errorText(e);
    } finally {
      if (version === request) loading = false;
    }
  }
  $effect(() => {
    const id = group?.id;
    if (id) void load(id);
    else words = [];
  });

  function select(id: string) {
    selected = id;
    query = '';
    mastery = 'all';
    shown = PAGE;
    words = [];
  }
  async function choose() {
    const id = group.enabled ? null : group.id;
    selected = group.id;
    await run(async () => {
      await setStudyGroup(id);
      return id ? '已切换复习词本' : '已暂停使用这个词本';
    });
  }
  function begin(item?: WordItem) {
    draft = { initial: item, group: group.id, fields: entryFields(item) };
    requestAnimationFrame(() => {
      editor?.scrollIntoView({ block: 'nearest' });
      editor?.querySelector<HTMLInputElement>('input:not(:disabled)')?.focus();
    });
  }
  async function save() {
    if (!draft || stale || loading || failed || draft.group !== group.id) return;
    const { group: id, fields, initial } = $state.snapshot(draft);
    if (
      await run(() => applyStudyChange(id, entryChange(fields, initial?.id), initial?.revision))
    ) {
      draft = undefined;
      query = '';
      mastery = 'all';
      await load(id);
    }
  }
  function changeMastery(item: WordItem, value: string) {
    if (value === item.mastery || !Object.hasOwn(masteryLabels, value)) return;
    void run(() =>
      applyStudyChange(
        item.group_id,
        { action: 'mark', id: item.id, mastery: value as Mastery },
        item.revision,
      ),
    );
  }
  function archive(item: WordItem) {
    void run(() =>
      applyStudyChange(item.group_id, { action: 'archive', id: item.id }, item.revision),
    );
  }
  function reimport() {
    void run(async () => {
      await reimportWordGroups();
      return '已重新读取 Excel 词表，保留本地修订与答题记录';
    });
  }
</script>

<section>
  <div class="study-head">
    <h2>日语词本</h2>
    <button class="text-action" onclick={reimport} disabled={busy || !!draft || !inTauri()}
      ><RefreshCw size={14} />重新导入 Excel</button
    >
  </div>
  {#if group}
    <div class="book-select">
      <select
        aria-label="浏览词本"
        value={group.id}
        disabled={busy || !!draft}
        onchange={(e) => select(e.currentTarget.value)}
      >
        {#each home.groups as g (g.id)}
          <option value={g.id}
            >{g.name} · {g.word_count} 词{g.enabled ? '（已启用）' : ''}{g.file_missing
              ? ' · 文件缺失'
              : ''}</option
          >
        {/each}
      </select>
      <button
        class="ghost-button"
        onclick={choose}
        disabled={busy || !!draft || (!group.enabled && group.file_missing)}
      >
        {group.enabled ? '取消启用' : '启用此词本'}
      </button>
    </div>
    {#if group.file_missing}<p class="notice">
        找不到 {group.file_name}，放回原文件并重新导入即可继续复习。
      </p>{/if}
    <div class="meter" aria-hidden="true">
      <i class="mastered" style:width={(100 * group.mastered) / Math.max(1, group.word_count) + '%'}
      ></i>
      <i class="shaky" style:width={(100 * group.shaky) / Math.max(1, group.word_count) + '%'}></i>
      <i
        class="forgotten"
        style:width={(100 * group.forgotten) / Math.max(1, group.word_count) + '%'}
      ></i>
    </div>
    <p class="small">
      已掌握 {group.mastered} · 勉强记得 {group.shaky} · 不记得 {group.forgotten} · 未学 {group.unlearned}
    </p>
    <div class="filters">
      <input
        type="search"
        placeholder="搜索单词、假名或释义"
        aria-label="搜索词本"
        bind:value={query}
        oninput={() => (shown = PAGE)}
      />
      <select aria-label="按掌握度筛选" bind:value={mastery} onchange={() => (shown = PAGE)}>
        <option value="all">全部状态</option>
        {#each Object.entries(masteryLabels) as [key, label]}<option value={key}>{label}</option
          >{/each}
      </select>
      <button
        class="test-button"
        disabled={busy || !!draft || group.file_missing}
        onclick={() => begin()}><Plus size={14} />新增</button
      >
    </div>

    {#if draft}
      <form
        class="edit-area"
        bind:this={editor}
        onsubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <div class="study-head">
          <strong>{draft.initial ? '编辑词条' : '新增单词'}</strong>
          <button
            type="button"
            class="text-action"
            disabled={busy}
            onclick={() => (draft = undefined)}>取消编辑</button
          >
        </div>
        <div class="edit-pair">
          <label
            >日语单词<input
              required
              maxlength="80"
              disabled={!!draft.initial}
              bind:value={draft.fields.word}
            /></label
          >
          <label
            >假名<input
              required
              maxlength="100"
              disabled={!!draft.initial}
              bind:value={draft.fields.kana}
            /></label
          >
        </div>
        <label>中文释义<input required maxlength="160" bind:value={draft.fields.meaning} /></label>
        <label>日语例句（选填）<input maxlength="240" bind:value={draft.fields.example} /></label>
        <label>例句翻译<input maxlength="240" bind:value={draft.fields.example_zh} /></label>
        {#if stale}
          <div class="notice" role="alert">
            {#if latest}
              <strong>词条已更新，以下是最新内容</strong>
              <p style="white-space: pre-wrap">{describeVersion(latest)}</p>
              <p>保留草稿时，只会合并你修改过的释义或整组例句。</p>
              <div class="study-actions">
                <button class="ghost-button" type="button" onclick={() => reconcile(false)}
                  >使用最新词条</button
                >
                <button class="ghost-button" type="button" onclick={() => reconcile(true)}
                  >保留草稿继续修改</button
                >
              </div>
            {:else}
              这个词已移除，草稿仍保留在这里。可以先在回收站恢复词条。
            {/if}
          </div>
        {/if}
        <button class="test-button" disabled={busy || loading || !!failed || stale}>保存词条</button
        >
      </form>
    {/if}
    {#if failed}
      <p class="error" role="alert">{failed}</p>
      <button class="ghost-button" onclick={() => load(group.id)}>重试</button>
    {:else if loading && !words.length}<p class="note">正在读取词条…</p>
    {:else if !filtered.length}<p class="notice">
        {words.length ? '没有匹配的单词。' : '词本还是空的，可以新增单词或交给洛琪希整理。'}
      </p>
    {:else}
      <ul class="dotted-list">
        {#each filtered.slice(0, shown) as item (item.id)}
          <li>
            <div class="word-head">
              <div>
                <strong lang="ja">{item.word}</strong>
                <span class="kana" lang="ja">{item.kana}</span>
              </div>
              <select
                aria-label={'调整掌握度 ' + item.word}
                value={item.mastery}
                disabled={busy || !!draft}
                onchange={(e) => changeMastery(item, e.currentTarget.value)}
              >
                {#each Object.entries(masteryLabels) as [key, label]}<option value={key}
                    >{label}</option
                  >{/each}
              </select>
            </div>
            <p class="meaning">{item.meaning}</p>
            {#if item.example}
              <p class="example"><span lang="ja">{item.example}</span><br />{item.example_zh}</p>
            {/if}
            <div class="word-actions">
              <span class="muted"
                >对 {item.correct_count} · 错 {item.wrong_count}{item.mastery_override
                  ? ' · 自评'
                  : ''}
                {#if item.next_review_at}
                  · 下次 {formatDue(item.next_review_at)}{/if}</span
              >
              <div>
                <button
                  class="text-action"
                  aria-label={'编辑 ' + item.word}
                  disabled={busy || !!draft}
                  onclick={() => begin(item)}><Pencil size={13} />编辑</button
                >
                <button
                  class="text-action danger"
                  aria-label={'移除 ' + item.word}
                  disabled={busy || !!draft}
                  onclick={() => archive(item)}><Trash2 size={13} />移除</button
                >
              </div>
            </div>
          </li>
        {/each}
      </ul>
      {#if filtered.length > shown}
        <button class="ghost-button" onclick={() => (shown += PAGE)}
          >显示更多（剩余 {filtered.length - shown}）</button
        >
      {/if}
    {/if}
  {/if}
  <p class="note">
    词本操作立即生效。移除的词在「整理记录」中可以找回。导入时，请把 .xlsx 放在
    data/wordgroups，前三列依次为单词、假名、中文释义。
  </p>
</section>

<style>
  .book-select,
  .filters,
  .word-head,
  .word-actions,
  .word-actions div {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .book-select select,
  .filters input {
    flex: 1 1 145px;
  }
  .filters select,
  .word-head select {
    width: auto;
    padding: 6px 8px;
  }
  .filters .test-button {
    padding: 8px 10px;
  }
  .meter {
    margin: 14px 0 6px;
    background: #dfd5c8;
    border-radius: 4px;
    height: 6px;
    display: flex;
    overflow: hidden;
  }
  .mastered {
    background: #537557;
  }
  .shaky {
    background: #c59641;
  }
  .forgotten {
    background: #a4584c;
  }
  p.small {
    margin: 0 0 14px;
  }
  .word-head,
  .word-actions {
    justify-content: space-between;
  }
  .word-head strong {
    font-size: 18px;
  }
  .kana {
    font-size: 13px;
    color: var(--muted);
    margin-left: 5px;
  }
  .meaning {
    margin: 3px 0 7px;
  }
  .example {
    font-size: 13px;
    line-height: 1.65;
    color: var(--muted);
    margin: 7px 0 10px;
    padding-left: 10px;
    border-left: 2px solid var(--line);
  }
  .example span {
    color: var(--ink);
    font-size: 14px;
  }
  .word-actions div {
    gap: 15px;
  }
</style>
