<script lang="ts">
  import { RotateCcw } from 'lucide-svelte';
  import { applyStudyChange, listStudyChanges, undoStudyChange } from '../../lib/api';
  import { describeVersion, type StudyAction } from '../../lib/learning';
  import { errorText, formatDue } from '../../lib/format';
  import type { LearningHome, StudyChange, WordItem } from '../../lib/types';
  let { home, busy, run }: { home: LearningHome; busy: boolean; run: StudyAction } = $props();
  const actions = {
    add: '新增',
    edit: '修订',
    archive: '移除',
    restore: '恢复',
    mark: '调整掌握度',
    preferences: '调整',
    undo: '撤销',
  };
  const sources = {
    manual: '手动',
    chat: '聊天',
    agent: '委托整理',
    auto: '自动整理',
    undo: '手动撤销',
  };
  let trash = $state(false);
  let earlier = $state<StudyChange[]>([]);
  let loading = $state(false),
    end = $state(false);
  let error = $state('');
  let generation = 0;
  const rows = $derived([...home.changes, ...earlier]);
  $effect(() => {
    const latest = home.changes;
    generation++;
    earlier = [];
    end = latest.length < 30;
    loading = false;
    error = '';
  });
  async function more() {
    const id = rows.at(-1)?.id;
    if (!id || loading || end) return;
    const request = ++generation;
    loading = true;
    error = '';
    try {
      const page = await listStudyChanges(id);
      if (generation !== request) return;
      earlier.push(...page);
      end = page.length < 30;
    } catch (e) {
      if (generation === request) error = errorText(e);
    } finally {
      if (generation === request) loading = false;
    }
  }
  function restore(item: WordItem) {
    void run(() =>
      applyStudyChange(item.group_id, { action: 'restore', id: item.id }, item.revision),
    );
  }
</script>

<section>
  <div class="study-head">
    <h2>{trash ? '回收站' : '最近的整理'}</h2>
    <button class="ghost-button" onclick={() => (trash = !trash)}
      >{trash ? '返回整理记录' : '回收站（' + home.archived.length + '）'}</button
    >
  </div>
  {#if trash}
    <p class="note">恢复时保留原来的掌握度和答题统计。</p>
    {#if !home.archived.length}<p class="notice">回收站为空。</p>{/if}
    <ul class="dotted-list">
      {#each home.archived as item (item.id)}
        <li>
          <div class="study-head">
            <strong lang="ja">{item.word}（{item.kana}）</strong>
            <button
              class="text-action"
              disabled={busy}
              onclick={() => restore(item)}
              aria-label={'恢复 ' + item.word}><RotateCcw size={14} />恢复</button
            >
          </div>
          <p>{item.meaning}</p>
          <span class="muted"
            >{home.groups.find((g) => g.id === item.group_id)?.name} · {formatDue(
              item.archived_at ?? 0,
            )}</span
          >
        </li>
      {/each}
    </ul>
  {:else}
    <p class="note">可以撤销每个词或偏好的最新修改。该词有新作答或修订后，旧版本仅供查阅。</p>
    {#if !rows.length}<p class="notice">
        还没有修改。聊天、手动编辑和后台整理都会在这里留记录。
      </p>{/if}
    <ul class="dotted-list">
      {#each rows as row (row.id)}
        <li>
          <div class="study-head">
            <strong class="small-title">{actions[row.action]} · {row.label}</strong>
            {#if row.can_undo}<button
                class="text-action"
                aria-label={'撤销变更 ' + row.label}
                disabled={busy}
                onclick={() => run(() => undoStudyChange(row.id))}
                ><RotateCcw size={14} />撤销</button
              >{/if}
          </div>
          <span class="muted"
            >{formatDue(row.created_at)} · {sources[row.source]}{row.run_id
              ? ' · 任务 #' + row.run_id
              : ''}</span
          >
          <details class="details">
            <summary>查看变更</summary>
            <p><strong>修改前</strong><br />{describeVersion(row.before)}</p>
            <p><strong>修改后</strong><br />{describeVersion(row.after)}</p>
          </details>
        </li>
      {/each}
    </ul>
    {#if error}<p role="alert" class="error">{error}</p>{/if}
    {#if !end}<button class="ghost-button" onclick={more} disabled={loading}
        >{loading ? '正在读取…' : '更早的记录'}</button
      >{/if}
  {/if}
</section>

<style>
  .dotted-list li .study-head {
    margin: 0;
  }
  .dotted-list li p {
    margin: 4px 0;
  }
  .details p {
    border-left: 2px solid var(--line);
    padding: 4px 12px;
  }
</style>
