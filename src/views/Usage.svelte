<script lang="ts">
  import { onWindowActive } from '../lib/window';
  import { onMount } from 'svelte';
  import { getUsageStats } from '../lib/api';
  import { summarizeUsage, categoryLabels } from '../lib/usage';
  import type { UsageSummary } from '../lib/types';
  import { errorText } from '../lib/format';

  let usageStats = $state<UsageSummary[]>([]);
  let usageLoading = $state(false);
  let error = $state('');
  let loaded = $state(false);
  const formatTokens = (n: number) => n.toLocaleString('zh-CN');
  const {
    rows: usageRows,
    total: usageTotal,
    asr: asrStats,
  } = $derived(summarizeUsage(usageStats));

  async function loadUsageStats() {
    if (usageLoading) return;
    usageLoading = true;
    error = '';
    try {
      usageStats = await getUsageStats();
      loaded = true;
    } catch (e) {
      error = errorText(e);
    } finally {
      usageLoading = false;
    }
  }
  onMount(() => onWindowActive(loadUsageStats));
</script>

<main class="page usage-page">
  <header>
    <h1>消耗统计</h1>
    <small>API 调用次数与 token 用量</small>
  </header>
  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if !loaded && usageLoading}<p>正在读取用量…</p>{:else if loaded}<p class="usage-asr">
      语音转文字（按次计费）：今日 {formatTokens(asrStats?.calls_today ?? 0)} 次 · 累计 {formatTokens(
        asrStats?.calls_total ?? 0,
      )} 次
    </p>
    <div class="scroll-table">
      <table class="usage-table">
        <thead>
          <tr><th rowspan="2">分类</th><th colspan="3">今日</th><th colspan="3">累计</th></tr>
          <tr><th>次数</th><th>输入</th><th>输出</th><th>次数</th><th>输入</th><th>输出</th></tr>
        </thead>
        <tbody>
          {#each usageRows as row (row.category)}
            <tr>
              <td>{categoryLabels[row.category] ?? row.category}</td>
              <td>{formatTokens(row.calls_today)}</td>
              <td>{formatTokens(row.prompt_today)}</td>
              <td>{formatTokens(row.completion_today)}</td>
              <td>{formatTokens(row.calls_total)}</td>
              <td>{formatTokens(row.prompt_total)}</td>
              <td>{formatTokens(row.completion_total)}</td>
            </tr>
          {/each}
          <tr class="usage-total">
            <td>合计</td>
            <td>{formatTokens(usageTotal.calls_today)}</td>
            <td>{formatTokens(usageTotal.prompt_today)}</td>
            <td>{formatTokens(usageTotal.completion_today)}</td>
            <td>{formatTokens(usageTotal.calls_total)}</td>
            <td>{formatTokens(usageTotal.prompt_total)}</td>
            <td>{formatTokens(usageTotal.completion_total)}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p class="note">输入和输出按 token 统计。语音合成与联网搜索另计。</p>
  {/if}
</main>

<style>
  .scroll-table {
    overflow-x: auto;
  }
  .usage-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .usage-table th,
  .usage-table td {
    padding: 7px 8px;
    border-bottom: 1px solid #e4d9ca;
    text-align: right;
  }
  .usage-table th:first-child,
  .usage-table td:first-child {
    text-align: left;
  }
  .usage-table thead th {
    color: #81766b;
    font-size: 11px;
    font-weight: 600;
  }
  .usage-table tbody tr.usage-total td {
    border-top: 2px solid #cfc0ae;
    border-bottom: 0;
    color: #5e4a3c;
    font-weight: 700;
  }
  .usage-page .note {
    margin-top: 14px;
  }
</style>
