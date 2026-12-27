<script lang="ts">
  import { onMount } from 'svelte';
  import {
    listToolHookSupport,
    writeToolHookConfig,
    removeToolHookConfig,
    testToolHook,
  } from '../../lib/api';
  import { errorText } from '../../lib/format';
  import type { AppSettings, ToolHookToolInfo } from '../../lib/types';
  let {
    settings = $bindable(),
    error = $bindable(),
    persist,
  }: { settings: AppSettings; error: string; persist: () => Promise<boolean> } = $props();
  let toolHookTools = $state<ToolHookToolInfo[]>([]);
  let toolHookToolId = $state('opencode');
  let toolHookBusy = $state('');
  let toolHookTesting = $state(false);
  const toolHookTool = $derived(toolHookTools.find((t) => t.id === toolHookToolId));
  // 当前选中工具的文本配置条目。留空表示使用该工具的默认语句。
  const toolHookTextEntry = $derived(settings.tool_hook_tool_texts[toolHookToolId]);
  async function loadToolHookSupport() {
    try {
      toolHookTools = await listToolHookSupport();
      if (!toolHookTools.some((t) => t.id === toolHookToolId))
        toolHookToolId = toolHookTools[0]?.id ?? '';
      // 为每个已接入工具补齐可编辑的文本配置条目。
      for (const tool of toolHookTools)
        settings.tool_hook_tool_texts[tool.id] ??= { fixed_text: '', fixed_voice_text: '' };
    } catch (e) {
      error = errorText(e);
    }
  }

  onMount(() => {
    void loadToolHookSupport();
  });
  async function configure(itemId: string, action: typeof writeToolHookConfig) {
    if (toolHookBusy || toolHookTesting) return;
    const tool = toolHookToolId;
    toolHookBusy = itemId;
    error = '';
    try {
      if (!(await persist())) return;
      const status = await action(tool, itemId);
      if (status.status === 'error') error = status.detail;
      await loadToolHookSupport();
    } catch (e) {
      error = errorText(e);
    } finally {
      toolHookBusy = '';
    }
  }
  async function testHook() {
    toolHookTesting = true;
    error = '';
    try {
      if (await persist()) await testToolHook(toolHookToolId);
    } catch (e) {
      error = errorText(e);
    } finally {
      toolHookTesting = false;
    }
  }
</script>

<section>
  <h2>编程联动提醒</h2>
  <button
    class="option"
    class:on={settings.tool_hook_enabled}
    aria-pressed={settings.tool_hook_enabled}
    onclick={() => (settings.tool_hook_enabled = !settings.tool_hook_enabled)}
  >
    <span
      ><strong>启用编程联动提醒</strong><small
        >{settings.tool_hook_enabled
          ? '监听已接入编程工具的任务完成事件并主动提醒'
          : '已关闭'}</small
      ></span
    >
  </button>
  <label
    >软件
    <select
      bind:value={toolHookToolId}
      disabled={toolHookTools.length === 0 || !!toolHookBusy || toolHookTesting}
    >
      {#if !toolHookTools.length}<option value="">在桌面应用中查看支持的软件</option>{/if}
      {#each toolHookTools as tool}<option value={tool.id}>{tool.name}</option>{/each}
    </select>
  </label>
  {#each toolHookTool?.items ?? [] as item (item.id)}
    <div class="tool-hook-item">
      <div class="tool-hook-row">
        <strong>{item.label}</strong><span
          class="status-badge"
          class:configured={item.status === 'configured'}
          class:needs_update={item.status === 'needs_update'}
          class:error={item.status === 'error'}
          >{item.status === 'configured'
            ? '已配置'
            : item.status === 'needs_update'
              ? '需更新'
              : item.status === 'error'
                ? '异常'
                : '未配置'}</span
        >
      </div>
      <p class="note">{item.detail}</p>
      <div class="tool-hook-actions">
        <button
          type="button"
          class="test-button"
          onclick={() => configure(item.id, writeToolHookConfig)}
          disabled={!!toolHookBusy || toolHookTesting || item.status === 'configured'}
          >一键配置</button
        >
        <button
          type="button"
          class="ghost-button"
          onclick={() => configure(item.id, removeToolHookConfig)}
          disabled={!!toolHookBusy || toolHookTesting || item.status === 'not_configured'}
          >删除配置</button
        >
      </div>
    </div>
  {/each}
  <p class="note">
    一键配置会先保存设置，再写入所选软件的任务结束通知。删除配置仅移除桌宠的通知项。写入后请重启对应软件，首次使用
    Codex 时还需在 /hooks 中确认。
  </p>
  {#if settings.tool_hook_mode === 'fixed' && toolHookTool && toolHookTextEntry}
    <label
      >{toolHookTool.name} 固定提示文本<textarea
        bind:value={settings.tool_hook_tool_texts[toolHookToolId].fixed_text}
        placeholder={toolHookTool.default_fixed_text}
      ></textarea></label
    >
    <label
      >{toolHookTool.name} 语音文本（日文，GPT-SoVITS 用）<input
        bind:value={settings.tool_hook_tool_texts[toolHookToolId].fixed_voice_text}
        placeholder={toolHookTool.default_fixed_voice_text}
      /></label
    >
    <p class="note">
      每个软件的提示文本独立配置，留空使用默认语句。支持 {'{tool}'}
      {'{project}'}
      {'{event}'}
      {'{time}'} 占位符。
    </p>
  {/if}
</section>
<section>
  <h2>提醒方式</h2>
  <div class="voice-modes">
    <label
      ><input type="radio" bind:group={settings.tool_hook_mode} value="fixed" />固定提示（不调用
      AI）</label
    >
    <label
      ><input type="radio" bind:group={settings.tool_hook_mode} value="ai" />消息提示（AI 动态生成）</label
    >
  </div>
  {#if settings.tool_hook_mode === 'ai'}
    <button
      class="option"
      class:on={settings.tool_hook_include_last_message}
      aria-pressed={settings.tool_hook_include_last_message}
      onclick={() =>
        (settings.tool_hook_include_last_message = !settings.tool_hook_include_last_message)}
    >
      <span
        ><strong>附带最后一条助手消息摘要</strong><small
          >{settings.tool_hook_include_last_message
            ? '如果工具提供了摘要，会将最多 300 字发给当前模型'
            : '仅提供工具与项目信息，更保守'}</small
        ></span
      >
    </button>
  {/if}
  <button
    class="option"
    class:on={settings.tool_hook_voice_enabled}
    aria-pressed={settings.tool_hook_voice_enabled}
    onclick={() => (settings.tool_hook_voice_enabled = !settings.tool_hook_voice_enabled)}
  >
    <span
      ><strong>语音播报</strong><small
        >{settings.tool_hook_voice_enabled ? '提示同时朗读' : '仅显示气泡'}</small
      ></span
    >
  </button>
</section>
<section>
  <h2>通知策略</h2>
  <div class="interval-grid">
    <label
      >提醒间隔（分钟，0 为无间隔）<input
        type="number"
        min="0"
        max="10080"
        bind:value={settings.tool_hook_min_interval_minutes}
      /></label
    >
    <label
      >每日上限（0 为不限）<input
        type="number"
        min="0"
        max="100"
        bind:value={settings.tool_hook_daily_limit}
      /></label
    >
    <label
      >去抖秒数<input
        type="number"
        min="0"
        max="3600"
        bind:value={settings.tool_hook_debounce_seconds}
      /></label
    >
  </div>
  <p class="note">
    提醒间隔为同一工具+项目两次提醒的最短间隔，0 表示每次完成都提醒。每日上限 0
    表示不限次数。去抖用于把多轮连续执行合并为一次提醒。
  </p>
</section>
<section>
  <h2>监听</h2>
  <label>端口<input type="number" min="1" max="65535" bind:value={settings.tool_hook_port} /></label
  >
  <button
    type="button"
    class="test-button"
    onclick={testHook}
    disabled={toolHookTesting || !!toolHookBusy}
    >{toolHookTesting ? '正在模拟…' : '保存并模拟发送'}</button
  >
  <p class="note">
    修改端口后请保存设置，并检查上方工具配置是否需要更新。仅监听本机回环地址（127.0.0.1）。
  </p>
</section>
