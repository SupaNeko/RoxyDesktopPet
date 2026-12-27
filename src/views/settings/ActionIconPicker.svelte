<script lang="ts">
  import { ImagePlus } from 'lucide-svelte';
  import { presets, isThumbnail, makeThumbnail } from '../../lib/actionIcons';
  import { errorText } from '../../lib/format';
  import ActionIcon from '../ActionIcon.svelte';

  let {
    icon = $bindable(),
    picking = $bindable(false),
  }: {
    icon?: string;
    picking: boolean;
  } = $props();
  let chooser: HTMLInputElement;
  let error = $state('');
  const custom = $derived(isThumbnail(icon));

  async function load() {
    const file = chooser.files?.[0];
    chooser.value = '';
    if (!file) return;
    error = '';
    picking = true;
    try {
      icon = await makeThumbnail(file);
    } catch (e) {
      error = errorText(e);
    } finally {
      picking = false;
    }
  }
</script>

<div class="icon-choice" role="group" aria-label="动作图标">
  <p>动作图标</p>
  <div class="choices">
    {#each presets as item}
      <button
        type="button"
        class="glyph"
        title={item.name}
        aria-label={item.name}
        aria-pressed={item.key === (icon ?? 'wand')}
        onclick={() => {
          icon = item.key === 'wand' ? undefined : item.key;
          error = '';
        }}><ActionIcon icon={item.key} size={18} /></button
      >
    {/each}
    <button type="button" class="custom" aria-pressed={custom} onclick={() => chooser.click()}>
      {#if custom}<ActionIcon {icon} size={22} />更换图片{:else}<ImagePlus size={15} />选图片{/if}
    </button>
    <input
      type="file"
      accept=".png,.jpg,.jpeg,.webp,.ico"
      hidden
      bind:this={chooser}
      onchange={load}
      aria-label="选择自定义图标"
    />
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .icon-choice {
    margin-top: 14px;
    font-size: 13px;
    color: #51463c;
  }
  .icon-choice > p:first-child {
    margin: 0 0 6px;
  }
  .choices {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .choices button {
    display: inline-flex;
    justify-content: center;
    align-items: center;
    gap: 5px;
    height: 34px;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--field);
    color: var(--accent);
    font-size: 12px;
  }
  .choices .glyph {
    width: 34px;
  }
  .choices .custom {
    padding: 0 9px;
  }
  .choices button:hover {
    background: #f5e6d4;
  }
  .choices button[aria-pressed='true'] {
    border-color: var(--accent);
    background: #fae8d6;
    box-shadow: inset 0 0 0 1px var(--accent);
  }
</style>
