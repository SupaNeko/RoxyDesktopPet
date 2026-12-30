<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Armchair, BookOpenText, Check, ChevronRight, Eye, MoonStar, PersonStanding, RefreshCw, Sparkles, Sunrise } from 'lucide-svelte';
  import { isSeatedAction } from '../lib/petPosture';
  import hat from '../assets/pet/heads/face-hat.png';
  import cat from '../assets/pet/heads/face-cat.png';
  import bare from '../assets/pet/heads/face-bare.png';
  import { choosePetPose, getPetControls, inTauri, setPetHead, setPoseMenu } from '../lib/api';
  import { subscriptionScope } from '../lib/events';
  import { errorText } from '../lib/format';
  import { headLabels, nextHead } from '../lib/petHead';
  import { isTaskbarPose, type ControlPose, type PetControlsView } from '../lib/petControls';
  import type { PetHead, PetHitTestRect } from '../lib/types';

  const portraits = { hat, cat, bare };
  const regular = [
    { id: 'standing', title: '站立待机', short: '站立', icon: PersonStanding },
    { id: 'reading', title: '站立看书', short: '看书', icon: BookOpenText },
    { id: 'seated', title: '坐下休息', short: '坐下', icon: Armchair },
    { id: 'peeking', title: '躲进任务栏', short: '躲藏', icon: Eye },
  ] as const;
  const seated = [
    ...regular.slice(0, 3),
    { id: 'dozing', title: '打瞌睡', short: '瞌睡', icon: MoonStar },
    { id: 'stretching', title: '伸懒腰', short: '伸腰', icon: Sunrise },
    regular[3],
  ] as const;
  const forms = [
    { id: 'peeking', title: '探头', short: '探头', icon: Eye },
    { id: 'gliding', title: 'Q 版大头', short: 'Q 版', icon: Sparkles },
  ] as const;

  let view = $state<PetControlsView | null>(null);
  let visible = $state(false);
  let expanded = $state(false);
  let head = $state<PetHead>('hat');
  const docked = $derived(!!view && isTaskbarPose(view.pose));
  const choices = $derived(docked ? forms :
    view && (view.pose === 'seated' || isSeatedAction(view.pose)) ? seated : regular);
  const chibi = $derived(view?.pose === 'gliding');
  const shown = $derived(chibi && head === 'hat' ? 'bare' : head);
  const next = $derived<PetHead>(chibi ? (shown === 'cat' ? 'bare' : 'cat') : nextHead(head));
  let error = $state('');
  let trigger = $state<HTMLButtonElement>();
  let list = $state<HTMLDivElement>();
  let saving = false;
  let selecting = false;
  let headDelay: ReturnType<typeof setTimeout>;

  const bounds = (box: PetHitTestRect) =>
    `left:${box.x}px;top:${box.y}px;width:${box.width}px;height:${box.height}px`;

  function fail(reason: unknown) {
    error = errorText(reason);
  }

  function display(value: PetControlsView | null) {
    clearTimeout(headDelay);
    visible = !!value;
    if (value) {
      view = value;
      if (!saving) head = value.head;
    } else {
      expanded = false;
      error = '';
    }
  }

  onMount(() => {
    const events = subscriptionScope(fail);
    let updated = false;
    events.on('pet-controls-changed', (value) => {
      updated = true;
      display(value);
    });
    events.on('pet-hover-changed', (overPet) => {
      if (overPet) menu(false);
    });
    events.on('pet-control-pointed', point);
    void getPetControls().then((value) => {
      if (!updated) display(value);
    }).catch(fail);
    return () => {
      clearTimeout(headDelay);
      events.close();
    };
  });

  // 连点时先切换头像，再按顺序保存。后到的旧外观通知不能把下一次点击拨回去。
  async function cycleHead() {
    menu(false);
    error = '';
    head = next;
    if (saving) return;
    saving = true;
    try {
      for (;;) {
        const chosen = head;
        await setPetHead(chosen);
        if (head === chosen) break;
      }
    } catch (reason) {
      head = view?.head ?? 'hat';
      fail(reason);
    } finally {
      saving = false;
    }
  }

  function menu(open: boolean) {
    clearTimeout(headDelay);
    if (!visible || expanded === open) return;
    expanded = open;
    error = '';
    void setPoseMenu(open).catch(fail);
  }

  // 靠屏边时，去往首项的斜线路径可能擦过上面的头像。停在头像上才合起子菜单。
  function point(target: 'head' | 'motion' | 'menu' | null) {
    clearTimeout(headDelay);
    if (target === 'motion') menu(true);
    if (target === 'head' && expanded) headDelay = setTimeout(() => menu(false), 220);
  }

  async function select(pose: ControlPose) {
    if (selecting || !expanded || !view) return;
    selecting = true;
    try {
      await choosePetPose(pose);
      if (!inTauri()) view.pose = pose;
      menu(false);
    } catch (reason) {
      fail(reason);
    } finally {
      selecting = false;
    }
  }

  async function keys(event: KeyboardEvent) {
    if (event.key === 'Escape' && expanded) {
      menu(false);
      trigger?.focus();
      return;
    }
    if (!['ArrowDown', 'ArrowUp'].includes(event.key) || !visible) return;
    event.preventDefault();
    menu(true);
    await tick();
    if (!list) return;
    const items = Array.from(list.querySelectorAll<HTMLButtonElement>('button:enabled'));
    const i = items.findIndex((item) => item === document.activeElement);
    const step = event.key === 'ArrowDown' ? 1 : -1;
    items[i < 0 ? (step > 0 ? 0 : items.length - 1) : (i + step + items.length) % items.length]?.focus();
  }
</script>

<svelte:window onkeydown={keys} oncontextmenu={(event) => event.preventDefault()} />
{#if view}
  <main class="pet-controls" class:visible class:left={view.left} inert={!visible}>
    <div class="rail" role="group" aria-label="头饰和动作" style={bounds(view.rail)}>
      <button
        class="control head"
        data-head={shown}
        aria-label={'切换头饰，当前' + headLabels[shown] + '，下一个' + headLabels[next]}
        title={'切换头饰 · ' + headLabels[next]}
        onpointerenter={() => point('head')}
        onpointerleave={() => point(null)}
        onclick={cycleHead}
      >
        <span class="medallion">
          <img src={portraits[shown]} alt="" draggable="false" />
          <span class="badge"><RefreshCw size={10} strokeWidth={2.5} /></span>
        </span>
      </button>
      <button
        bind:this={trigger}
        class="control motion"
        aria-label="切换动作"
        aria-expanded={expanded}
        aria-controls="pose-list"
        onpointerenter={() => point('motion')}
        onclick={() => menu(true)}
      >
        <span class="medallion">
          <svg class="stride" viewBox="0 0 24 24" fill="none" stroke="currentColor"
            stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="15" cy="4" r="2.2" fill="currentColor" stroke="none" />
            <path d="m4 11 4-4 5 1 3 4h4m-7-4-3 6 5 2 1 5M10 14l-3 5H3" />
          </svg>
          <span class="badge"><ChevronRight size={13} strokeWidth={3} /></span>
        </span>
      </button>
    </div>

    <div class="flyout" class:expanded class:compact={view.menu.width < 132}
      class:icons={view.menu.width < 52} style={bounds(view.menu)} inert={!expanded}>
      <div class="menu" id="pose-list" bind:this={list} role="group" aria-label="选择动作"
        onpointerenter={() => point('menu')}>
        <div class="choices">
        {#each choices as item (item.id)}
          {@const disabled = !docked && item.id === 'peeking' && !view.canPeek}
          <button
            data-pose={item.id}
            aria-label={item.title}
            aria-pressed={view.pose === item.id}
            {disabled}
            title={disabled ? '当前屏幕底部没有可用的任务栏' : view.menu.width < 132 ? item.title : undefined}
            onclick={() => select(item.id)}
          >
            <item.icon size={17} strokeWidth={1.9} />
            {#if view.menu.width >= 52}<span>{view.menu.width < 132 ? item.short : item.title}</span>{/if}
            {#if view.pose === item.id && view.menu.width >= 132}<Check size={14} strokeWidth={2.5} />{/if}
          </button>
        {/each}
        </div>
        {#if docked}
          <button class="exit-taskbar" data-pose="standing" aria-label="回到站姿"
            title="回到站姿" onclick={() => select('standing')}>
            <PersonStanding size={17} strokeWidth={1.9} />
            {#if view.menu.width >= 52}<span>{view.menu.width < 132 ? '站立' : '回到站姿'}</span>{/if}
          </button>
        {/if}
      </div>
    </div>
    {#if error}<p role="alert" style={bounds(view.menu)}>{error}</p>{/if}
  </main>
{/if}

<style>
  :global(html:has(.pet-controls)) {
    overflow: hidden;
  }
  .pet-controls {
    --ink-blue: #303d68;
    --gold: #f4cf82;
    --enter: -10px;
    --ease: cubic-bezier(0.16, 1, 0.3, 1);
    user-select: none;
  }
  .pet-controls.left {
    --enter: 10px;
  }
  .rail, .flyout, p {
    position: absolute;
  }
  .rail {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
  }
  .control {
    padding: 0;
    width: 100%;
    aspect-ratio: 1;
    border: none;
    background: transparent;
    border-radius: 50%;
  }
  .medallion, .menu {
    opacity: 0;
    transform: translateX(var(--enter));
    transition: opacity 105ms, transform 125ms ease-in;
  }
  .visible .medallion, .visible .expanded .menu {
    opacity: 1;
    transform: none;
    transition: opacity 130ms, transform 190ms var(--ease);
    @starting-style {
      opacity: 0;
      transform: translateX(var(--enter));
    }
  }
  .visible .motion .medallion {
    transition-delay: 24ms;
  }
  .medallion {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    pointer-events: none;
    border-radius: 50%;
    background: var(--ink-blue);
    color: #fff6db;
    box-shadow: inset 0 0 0 1.5px #283055, inset 0 0 0 3px var(--gold),
      0 3px 6px rgb(29 26 53 / 29%);
  }
  .medallion img {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: #fff4d9;
  }
  .stride {
    width: 24px;
    height: 24px;
  }
  .badge {
    position: absolute;
    bottom: -1px;
    right: -2px;
    width: 15px;
    height: 15px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--ink-blue);
    background: var(--gold);
    border: 1px solid #43415c;
  }
  .left .badge {
    right: auto;
    left: -2px;
  }
  .left .motion .badge {
    transform: rotate(180deg);
  }
  .control:hover .medallion, .control[aria-expanded="true"] .medallion {
    background: #465b91;
    --gold: #ffe4a1;
  }
  .control:active .medallion {
    scale: .94;
  }
  .flyout:not(.expanded) {
    pointer-events: none;
  }
  .choices { display: contents; }
  .menu {
    display: grid;
    grid-auto-rows: 36px;
    max-height: 100%;
    overflow-y: auto;
    background: #fffaf0;
    padding: 5px;
    border-radius: 14px;
    box-shadow: inset 0 0 0 1px #d5b781, 0 4px 10px rgb(45 35 64 / 20%);
  }
  .menu button {
    display: grid;
    grid-template-columns: 17px minmax(0, 1fr) 14px;
    gap: 6px;
    align-items: center;
    padding: 0 6px;
    border: none;
    border-radius: 9px;
    background: transparent;
    color: #4b413c;
    text-align: left;
    font-size: 13px;
    white-space: nowrap;
  }
  .menu .exit-taskbar { box-shadow: 0 -1px #e9dfce; color: #736046; }
  .menu button:disabled { opacity: .55; }
  .menu button:hover:enabled { background: #f2e6cf; }
  .menu button[aria-pressed="true"] {
    background: #e5ebfa;
    color: var(--ink-blue);
    font-weight: 600;
  }
  .menu button:focus-visible { outline-offset: -2px; }
  .compact button {
    grid-template-columns: 17px auto;
    justify-content: center;
    gap: 2px;
    font-size: 12px;
    padding: 0;
  }
  .icons button { grid-template-columns: 17px; }
  p {
    margin: 0;
    padding: 10px;
    background: var(--field);
    color: #973f32;
    overflow-wrap: anywhere;
    font-size: 12px;
    border-radius: 10px;
  }
  @media (prefers-reduced-motion: reduce) {
    .pet-controls .medallion, .pet-controls .menu {
      transition: none;
      transform: none;
    }
  }
</style>
