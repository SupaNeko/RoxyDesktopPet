<script lang="ts">
  import {
    Coffee,
    Folder,
    Gamepad2,
    Globe2,
    Music2,
    SquareTerminal,
    Star,
    WandSparkles,
  } from 'lucide-svelte';
  import { isThumbnail, presets } from '../lib/actionIcons';

  let { icon, size = 22 }: { icon?: string; size?: number } = $props();
  const glyphs = {
    wand: WandSparkles,
    terminal: SquareTerminal,
    folder: Folder,
    gamepad: Gamepad2,
    music: Music2,
    globe: Globe2,
    coffee: Coffee,
    star: Star,
  };
  const preset = $derived(presets.find((item) => item.key === icon) ?? presets[0]);
  const Glyph = $derived(glyphs[preset.key]);
</script>

{#if isThumbnail(icon)}
  <img src={icon} width={size} height={size} alt="" draggable="false" />
{:else}
  <Glyph {size} color={preset.color} strokeWidth={1.8} aria-hidden="true" />
{/if}

<style>
  img {
    display: block;
    object-fit: contain;
    border-radius: 14%;
  }
</style>
