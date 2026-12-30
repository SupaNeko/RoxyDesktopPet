<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { inTauri } from './lib/api';
  import Pet from './views/Pet.svelte';

  const label = inTauri()
    ? getCurrentWindow().label
    : new URLSearchParams(location.search).get('view');
  // 桌宠常驻，其余窗口只加载自己需要的脚本与样式。
  const page = (() => {
    switch (label) {
      case 'settings':
        return import('./views/Settings.svelte');
      case 'todos':
        return import('./views/Todos.svelte');
      case 'history':
        return import('./views/History.svelte');
      case 'usage':
        return import('./views/Usage.svelte');
      case 'action-book':
        return import('./views/ActionBook.svelte');
      case 'pet-menu':
        return import('./views/Menu.svelte');
      case 'pet-controls':
        return import('./views/PetControls.svelte');
      default:
        return null;
    }
  })();
</script>

{#if page}
  {#await page then module}
    <module.default />
  {:catch}
    <p role="alert" class="error">窗口加载失败，请重启桌宠。</p>
  {/await}
{:else}
  <Pet />
{/if}
