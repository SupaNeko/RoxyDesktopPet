<script lang="ts">
  import { onMount } from 'svelte';
  import { getActionBook, setActionBookOpen } from '../lib/api';
  import { latestRead, subscriptionScope } from '../lib/events';
  import type { ActionBookStatus } from '../lib/types';

  let {
    button = $bindable(),
    covered,
    scale,
    mousePassthrough,
    composerVisible,
    fail,
  }: {
    button: HTMLButtonElement | undefined;
    covered: boolean;
    scale: number;
    mousePassthrough: boolean;
    composerVisible: boolean;
    fail: (error: unknown) => void;
  } = $props();

  let status = $state<ActionBookStatus>({ available: false, open: false });
  let requested = $state<boolean | null>(null);
  let updating = false;
  const open = $derived(requested ?? status.open);
  // 大尺寸时书向下避开法杖，输入框出现时给它留出一行高度。
  const offset = $derived(
    Math.min(139, Math.max(composerVisible ? 136 : 0, Math.round(134 * scale - 12))),
  );
  const refresh = latestRead(
    getActionBook,
    (value) => (status = value),
    (error) => fail(error),
  );

  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('action-book-changed', refresh);
    void refresh();
    return () => events.close();
  });

  // 翻页立即响应手势。原生窗口按顺序处理最终意图，连点时反向播放当前动画。
  async function reveal(next: boolean) {
    if (mousePassthrough) return;
    requested = next;
    if (updating) return;
    updating = true;
    try {
      while (requested !== null) {
        const target: boolean = requested;
        await setActionBookOpen(target);
        if (requested === target) {
          status.open = target;
          requested = null;
        }
      }
    } catch (e) {
      requested = null;
      fail(e);
    } finally {
      updating = false;
      void refresh();
    }
  }

  function escape(e: KeyboardEvent) {
    if (e.key === 'Escape' && !e.isComposing && !composerVisible && open) void reveal(false);
  }
</script>

<svelte:window onkeydown={escape} />
{#if status.available && !mousePassthrough}
  <button
    bind:this={button}
    class="magic-book"
    class:covered
    class:opened={open}
    inert={covered}
    data-interactive={covered ? undefined : ''}
    aria-label={open ? '合上魔法书' : '打开魔法书'}
    aria-expanded={open}
    aria-haspopup="dialog"
    title={open ? '合上魔法书' : '魔法书 · 快捷动作'}
    style:left={'min(calc(50% + ' + Math.round(76 * scale + 33) + 'px), calc(100% - 62px))'}
    style:bottom={'var(--book-bottom, ' + offset + 'px)'}
    onclick={() => reveal(!open)}
  >
    <span class="floating" aria-hidden="true">
      <span class="binding">
        <span class="pages">
          <span class="ribbon"></span>
        </span>
        <span class="leaf last">
          <svg viewBox="0 0 26 34">
            <path
              fill="#cf9551"
              d="M14 5 15.6 9.6 20 11 15.6 12.5 14 17 12.5 12.5 8 11 12.5 9.6Z"
            />
            <path stroke="#ad7948" stroke-width="1.2" d="M6 20h14M6 23h12M6 26h14" />
          </svg>
        </span>
        <span class="leaf first">
          <svg viewBox="0 0 26 34">
            <path
              fill="none"
              stroke="#a67348"
              stroke-width="1.25"
              d="M5 8h15M5 11h14M5 14h16M5 17h10M5 23h16M5 26h12"
            />
          </svg>
        </span>
        <span class="cover">
          <span class="lining"></span>
          <svg class="front" viewBox="0 0 30 39">
            <defs>
              <linearGradient id="leather" x1="0" y1="0" x2="0.8" y2="1">
                <stop stop-color="#5266a5" />
                <stop offset="1" stop-color="#29335f" />
              </linearGradient>
              <linearGradient id="gold" x1="0" y1="0" x2="0.5" y2="1">
                <stop stop-color="#fff2ad" />
                <stop offset="1" stop-color="#e5a352" />
              </linearGradient>
            </defs>
            <rect
              x=".8"
              y=".8"
              width="28.4"
              height="37.4"
              rx="3"
              fill="url(#leather)"
              stroke="#372847"
              stroke-width="1.6"
            />
            <rect x="2" y="2" width="4.6" height="35" rx="1.5" fill="#29315a" />
            <path d="M1.5 6h5M1.5 31.5h5" stroke="url(#gold)" stroke-width="2.5" />
            <path
              d="M7.5 3.6H26V35H7.5Z M7.5 9l5.5-5.5M20.5 3.5 26 9M20.5 35l5.5-5.5M7.5 29.5 13 35"
              fill="none"
              stroke="url(#gold)"
              stroke-width="1.2"
            />
            <path
              d="M16.7 8.5 19.1 16 24 19.4 19 22.9 16.7 30 14 22.9 9.3 19.4 14.2 16Z"
              fill="url(#gold)"
            />
            <path d="M16.7 14.2 20 19.4 16.7 24.2 13.2 19.4Z" fill="#176c82" />
            <path d="M16.7 15 16.7 21.2 13.8 19.2Z" fill="#a2fff5" />
            <path
              d="M29.2 16.8H25q-2.6 2.7 0 5.4h4.2Z"
              fill="#bd7737"
              stroke="#ffe3a1"
              stroke-width="1"
            />
          </svg>
        </span>
      </span>
      <svg class="spark" viewBox="0 0 14 14">
        <path
          fill="#ffe8a1"
          stroke="#aa693b"
          stroke-width=".8"
          d="M7 1Q7.9 6.1 13 7 8 8 7 13 6 8 1 7 6 6 7 1Z"
        />
      </svg>
    </span>
  </button>
{/if}

<style>
  /* 命中框固定。书脊、书封和两张独立纸页在框内绕同一根轴旋转。 */
  .magic-book {
    position: absolute;
    z-index: 9;
    width: 60px;
    height: 58px;
    border: 0;
    background: none;
    border-radius: 12px;
    padding: 0;
    pointer-events: auto;
  }
  .magic-book:focus-visible {
    outline-color: #efbb64;
    box-shadow: 0 0 0 3px #353b64;
  }
  .magic-book.covered {
    visibility: hidden;
    pointer-events: none;
  }
  .floating {
    pointer-events: none;
    position: absolute;
    inset: 0;
    perspective: 145px;
    filter: drop-shadow(0 3px 2px rgb(42 29 63 / 32%));
    animation: drift 3.6s ease-in-out infinite;
  }
  @keyframes drift {
    0%,
    100% {
      transform: translateY(2.3px);
    }
    50% {
      transform: translateY(-2.3px);
    }
  }
  .binding {
    position: absolute;
    left: 50%;
    top: 10px;
    width: 28px;
    height: 37px;
    transform: translateX(-13px) rotateZ(11deg) rotateY(-12deg);
    transform-origin: 0 50%;
    transform-style: preserve-3d;
    /* 合书时先让书封离开法杖，再把书脊移回中心。 */
    transition: transform 230ms cubic-bezier(0.22, 0.8, 0.22, 1) 85ms;
  }
  .opened .binding {
    transform: translateX(0) rotateZ(-3deg) rotateX(21deg) rotateY(-5deg);
    transition-duration: 400ms;
    transition-delay: 0ms;
  }
  .cover,
  .pages,
  .front,
  .lining,
  .leaf {
    position: absolute;
    inset: 0;
    transform-origin: left center;
    border-radius: 2px 4px 4px 2px;
  }
  .cover,
  .leaf {
    transform-style: preserve-3d;
    transition: transform 260ms cubic-bezier(0.32, 0.02, 0.24, 1);
  }
  .cover {
    transform: translateZ(2px) rotateY(0);
    transition-delay: 55ms;
  }
  .cover .front,
  .lining {
    width: 100%;
    height: 100%;
    backface-visibility: hidden;
  }
  .lining {
    transform-origin: center;
    transform: rotateY(180deg);
    border: 2px solid #333858;
    background: #e9ba7e;
    border-radius: 4px 2px 2px 4px;
  }
  .pages {
    background: #fff1cb;
    border: 2px solid #363050;
    box-shadow: inset 2px -2px #e5bc7b;
  }
  .leaf {
    inset: 2px 2px 3px 0;
    border: 1px solid #bb874d;
    background: #f8dca0;
    transform: translateZ(0.6px);
  }
  .leaf.first {
    transform: translateZ(1.1px);
    transition-delay: 30ms;
    background: #fff4cf;
  }
  .leaf svg {
    width: 100%;
    height: 100%;
  }
  .opened .cover {
    transform: translateZ(2px) rotateY(-176deg);
    transition-duration: 340ms;
    transition-delay: 0s;
  }
  .opened .leaf.first {
    transform: translateZ(2.6px) rotateY(-166deg);
    transition-duration: 340ms;
    transition-delay: 55ms;
  }
  .opened .leaf.last {
    transform: translateZ(1.2px) rotateY(-12deg);
    transition-duration: 300ms;
  }
  .last {
    background: #fff3cb;
    border-color: #d7a166;
  }
  .ribbon {
    position: absolute;
    width: 6px;
    height: 11px;
    left: 5px;
    bottom: -8px;
    clip-path: polygon(0 0, 100% 0, 100% 100%, 50% 77%, 0 100%);
    background: #bd4855;
  }
  .spark {
    position: absolute;
    width: 12px;
    top: 1px;
    right: 2px;
    transition: transform 200ms ease-out;
  }
  .magic-book:hover .spark,
  .opened .spark {
    transform: translateY(-3px) scale(1.12) rotate(45deg);
  }
  @media (prefers-reduced-motion: reduce) {
    .floating {
      animation: none;
    }
    .magic-book .binding,
    .magic-book .cover,
    .magic-book .leaf,
    .magic-book .spark {
      transition: none;
    }
  }
</style>
