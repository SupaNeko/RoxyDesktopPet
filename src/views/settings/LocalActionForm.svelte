<script lang="ts">
  import ActionIconPicker from './ActionIconPicker.svelte';
  import { tick, untrack } from 'svelte';
  import { ArrowLeft, FilePlus2, FolderOpen, Plus, X } from 'lucide-svelte';
  import { chooseLocalActionPath } from '../../lib/api';
  import {
    actionDraft,
    sameCommand,
    validateAction,
    workingDirectory,
  } from '../../lib/localActions';
  import { errorText } from '../../lib/format';
  import type { ActionPathKind, LocalAction, LocalActionDraft } from '../../lib/types';

  interface Props {
    original?: LocalAction;
    busy: boolean;
    save: (draft: LocalActionDraft) => Promise<void>;
    back: () => void;
  }

  let { original, busy, save, back }: Props = $props();
  // 后台状态刷新不覆盖用户还没保存的表单。
  let draft = $state<LocalActionDraft>(untrack(() => actionDraft(original)));
  const keepsTrust = $derived(original?.enabled && sameCommand(original, draft));
  let picking = $state(false);
  let error = $state('');
  let argumentsBox: HTMLDivElement;

  async function choose(kind: ActionPathKind) {
    if (picking) return;
    error = '';
    picking = true;
    try {
      const selected = await chooseLocalActionPath(kind);
      if (selected === null) return;
      if (kind === 'program') draft.program = selected;
      else if (kind === 'directory') draft.cwd = selected;
      else draft.args.push(selected);
    } catch (e) {
      error = errorText(e);
    } finally {
      picking = false;
    }
  }

  async function addArgument() {
    draft.args.push('');
    await tick();
    argumentsBox.querySelectorAll('textarea')[draft.args.length - 1]?.focus();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || picking) return;
    error = '';
    try {
      await save(validateAction(draft));
    } catch (e) {
      error = errorText(e);
    }
  }
</script>

<form class="action-editor" onsubmit={submit}>
  <fieldset disabled={busy || picking}>
    <div class="title">
      <button type="button" class="icon" aria-label="返回动作列表" onclick={back}
        ><ArrowLeft size={17} /></button
      >
      <h2>{original ? '编辑动作' : '添加动作'}</h2>
    </div>
    <div class="pair">
      <label
        >动作名称<input
          required
          bind:value={draft.name}
          placeholder="魔法书和菜单中显示的名称"
        /></label
      >
      <label
        >超时（秒）<input
          required
          type="number"
          min="1"
          max="3600"
          step="1"
          bind:value={draft.timeoutSec}
        /></label
      >
    </div>
    <ActionIconPicker bind:icon={draft.icon} bind:picking />
    <label for="action-program">程序</label>
    <div class="path">
      <input
        id="action-program"
        required
        spellcheck={false}
        bind:value={draft.program}
        placeholder="解释器或 .exe 文件的绝对路径"
      />
      <button
        class="ghost-button"
        type="button"
        onclick={() => choose('program')}
        aria-label="选择程序"><FolderOpen size={15} />选择</button
      >
    </div>
    <div class="argument-title">
      <strong>参数</strong>
      <div class="add">
        <button type="button" class="text" onclick={addArgument}><Plus size={14} />添加参数</button>
        <button type="button" class="text" onclick={() => choose('argument')}
          ><FilePlus2 size={14} />选择文件</button
        >
      </div>
    </div>
    <p class="note">
      每格传一个参数，空格会保留，无需加引号。脚本建议用绝对路径。PowerShell 请把 <code>-File</code> 和脚本路径分成两项。
    </p>
    <div class="arguments" bind:this={argumentsBox}>
      {#each draft.args as _, i}
        <div class="arg">
          <small>{i + 1}</small>
          <textarea
            rows="1"
            spellcheck={false}
            aria-label={'参数 ' + (i + 1)}
            bind:value={draft.args[i]}
            placeholder="留空将传入空字符串"
          ></textarea>
          <button
            type="button"
            class="icon"
            aria-label={'移除参数 ' + (i + 1)}
            onclick={() => draft.args.splice(i, 1)}><X size={15} /></button
          >
        </div>
      {/each}
    </div>
    <label for="action-cwd">工作目录（选填）</label>
    <div class="path">
      <input
        id="action-cwd"
        spellcheck={false}
        bind:value={draft.cwd}
        placeholder={workingDirectory(draft)}
      />
      <button
        class="ghost-button"
        type="button"
        onclick={() => choose('directory')}
        aria-label="选择工作目录"><FolderOpen size={15} />选择</button
      >
    </div>
    <p class="note">留空使用程序所在目录。参数会以明文保存在本机，请勿填写密钥。</p>
    <p class="note">
      {keepsTrust
        ? '运行路径和参数未变，将保留启用状态。'
        : '保存后暂不启用。核对并确认信任后才能运行。'}
    </p>
    {#if error}<p role="alert" class="error">{error}</p>{/if}
    <div class="footer">
      <button class="ghost-button" type="button" onclick={back}>取消</button>
      <button class="save" type="submit">保存动作</button>
    </div>
  </fieldset>
</form>

<style>
  fieldset {
    min-inline-size: 0;
    padding: 0;
    border: 0;
    margin: 0;
  }
  .title,
  .path,
  .arg,
  .argument-title,
  .add,
  .footer,
  button {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .title h2 {
    margin: 0;
  }
  button {
    flex: none;
    justify-content: center;
    gap: 5px;
  }
  .icon,
  .text {
    background: none;
    border: none;
    color: var(--accent);
    font-size: 13px;
    padding: 5px;
    border-radius: 6px;
  }
  .icon:hover,
  .text:hover {
    background: #eae0d5;
  }
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 108px;
    gap: 12px;
  }
  .pair label {
    margin-bottom: 0;
  }
  label[for] {
    margin: 14px 0 6px;
  }
  .argument-title {
    justify-content: space-between;
    margin-top: 14px;
    flex-wrap: wrap;
    font-size: 13px;
  }
  .note code {
    white-space: nowrap;
  }
  .argument-title + p {
    margin: 0 0 6px;
  }
  .arguments {
    display: grid;
    gap: 6px;
  }
  .arg small {
    min-width: 1.5em;
    text-align: center;
    color: var(--muted);
  }
  .arg textarea {
    min-height: 36px;
    max-height: 160px;
    resize: vertical;
    field-sizing: content;
    line-height: 1.4;
  }
  .footer {
    padding: 12px 0;
    justify-content: flex-end;
    position: sticky;
    bottom: 0;
    background: var(--paper);
    margin-top: 6px;
    border-top: 1px solid var(--line);
  }
</style>
