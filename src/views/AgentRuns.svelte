<script lang="ts">
  import { onMount } from 'svelte';
  import { ListChecks, RefreshCw } from 'lucide-svelte';
  import { cancelAgentRun, listAgentRuns } from '../lib/api';
  import { latestRead, subscriptionScope } from '../lib/events';
  import { onWindowActive } from '../lib/window';
  import { errorText, formatDue } from '../lib/format';
  import type { AgentRun } from '../lib/types';
  const kinds = {
    study_auto: '日语自动整理',
    study: '日语学习',
    external: '外部工具',
    general: '分析与整理',
  };
  const states = { running: '进行中', done: '已完成', cancelled: '已取消', error: '未完成' };
  let rows = $state<AgentRun[]>([]);
  let loading = $state(true);
  let cancelling = $state<number>();
  let error = $state('');
  function fail(e: unknown) {
    loading = false;
    error = errorText(e);
  }
  const reload = latestRead(
    listAgentRuns,
    (r) => {
      rows = r;
      loading = false;
    },
    fail,
  );
  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('agent-runs-changed', reload);
    const stop = onWindowActive(reload);
    return () => {
      events.close();
      stop();
    };
  });
  async function cancel(id: number) {
    if (cancelling != null) return;
    cancelling = id;
    error = '';
    try {
      await cancelAgentRun(id);
    } catch (e) {
      fail(e);
    } finally {
      cancelling = undefined;
      await reload();
    }
  }
</script>

<section class="tasks">
  <div class="intro">
    <p>聊天时说“在后台帮我整理一周的读书计划”，就能边聊边等结果。</p>
    <button
      class="ghost-button"
      aria-label="刷新任务"
      onclick={() => {
        error = '';
        void reload();
      }}><RefreshCw size={15} /></button
    >
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if loading}<p class="note">正在读取任务…</p>
  {:else if !rows.length}<div class="todo-empty">
      <ListChecks size={28} /><strong>暂无后台任务</strong>
    </div>
  {:else}
    {#each rows as item (item.id)}
      <article>
        <div class="meta">
          <span>#{item.id} · {kinds[item.kind]} · {formatDue(item.created_at)}</span>
          <strong class:failed={item.status === 'error'} class:running={item.status === 'running'}
            >{states[item.status]}</strong
          >
        </div>
        <h2>{item.task}</h2>
        {#if item.summary.length > 180}
          <details>
            <summary>查看完整结果</summary>
            <p>{item.summary}</p>
          </details>
        {:else}
          <p>{item.summary || (item.status === 'running' ? '正在排队…' : '')}</p>
        {/if}
        {#if item.status === 'running'}
          <div class="row-actions">
            {#if item.kind === 'external'}<small
                >取消只停止后续处理，已经提交给外部工具的操作可能继续执行。</small
              >{/if}
            <button
              class="ghost-button"
              disabled={cancelling != null}
              onclick={() => cancel(item.id)}
              >{cancelling === item.id ? '取消中…' : '取消任务'}</button
            >
          </div>
        {/if}
      </article>
    {/each}
  {/if}
</section>

<style>
  .tasks .intro,
  .meta,
  .row-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .intro p,
  .meta,
  small {
    font-size: 12px;
    color: var(--muted);
  }
  .intro button {
    padding: 7px 10px;
    display: flex;
  }
  .tasks article {
    padding: 16px 0;
    border-top: 1px solid var(--line);
  }
  .tasks article h2 {
    font-weight: 600;
    margin: 6px 0;
  }
  .meta .failed {
    color: #9c3935;
  }
  .meta .running {
    color: #815117;
  }
  .tasks p {
    white-space: pre-wrap;
    line-height: 1.7;
    user-select: text;
    margin: 6px 0 12px;
  }
  summary {
    cursor: pointer;
    color: var(--accent);
  }
  .row-actions {
    justify-content: flex-end;
  }
  .row-actions button {
    flex-shrink: 0;
  }
</style>
