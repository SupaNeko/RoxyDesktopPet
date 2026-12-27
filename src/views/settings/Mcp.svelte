<script lang="ts">
  import { onMount } from 'svelte';
  import { Plus } from 'lucide-svelte';
  import {
    listMcpServers,
    listMcpServerTools,
    addMcpServer,
    updateMcpServer,
    removeMcpServer,
    setMcpServerEnabled,
  } from '../../lib/api';
  import { subscriptionScope, latestRead } from '../../lib/events';
  import { emptyMcpForm, mcpFormToJson, mcpJsonToForm } from '../../lib/mcp';
  import { errorText } from '../../lib/format';
  import type { McpServerRequest, McpServerStatus, McpToolInfo } from '../../lib/types';
  let error = $state('');
  let loading = $state(true);
  let mcpServers = $state<McpServerStatus[]>([]);
  let mcpEditing = $state<number | 'new' | null>(null);
  let mcpForm = $state<McpServerRequest>(emptyMcpForm());
  let mcpFormMode = $state<'form' | 'json'>('form');
  let mcpJson = $state('');
  function switchMcpFormMode(mode: 'form' | 'json') {
    if (mode === mcpFormMode) return;
    try {
      if (mode === 'json') mcpJson = mcpFormToJson(mcpForm);
      else mcpForm = mcpJsonToForm(mcpJson);
      mcpFormMode = mode;
      error = '';
    } catch (e) {
      fail(e);
    }
  }
  function closeEditor() {
    mcpEditing = null;
    mcpJson = '';
    mcpForm = emptyMcpForm();
    error = '';
  }
  let mcpBusy = $state<number | 'new' | null>(null);
  let mcpToolsFor = $state<number | null>(null);
  let mcpTools = $state<McpToolInfo[]>([]);

  function fail(e: unknown) {
    error = errorText(e);
    loading = false;
  }
  const loadMcpServers = latestRead(
    listMcpServers,
    (value) => {
      mcpServers = value;
      loading = false;
    },
    fail,
  );
  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('mcp-servers-changed', loadMcpServers);
    void loadMcpServers();
    return events.close;
  });
  function startAddMcp() {
    mcpEditing = 'new';
    mcpForm = emptyMcpForm();
    mcpFormMode = 'form';
    mcpJson = '';
    error = '';
  }
  function startEditMcp(server: McpServerStatus) {
    mcpEditing = server.id;
    error = '';
    mcpFormMode = 'form';
    mcpJson = '';
    mcpForm = {
      name: server.name,
      transport: server.transport,
      command: server.command,
      args: server.args,
      env: server.env,
      url: server.url,
      headers: server.headers,
      timeout_seconds: server.timeout_seconds,
    };
  }
  async function saveMcpServer() {
    if (mcpEditing === null || mcpBusy !== null) return;
    if (mcpFormMode === 'json' && !mcpJson.trim()) {
      error = '请输入 MCP 配置';
      return;
    }
    mcpBusy = mcpEditing;
    error = '';
    const request: McpServerRequest =
      mcpFormMode === 'json' ? { ...emptyMcpForm(), config_json: mcpJson } : mcpForm;
    try {
      if (mcpEditing === 'new') await addMcpServer(request);
      else await updateMcpServer(mcpEditing, request);
      closeEditor();
      await loadMcpServers();
    } catch (e) {
      error = errorText(e);
    } finally {
      mcpBusy = null;
    }
  }
  async function toggleMcpServer(server: McpServerStatus) {
    if (mcpBusy !== null) return;
    mcpBusy = server.id;
    error = '';
    try {
      await setMcpServerEnabled(server.id, !server.enabled);
      await loadMcpServers();
    } catch (e) {
      error = errorText(e);
    } finally {
      mcpBusy = null;
    }
  }
  async function deleteMcpServer(server: McpServerStatus) {
    if (mcpBusy !== null || !window.confirm(`确定删除 MCP 服务器「${server.name}」吗？`)) return;
    mcpBusy = server.id;
    error = '';
    try {
      await removeMcpServer(server.id);
      if (mcpEditing === server.id) closeEditor();
      if (mcpToolsFor === server.id) mcpToolsFor = null;
      await loadMcpServers();
    } catch (e) {
      error = errorText(e);
    } finally {
      mcpBusy = null;
    }
  }
  async function toggleMcpTools(id: number) {
    if (mcpToolsFor === id) {
      mcpToolsFor = null;
      return;
    }
    mcpToolsFor = id;
    mcpTools = [];
    error = '';
    try {
      const tools = await listMcpServerTools(id);
      if (mcpToolsFor === id) mcpTools = tools;
    } catch (e) {
      error = errorText(e);
    }
  }
</script>

<section>
  <h2>MCP 服务</h2>
  {#each mcpServers as server (server.id)}
    <div class="tool-hook-item">
      <div class="tool-hook-row">
        <strong
          >{server.name}<span class="mcp-kind"
            >{server.transport === 'stdio' ? '本地' : '远程'}</span
          ></strong
        >
        <span
          class="status-badge"
          class:configured={server.status === 'connected'}
          class:needs_update={server.status === 'pending_restart' || server.requires_restart}
          class:error={server.status === 'error'}
        >
          {server.status === 'connected'
            ? `已连接 · ${server.tool_count} 工具`
            : server.status === 'disabled'
              ? '已停用'
              : server.status === 'connecting'
                ? '连接中…'
                : server.status === 'error'
                  ? '连接失败'
                  : '重启后生效'}
        </span>
      </div>
      <p class="note">
        {#if server.status === 'error'}{server.error ?? '连接失败'}
        {:else if server.transport === 'stdio'}{server.command}
          {server.args}{server.requires_restart ? ' · 修改将在重启后生效' : ''}
        {:else}{server.url}{server.headers.trim() ? ' · 已配置请求头' : ''}{/if}
      </p>
      <div class="tool-hook-actions">
        <button
          class="option mcp-toggle"
          class:on={server.enabled}
          aria-pressed={server.enabled}
          onclick={() => toggleMcpServer(server)}
          disabled={mcpBusy !== null}
        >
          <span
            ><strong>{server.enabled ? '已启用' : '已停用'}</strong><small
              >{server.status === 'connected' ? '可用于后台任务' : '当前不可用'}</small
            ></span
          >
        </button>
        <button
          type="button"
          class="ghost-button"
          onclick={() => toggleMcpTools(server.id)}
          disabled={server.status !== 'connected'}
          >{mcpToolsFor === server.id ? '收起工具' : '查看工具'}</button
        >
        <button
          type="button"
          class="ghost-button"
          onclick={() => startEditMcp(server)}
          disabled={mcpBusy !== null}>编辑</button
        >
        <button
          type="button"
          class="ghost-button"
          onclick={() => deleteMcpServer(server)}
          disabled={mcpBusy !== null}>删除</button
        >
      </div>
      {#if mcpToolsFor === server.id}
        <div class="mcp-tools">
          {#if mcpTools.length === 0}<p class="note">未发现工具。</p>{:else}
            {#each mcpTools as tool}<p class="note">
                <strong>{tool.name}</strong>{tool.description ? ` — ${tool.description}` : ''}
              </p>{/each}
          {/if}
        </div>
      {/if}
      {#if mcpEditing === server.id}
        {@render mcpFormSnippet()}
      {/if}
    </div>
  {/each}
  {#if loading}<p class="note">正在读取服务…</p>{:else if mcpServers.length === 0}<p class="note">
      还没有 MCP 服务器。添加后，洛琪希就能通过它们使用外部工具（查天气、播放音乐等）。
    </p>{/if}
  {#if mcpEditing === 'new'}
    <div class="tool-hook-item">{@render mcpFormSnippet()}</div>
  {:else}
    <button
      type="button"
      class="test-button mcp-add"
      onclick={startAddMcp}
      disabled={mcpBusy !== null}><Plus size={13} /> 添加 MCP 服务器</button
    >
  {/if}
  <p class="note">
    本地服务会在重启桌宠时执行配置的命令，远程服务保存后连接。请只添加信任的服务。参数和密钥以明文保存在本机，外部工具可能收到任务所需的数据。
  </p>
</section>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#snippet mcpFormSnippet()}
  <fieldset class="mcp-form" disabled={mcpBusy !== null}>
    {#if mcpEditing !== 'new'}<p class="note">
        地址路径、命令参数、请求头和环境变量已隐藏。保留圆点可沿用原值，更换连接目标时请重新填写凭据。
      </p>{/if}
    <div class="settings-tabs" aria-label="配置方式" role="group">
      <button
        type="button"
        class:on={mcpFormMode === 'form'}
        aria-pressed={mcpFormMode === 'form'}
        onclick={() => switchMcpFormMode('form')}>表单</button
      >
      <button
        type="button"
        class:on={mcpFormMode === 'json'}
        aria-pressed={mcpFormMode === 'json'}
        onclick={() => switchMcpFormMode('json')}>JSON 导入</button
      >
    </div>
    {#if mcpFormMode === 'json'}
      <label
        >MCP JSON 配置<textarea
          class="mcp-json"
          bind:value={mcpJson}
          placeholder={'{\n  "url": "https://example.com/mcp",\n  "headers": { "X-Api-Key": "…" }\n}'}
        ></textarea></label
      >
      <p class="note">
        支持单个服务器对象（含 url 视为远程、含 command 视为本地）以及标准的 {'{'}"mcpServers": {'{'}"名称":
        {'{'}…{'}'}}} 包装。名称取自 name 字段或包装键。保存时以后端解析结果为准。
      </p>
    {:else}
      <label>名称<input bind:value={mcpForm.name} placeholder="例如 music、weather" /></label>
      <div class="voice-modes">
        <label
          ><input type="radio" bind:group={mcpForm.transport} value="remote" />远程（http）</label
        >
        <label><input type="radio" bind:group={mcpForm.transport} value="stdio" />本地命令</label>
      </div>
      <label
        >工具调用超时（秒）<input
          type="number"
          min="1"
          max="3600"
          bind:value={mcpForm.timeout_seconds}
        /></label
      >
      {#if mcpForm.transport === 'remote'}
        <label
          >服务地址<input bind:value={mcpForm.url} placeholder="https://example.com/mcp" /></label
        >
        <label
          >请求头（每行 KEY=VALUE）<textarea
            bind:value={mcpForm.headers}
            placeholder={'X-Api-Key=你的密钥'}
          ></textarea></label
        >
      {:else}
        <label
          >启动命令<input bind:value={mcpForm.command} placeholder="例如 npx、uvx、python" /></label
        >
        <label
          >命令参数（空格分隔，或 JSON 数组）<input
            bind:value={mcpForm.args}
            placeholder="例如 -y @modelcontextprotocol/server-everything"
          /></label
        >
        <label
          >环境变量（每行 KEY=VALUE）<textarea bind:value={mcpForm.env} placeholder="可留空"
          ></textarea></label
        >
      {/if}
    {/if}
    <div class="tool-hook-actions">
      <button type="button" class="test-button" onclick={saveMcpServer} disabled={mcpBusy !== null}
        >{mcpBusy !== null ? '保存中…' : '保存'}</button
      >
      <button type="button" class="ghost-button" onclick={closeEditor} disabled={mcpBusy !== null}
        >取消</button
      >
    </div>
    <p class="note">
      {mcpFormMode === 'json'
        ? '远程 MCP 保存后立即连接。本地 MCP 重启应用后生效。'
        : mcpForm.transport === 'remote'
          ? '远程 MCP 保存后立即连接生效。'
          : '本地 MCP 保存后重启应用生效。'}
    </p>
  </fieldset>
{/snippet}

<style>
  .error {
    position: sticky;
    bottom: 12px;
  }
  .mcp-toggle {
    width: auto;
    padding: 6px 10px;
  }
  .mcp-toggle span {
    display: grid;
    gap: 1px;
    text-align: left;
  }
  .mcp-form {
    display: grid;
    margin: 0;
    min-inline-size: 0;
    padding: 0;
    border: 0;
    gap: 12px;
  }
  .mcp-form label {
    margin: 0;
    min-width: 0;
  }
  .mcp-form .voice-modes label {
    min-height: 32px;
  }
  .mcp-form .note {
    margin: 0;
  }
  .mcp-add {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .mcp-form .mcp-json {
    min-height: 190px;
    font-family: Consolas, monospace;
    font-size: 12px;
  }
</style>
