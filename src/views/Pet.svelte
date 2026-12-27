<script lang="ts">
  import { onMount, tick } from 'svelte';
  import MagicBook from './MagicBook.svelte';
  import { ListTodo, Send, X } from 'lucide-svelte';
  import {
    answerQuiz,
    dismissQuiz,
    getMood,
    getMousePassthrough,
    getSettings,
    openPetMenu,
    sendMessage,
    takeLocalActionNotices,
  } from '../lib/api';
  import { latestRead, subscriptionScope } from '../lib/events';
  import { displaySetting } from '../lib/settings';
  import { errorText, formatDue, formatRepeat } from '../lib/format';
  import { observePetLayout, petImage } from '../lib/petLayout';
  import { playPetIdle } from '../lib/petIdle';
  import {
    present,
    advance,
    closeQuiz,
    presentAction,
    type Bubble,
    type Answer,
  } from '../lib/bubbles';
  import type { Mood, Todo, VoiceStatus } from '../lib/types';

  let root: HTMLElement;
  let pet: HTMLButtonElement;
  let image: HTMLImageElement;
  let idle: HTMLCanvasElement;
  let input = $state<HTMLInputElement>();
  let text = $state('');
  let sending = $state(false);
  let voiceBusy = $state(false);
  let composerVisible = $state(false);
  let mousePassthrough = $state(false);
  let petHovered = $state(false);
  let scale = $state(displaySetting('petImageSize') / 100);
  let bubbleSeconds = $state(displaySetting('bubbleDisplaySeconds'));
  let quizSeconds = $state(60);
  let outfit = $state('default');
  let mood = $state<Mood | null>(null);
  let voice = $state<VoiceStatus>({ state: 'disabled' });
  let todoNotice = $state<Todo | null>(null);

  // 文字回复由命令返回，语音及后台消息由事件到达。后台消息不能结束正在进行的输入。
  let active = $state<Bubble | null>(null);
  let queue = $state<Bubble[]>([]);
  let answer = $state<Answer | null>(null);
  const hasQueued = $derived(queue.length > 0);
  const thinking = $derived(sending || voiceBusy);
  const src = $derived(petImage(outfit, active?.emotion ?? mood?.emotion ?? 'calm'));

  function next() {
    if (active?.quiz && (!answer || answer.error)) {
      void dismissQuiz(active.quiz.quiz_id).catch(fail);
    }
    ({ active, queue, answer } = advance(queue, quizSeconds));
  }
  function show(message: Bubble) {
    ({ active, queue, answer } = present({ active, queue, answer }, message, quizSeconds));
  }
  function fail(e: unknown) {
    show({
      id: crypto.randomUUID(),
      content: errorText(e),
      created_at: Date.now(),
      trigger_type: 'error',
    });
  }

  // 进度只改文字，不能每秒重置气泡的关闭计时。终态切换类型后重新给足阅读时间。
  const activeId = $derived(active?.id);
  const activeKind = $derived(active?.trigger_type);
  const quizDeadline = $derived(active?.quiz ? active.created_at + quizSeconds * 1000 : null);
  $effect(() => {
    if (!activeId) return;
    let ms = quizDeadline === null ? bubbleSeconds * 1000 : Math.max(1, quizDeadline - Date.now());
    if (hasQueued && (quizDeadline === null || answer?.correct != null)) {
      ms = Math.min(
        ms,
        quizDeadline !== null ? 1300 : activeKind === 'study_feedback' ? 2600 : 5000,
      );
    }
    const timer = window.setTimeout(next, ms);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    if (!todoNotice) return;
    const timer = window.setTimeout(() => (todoNotice = null), bubbleSeconds * 1000);
    return () => clearTimeout(timer);
  });

  function loadDisplay() {
    scale = displaySetting('petImageSize') / 100;
    bubbleSeconds = displaySetting('bubbleDisplaySeconds');
  }
  onMount(() => {
    const disposeLayout = observePetLayout(root, pet, image);
    const disposeIdle = playPetIdle(image, idle);
    const events = subscriptionScope(fail);
    const refreshMood = latestRead(
      getMood,
      (value) => (mood = value),
      () => {},
    );
    events.on('mood-changed', (value) => (mood = value));
    events.on('voice-status', (status) => {
      voice = status;
      if (status.state === 'error') {
        voiceBusy = false;
        fail(status.detail || '语音输入出错，请检查麦克风与语音设置');
      }
    });
    // 顺序领取插件通知。它们只在本窗口的气泡队列中流转，不冒充聊天回复。
    let disposed = false;
    let pending = Promise.resolve();
    function readNotices() {
      pending = pending
        .then(async () => {
          if (disposed) return;
          const notices = await takeLocalActionNotices();
          if (disposed) return;
          for (const notice of notices) {
            ({ active, queue, answer } = presentAction(
              { active, queue, answer },
              notice,
              quizSeconds,
            ));
          }
        })
        .catch(fail);
    }
    events.on('local-action-notices', readNotices);
    readNotices();
    events.on('assistant-message', (message) => {
      if (message.trigger_type === 'user_voice') voiceBusy = false;
      show(message);
    });
    events.on('voice-transcript', () => {
      voiceBusy = true;
    });
    events.on('todo-created', (todo) => (todoNotice = todo));
    events.on('mouse-passthrough-changed', (enabled) => {
      mousePassthrough = enabled;
      if (enabled) composerVisible = false;
    });
    events.on('pet-hover-changed', (hover) => (petHovered = hover));
    events.on('pet-outfit-changed', (id) => (outfit = id));
    events.on('study-enabled-changed', refreshMood);
    events.on('study-quiz-closed', (id) => {
      ({ active, queue, answer } = closeQuiz({ active, queue, answer }, id, quizSeconds));
    });
    events.on('study-quiz-ttl-changed', (seconds) => (quizSeconds = seconds));
    void getSettings()
      .then((s) => {
        outfit = s.pet_outfit;
        quizSeconds = s.study_quiz_ttl_seconds;
      })
      .catch(fail);
    void getMousePassthrough()
      .then((enabled) => (mousePassthrough = enabled))
      .catch(fail);
    void refreshMood();
    const timer = window.setInterval(refreshMood, 60000);
    return () => {
      disposed = true;
      disposeIdle();
      disposeLayout();
      events.close();
      clearInterval(timer);
    };
  });

  async function openComposer() {
    if (mousePassthrough) return;
    composerVisible = true;
    await tick();
    input?.focus();
  }
  function showMenu(event: MouseEvent) {
    event.preventDefault();
    void openPetMenu(event.clientX, event.clientY).catch(fail);
  }
  async function submit() {
    const content = text.trim();
    if (!content || sending) return;
    text = '';
    composerVisible = false;
    sending = true;
    if (active && active.trigger_type !== 'reminder_due' && !active.quiz) next();
    try {
      show(await sendMessage(content));
    } catch (e) {
      if (!text) text = content;
      fail(e);
    } finally {
      sending = false;
    }
  }
  async function choose(quizId: string, index: number) {
    if (answer && !answer.error) return;
    answer = { selected: index };
    try {
      const result = await answerQuiz(quizId, index);
      if (active?.quiz?.quiz_id !== quizId) return;
      if (result.status === 'expired' || result.correct_index == null) {
        active = { ...active, quiz: null, content: '这道题已失效。' };
        answer = null;
      } else answer = { selected: result.selected_index ?? index, correct: result.correct_index };
    } catch (e) {
      if (active?.quiz?.quiz_id === quizId) answer = { selected: index, error: errorText(e) };
    }
  }
</script>

<svelte:window onstorage={loadDisplay} oncontextmenu={(e) => e.preventDefault()} />
<main class="pet-window" bind:this={root} data-tauri-drag-region>
  {#if todoNotice}
    <div class="todo-notice">
      <ListTodo size={13} /><span
        >已创建待办：{todoNotice.title} · {formatDue(
          todoNotice.due_at_utc,
        )}{todoNotice.repeat_interval_minutes
          ? `（${formatRepeat(todoNotice.repeat_interval_minutes)}）`
          : ''}</span
      >
    </div>
  {/if}

  {#if active || thinking}
    <div class="speech-bubble" data-interactive>
      <div class="speech-body" aria-live="polite">
        <p>{active?.content ?? '正在想…'}</p>
        {#if active?.quiz}
          {@const quiz = active.quiz}
          {#if !active.content.includes(quiz.question)}<p class="question">{quiz.question}</p>{/if}
          <div class="quiz-options">
            {#each quiz.options as option, i}
              <button
                class="quiz-option"
                class:chosen={answer?.selected === i && answer.correct == null && !answer.error}
                class:correct={answer?.correct === i}
                class:wrong={answer?.selected === i &&
                  answer.correct != null &&
                  answer.correct !== i}
                disabled={!!answer && !answer.error}
                onclick={() => choose(quiz.quiz_id, i)}>{option}</button
              >
            {/each}
          </div>
          {#if answer?.error}<p role="alert">{answer.error} 请重试。</p>{/if}
        {/if}
        {#if queue.length}<button class="more" onclick={next}>下一条（{queue.length}）</button>{/if}
      </div>
      {#if active}<button class="bubble-close" aria-label="关闭气泡" onclick={next}
          ><X size={13} /></button
        >{/if}
    </div>
  {/if}
  <button
    class="pet"
    class:hovered={petHovered}
    bind:this={pet}
    style:width={172 * scale + 'px'}
    style:height={198 * scale + 'px'}
    aria-label="洛琪希，双击输入消息"
    title={mood?.label}
    ondblclick={openComposer}
    onclick={(event) => {
      if (event.detail === 0) void openComposer();
    }}
    oncontextmenu={showMenu}
    data-tauri-drag-region
  >
    <canvas bind:this={idle} hidden aria-hidden="true"></canvas>
    <img bind:this={image} {src} alt="洛琪希" draggable="false" />
  </button>
  <MagicBook {scale} {mousePassthrough} {composerVisible} {fail} />
  {#if composerVisible}
    <form
      class="pet-composer"
      data-interactive
      onsubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <input
        bind:this={input}
        bind:value={text}
        onkeydown={(e) => {
          if (e.key === 'Escape' && !e.isComposing) composerVisible = false;
        }}
        aria-label="输入消息"
        placeholder="和洛琪希说点什么…"
      />
      <button disabled={!text.trim() || sending} aria-label="发送"><Send size={16} /></button>
      <button type="button" aria-label="关闭输入" onclick={() => (composerVisible = false)}
        ><X size={16} /></button
      >
    </form>
  {/if}
  {#if voice.state !== 'disabled'}<i
      class="mic-indicator"
      data-interactive
      class:speaking={voice.state === 'speaking'}
      title={voice.detail || voice.state}
    ></i>{/if}
</main>

<style>
  :global(html:has(.pet-window)) {
    overflow: hidden;
  }
  .pet-window {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    padding: 12px 14px 16px;
  }
  .pet {
    position: relative;
    padding: 0;
    border: 0;
    background: transparent;
    filter: drop-shadow(0 14px 10px rgba(50, 35, 24, 0.18));
    transition: transform 0.18s ease-out;
  }
  .pet.hovered {
    transform: translateY(-3px);
  }
  .pet:active {
    transform: scale(0.98);
  }
  .pet img,
  .pet canvas {
    width: 100%;
    height: 100%;
    object-fit: contain;
    pointer-events: none;
  }
  .pet img {
    display: block;
  }
  .pet canvas {
    position: absolute;
    inset: 0;
  }
  .pet canvas:not([hidden]) + img {
    opacity: 0;
  }
  .speech-body {
    position: relative;
    z-index: 1;
    max-height: 300px;
    overflow-y: auto;
  }
  .speech-body .question {
    margin-top: 6px;
    font-weight: 650;
  }
  .more {
    position: relative;
    z-index: 1;
    border: none;
    padding: 5px 2px;
    background: none;
    color: var(--accent);
    font-size: 12px;
  }
  .todo-notice span {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .mic-indicator {
    position: absolute;
    right: 36px;
    bottom: 30px;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: #6ca46f;
    box-shadow: 0 0 0 4px rgba(108, 164, 111, 0.18);
  }
  .mic-indicator.speaking {
    background: #d57954;
    box-shadow: 0 0 0 5px rgba(213, 121, 84, 0.22);
  }
  .bubble-close {
    position: absolute;
    top: 6px;
    right: 8px;
    z-index: 2;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    color: #9a8c7d;
    background: transparent;
    cursor: pointer;
  }
  .bubble-close:hover {
    color: #5e4a3c;
    background: #f0e6da;
  }
  .pet-window {
    position: relative;
    pointer-events: none;
  }
  .pet {
    width: 172px;
    height: 198px;
    flex-shrink: 0;
    pointer-events: auto;
  }
  .todo-notice {
    position: relative;
    flex-shrink: 0;
    width: calc(100% - 28px);
    margin: 0 14px 4px;
    padding: 8px 12px;
    display: flex;
    align-items: center;
    gap: 6px;
    border: 1px solid rgba(108, 164, 111, 0.65);
    border-radius: 12px;
    color: #38663c;
    background: #eef6ec;
    box-shadow: 0 8px 20px rgba(55, 40, 28, 0.12);
    font-size: 12px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .todo-notice :global(svg) {
    flex-shrink: 0;
  }
  .speech-bubble {
    position: relative;
    flex-shrink: 0;
    width: calc(100% - 28px);
    margin: 0 14px 2px;
    padding: 13px 16px;
    border: 1px solid rgba(190, 177, 163, 0.85);
    border-radius: 18px;
    color: #39332d;
    background: #fff;
    box-shadow: 0 10px 26px rgba(55, 40, 28, 0.15);
    pointer-events: auto;
  }
  .speech-bubble::after {
    content: '';
    position: absolute;
    left: 61%;
    bottom: -13px;
    width: 22px;
    height: 22px;
    border-right: 1px solid rgba(190, 177, 163, 0.85);
    border-bottom: 1px solid rgba(190, 177, 163, 0.85);
    background: #fff;
    transform: skew(-20deg) rotate(45deg);
  }
  .speech-bubble p {
    position: relative;
    z-index: 1;
    margin: 0;
    padding-right: 16px;
    overflow-wrap: anywhere;
    font-size: 13px;
    line-height: 1.6;
    white-space: pre-wrap;
  }
  .pet-composer {
    position: absolute;
    z-index: 12;
    left: 22px;
    right: 22px;
    bottom: 76px;
    display: grid;
    grid-template-columns: minmax(0, 1fr) 34px 34px;
    gap: 6px;
    padding: 8px;
    border: 1px solid #d8cab9;
    border-radius: 13px;
    background: rgba(255, 250, 242, 0.97);
    box-shadow: 0 12px 28px rgba(55, 40, 28, 0.2);
    pointer-events: auto;
  }
  .pet-composer input {
    min-width: 0;
    border: 1px solid #ddd0c0;
    border-radius: 8px;
    padding: 8px 10px;
    outline: none;
    background: #fff;
  }
  .pet-composer button {
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 8px;
    color: #fff;
    background: #9b6047;
  }
  .pet-composer button[type='button'] {
    color: #75685c;
    background: #eee5db;
  }
  .pet-composer button:disabled {
    opacity: 0.35;
  }
  /* 桌宠气泡内的选择题选项 */
  .quiz-options {
    position: relative;
    z-index: 1;
    display: grid;
    gap: 6px;
    margin-top: 9px;
    padding-right: 16px;
  }
  .quiz-option {
    border: 1px solid #d8cab9;
    border-radius: 9px;
    padding: 7px 10px;
    color: #433a32;
    background: #fffaf3;
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }
  .quiz-option:hover:not(:disabled) {
    background: #f3e8da;
  }
  .quiz-option:disabled {
    cursor: default;
    opacity: 0.75;
  }
  .quiz-option.chosen {
    border-color: #9b6047;
    color: #8d482f;
    background: #f5e5d7;
    opacity: 1;
  }
  .quiz-option.correct {
    border-color: #6ca46f;
    color: #38663c;
    background: #eef6ec;
    opacity: 1;
  }
  .quiz-option.wrong {
    border-color: #c45e50;
    color: #803b37;
    background: #f9e9e7;
    opacity: 1;
  }

  .quiz-option {
    overflow-wrap: anywhere;
  }
  .mic-indicator {
    pointer-events: auto;
  }
  @media (prefers-reduced-motion: reduce) {
    .pet {
      transition: none;
    }
  }
</style>
