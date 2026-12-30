<script lang="ts">
  import { ChevronRight, X } from 'lucide-svelte';
  import { onMount, tick } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { reminderDuration, type Reveal } from '../lib/petReminder';

  let { content, waiting, seconds, clearance, mousePassthrough, summon, next }: {
    content: string;
    waiting: number;
    seconds: number;
    clearance: number;
    mousePassthrough: boolean;
    summon: (reveal: Reveal) => (() => void) | undefined;
    next: () => void;
  } = $props();

  let phase = $state<'casting' | 'opening' | 'settling' | 'open' | 'closing'>('casting');
  let progress = $state(0);
  let travelMs = $state(52);
  let hovered = $state(false);
  let focused = $state(false);
  const paused = $derived(!mousePassthrough && (hovered || focused));
  const readingMs = $derived((waiting ? Math.min(seconds, 5) : seconds) * 1000);
  const closeMs = 360;
  // 杖头越过最高点后，纸面随最后一小段弧线落下，读完前保持在这里。
  const settle = $derived((clearance / 2) * Math.max(0, (progress - 0.82) / 0.18));

  function reveal(value: number) {
    if (phase !== 'casting' && phase !== 'opening') return;
    progress = value;
    phase = value === 1 ? 'settling' : 'opening';
  }

  function close() {
    if (phase === 'open') phase = 'closing';
  }

  // 等父级处理完消息和姿势冲突再取画布。一次投递只启动一次，追加消息和语音事件不重播。
  onMount(() => {
    let disposed = false;
    let cancel: (() => void) | undefined;
    let timer: number | undefined;
    void tick().then(() => {
      if (disposed) return;
      if (prefersReducedMotion.current) return reveal(1);
      cancel = summon((value) => {
        if (!disposed) reveal(value);
      });
      if (!cancel) {
        // 坐着、探头或读书时保留原姿势，纸卷自己展开。
        travelMs = 880;
        reveal(0);
      }
      timer = window.setTimeout(() => {
        if (phase !== 'casting' && phase !== 'opening') return;
        // 解码超时先撤掉播放权，避免正文已经显示后迟到的图集又举起法杖。
        cancel?.();
        reveal(1);
      }, cancel ? reminderDuration : 200);
    });
    return () => {
      disposed = true;
      clearTimeout(timer);
      cancel?.();
    };
  });

  // 不依赖隐藏窗口的动画结束事件，最后一段裁切移动结束后才计入阅读时间。
  $effect(() => {
    if (phase === 'casting' || phase === 'opening') return;
    if (phase === 'open' && paused) return;
    const delay = prefersReducedMotion.current ? 0 : phase === 'settling' ? travelMs : closeMs;
    const timer = phase === 'open'
      ? window.setTimeout(close, readingMs)
      : window.setTimeout(phase === 'closing' ? next : () => (phase = 'open'), delay);
    return () => clearTimeout(timer);
  });
</script>

<section
  class="reminder-scroll"
  aria-label="待办提醒"
  data-phase={phase}
  style:--clearance={clearance + 'px'}
  style:--settle={settle + 'px'}
  style:--shown={(phase === 'closing' ? 0 : 100 * progress) + '%'}
  style:--travel={(phase === 'closing' ? closeMs : travelMs) + 'ms'}
>
  <div class="scroll">
    <div class="leaf">
      <div
        class="paper"
        role="group"
        data-interactive={phase === 'open' ? '' : undefined}
        inert={phase !== 'open'}
        onpointerenter={() => (hovered = true)}
        onpointerleave={() => (hovered = false)}
        onfocusin={(e) => (focused = (e.target as Element).matches(':focus-visible'))}
        onfocusout={() => (focused = false)}
      >
        <div class="heading" aria-hidden="true">待办提醒</div>
        <button class="close" aria-label="关闭提醒" onclick={close}><X size={14} /></button>
        <p aria-live="polite">{content}</p>
        {#if waiting}
          <button class="more" onclick={close}>下一条（{waiting}）<ChevronRight size={13} /></button>
        {/if}
      </div>
      <i class="pendant" aria-hidden="true"></i>
    </div>
    <i class="rod" aria-hidden="true"></i>
    <i class="rod moving" aria-hidden="true">
      <i class="roll"></i>
      <svg class="glow" viewBox="0 0 81 56" fill="none">
        <path d="M2 17 Q58 26 60 10 Q61 4 51 1 Q66 5 63 13 Q58 27 2 17" fill="#adf1ff"/>
        <path d="M14 28 Q33 14 60 25 Q39 18 14 28" fill="#fff1a6"/>
        <g stroke="#ffcf66" stroke-width=".8" fill="#fffde7">
          <path d="M11 28 Q12 35 17 36 Q12 36 11 43 Q10 36 5 36 Q10 35 11 28Z"/>
          <path d="M66 19 Q67 24 71 25 Q67 26 66 31 Q65 26 61 25 Q65 24 66 19Z"/>
          <path d="M28 42 Q29 46 31 46 Q29 47 28 51 Q28 47 24 46 Q28 46 28 42Z"/>
        </g>
      </svg>
    </i>
  </div>
</section>

<style>
  /* 左轴固定。纸面先按最终宽度排版，右轴与裁切线共用同一份进度，字形始终等大。 */
  .reminder-scroll {
    flex: none;
    width: max-content;
    min-width: min(226px, 100%);
    max-width: min(278px, 100%);
    padding: 16px 19px 16px 13px;
    margin-bottom: var(--clearance);
    color: #492714;
    pointer-events: none;
    isolation: isolate;
  }
  .scroll {
    position: relative;
    translate: 0 var(--settle);
    transform-origin: left center;
    filter: drop-shadow(0 2px 1px #48220942) drop-shadow(0 5px 5px #311f2924);
  }
  .leaf {
    clip-path: inset(-1px calc(100% - var(--shown)) -18px 0);
  }
  .paper {
    position: relative;
    padding: 10px 19px 14px;
    background:
      url('../assets/pet/reminder/sheet.svg') center / 100% 100%,
      radial-gradient(ellipse at 52% 41%, #fff9e6, #ffecc4 73%, #ebbf7a);
    border-block: 1px solid #93531d;
    box-shadow: inset 0 0 0 2px #ffdf95, inset 0 0 10px #be742873;
  }
  .paper[data-interactive] {
    pointer-events: auto;
  }
  .heading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 9px;
    margin: 0 12px 4px;
    font-weight: 700;
    font-size: 13px;
    line-height: 1.5;
    letter-spacing: .1em;
    color: #703b16;
  }
  .heading::before, .heading::after {
    content: '';
    width: 35px;
    height: 6px;
    background: linear-gradient(90deg, #f2ce87, #ca821c);
    clip-path: polygon(0 50%, 82% 34%, 91% 0, 100% 50%, 91% 100%, 82% 66%);
  }
  .heading::after {
    transform: rotate(180deg);
  }
  p {
    width: fit-content;
    max-width: 100%;
    max-height: 192px;
    overflow: auto;
    overscroll-behavior: contain;
    margin: 0 auto;
    padding: 0 3px;
    font-size: 16px;
    line-height: 1.5;
    font-weight: 600;
    text-wrap: pretty;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    scrollbar-width: thin;
    scrollbar-color: #ae743d #edca8e55;
    user-select: text;
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    border: 0;
    color: #784419;
    background: transparent;
  }
  .close {
    position: absolute;
    top: 6px;
    right: 8px;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    padding: 0;
  }
  .more {
    margin: 7px auto -2px;
    border-radius: 12px;
    padding: 4px 8px 4px 12px;
    font-size: 12px;
    font-weight: 600;
    background: #ba79331a;
  }
  button:hover {
    background: #a451172e;
  }
  .pendant {
    position: absolute;
    bottom: -13px;
    left: 50%;
    width: 43px;
    height: 24px;
    margin-left: -21.5px;
    background: url('../assets/pet/reminder/pendant.svg') center / contain no-repeat;
  }
  .rod, .roll {
    position: absolute;
    top: 2px;
    bottom: 2px;
    width: 11px;
    margin-left: -5.5px;
    border: 1px solid #713513;
    border-radius: 4px;
    background: linear-gradient(90deg, #e0a45d, #ffe1aa 14%, #fff7db 47%, #fbdba5 78%, #c18540);
    box-shadow: 1px 0 3px #72391d70;
  }
  .rod {
    left: 0;
  }
  .rod::before, .rod::after {
    content: '';
    position: absolute;
    left: 50%;
    margin-left: -8px;
    width: 16px;
    height: 20px;
    background: url('../assets/pet/reminder/roller.svg') center / contain no-repeat;
  }
  .rod::before { top: -18px; }
  .rod::after { bottom: -18px; transform: scaleY(-1); }
  .moving {
    left: var(--shown);
    width: 15px;
    margin-left: -7.5px;
    box-shadow: -2px 0 5px #a65b1f70;
  }
  .roll {
    z-index: -1;
    left: 100%;
    background: linear-gradient(#b56f27, #ffe1a6 3%, #fce3b1 94%, #c28539);
  }
  [data-phase='casting'] .scroll {
    visibility: hidden;
  }
  .glow {
    position: absolute;
    left: 50%;
    top: 100%;
    width: 81px;
    margin-left: -40px;
    filter: drop-shadow(0 0 2px #fffcec);
    opacity: 0;
  }
  @media (prefers-reduced-motion: no-preference) {
    .leaf { transition: clip-path var(--travel) linear; }
    .moving { transition: left var(--travel) linear; }
    [data-phase='opening'] .scroll, [data-phase='settling'] .scroll {
      transition: translate var(--travel) linear;
    }
    [data-phase='opening'] .scroll {
      animation: appear 270ms ease-out both;
    }
    [data-phase='closing'] .scroll {
      animation: vanish var(--travel) ease-in both;
    }
    [data-phase='opening'] .glow, [data-phase='settling'] .glow {
      opacity: 1;
    }
    [data-phase='open'] .glow {
      transition: opacity 410ms ease-out;
    }
    [data-phase='opening'] .glow g, [data-phase='settling'] .glow g {
      animation: twinkle 520ms ease-in-out alternate infinite;
    }
    @keyframes appear {
      0% { opacity: 0; transform: scale(.65, .3); }
      72% { opacity: 1; transform: scale(1, 1.04); }
      100% { transform: none; }
    }
    @keyframes vanish {
      0%, 72% { opacity: 1; transform: none; }
      100% { opacity: 0; transform: scale(.7, .38); }
    }
    @keyframes twinkle {
      from { opacity: .4; transform: translateY(2px); }
      to { opacity: 1; transform: translateY(-3px); }
    }
  }
</style>
