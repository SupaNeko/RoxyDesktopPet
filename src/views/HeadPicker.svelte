<script lang="ts">
  import { Check } from 'lucide-svelte';
  import hat from '../assets/pet/heads/face-hat.png';
  import bare from '../assets/pet/heads/face-bare.png';
  import cat from '../assets/pet/heads/face-cat.png';
  import { headChoices, headLabels } from '../lib/petHead';
  import type { PetHead } from '../lib/types';

  const portraits = { hat, bare, cat };
  let {
    current,
    select,
    disabled = false,
    compact = false,
  }: {
    current: PetHead;
    select: (head: PetHead) => void;
    disabled?: boolean;
    compact?: boolean;
  } = $props();
</script>

<div class="head-picker" class:compact role="group" aria-label="桌宠头型">
  {#each headChoices as head}
    <button
      type="button"
      data-head={head}
      aria-pressed={current === head}
      {disabled}
      onclick={() => current !== head && select(head)}
    >
      <img src={portraits[head]} alt="" draggable="false" />
      <span>{headLabels[head]}</span>
      {#if !compact && current === head}<Check size={15} strokeWidth={2.5} />{/if}
    </button>
  {/each}
</div>

<style>
  .head-picker {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }
  button {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px 12px 7px 8px;
    border: 1px solid var(--line);
    border-radius: 10px;
    color: var(--ink);
    background: var(--field);
    font-size: 13px;
  }
  img {
    width: 46px;
    height: 46px;
    border-radius: 50%;
    background: #efe7db;
  }
  span {
    white-space: nowrap;
    margin-right: auto;
  }
  .compact {
    gap: 3px;
    padding: 1px;
  }
  .compact button {
    gap: 3px;
    padding: 5px 0;
    font-size: 12px;
    border-color: transparent;
    background: transparent;
    flex-direction: column;
    border-radius: 7px;
  }
  .compact span {
    margin-right: 0;
  }
  .compact img {
    width: 34px;
    height: 34px;
  }
  button:hover:not(:disabled) {
    background: #eee0d2;
  }
  button[aria-pressed='true'] {
    color: #80452e;
    border-color: #bc866a;
    background: #f5e4d6;
    font-weight: 600;
  }
  @media (max-width: 540px) {
    .head-picker:not(.compact) button {
      gap: 5px;
      padding: 6px;
      flex-direction: column;
    }
    span {
      margin-right: 0;
    }
    button :global(svg) {
      display: none;
    }
  }
</style>
