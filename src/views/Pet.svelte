<script lang="ts">
  import { onMount, tick } from 'svelte';
  import MagicBook from './MagicBook.svelte';
  import ReminderScroll from './ReminderScroll.svelte';
  import { ListTodo, Send, X } from 'lucide-svelte';
  import {
    answerQuiz,
    dismissQuiz,
    getMood,
    getMousePassthrough,
    getSettings,
    inTauri,
    openPetMenu,
    sendMessage,
    setPetControls,
    takeLocalActionNotices,
  } from '../lib/api';
  import { latestRead, subscriptionScope } from '../lib/events';
  import { displaySetting } from '../lib/settings';
  import { errorText, formatDue, formatRepeat } from '../lib/format';
  import { observePetLayout, petImage } from '../lib/petLayout';
  import { playPetIdle } from '../lib/petIdle';
  import { controlsHover, isTaskbarPose, type ControlPose } from '../lib/petControls';
  import { glideHeight, transformHeight } from '../lib/petGlide';
  import { petStage } from '../lib/petClip';
  import { standingStage } from '../lib/petStanding';
  import { reminderStage } from '../lib/petReminder';
  import {
    present,
    advance,
    closeQuiz,
    presentAction,
    type Bubble,
    type Answer,
  } from '../lib/bubbles';
  import type { Mood, PetHead, Todo, VoiceStatus } from '../lib/types';

  let root: HTMLElement;
  let image: HTMLImageElement;
  let idle: HTMLCanvasElement;
  // 首轮 effect 可能早于 onMount。控制器就绪时要重新订阅移动偏好、悬停和对话状态。
  let motion = $state.raw<ReturnType<typeof playPetIdle>>();
  let input = $state<HTMLInputElement>();
  let text = $state('');
  let sending = $state(false);
  let voiceBusy = $state(false);
  let composerVisible = $state(false);
  let mousePassthrough = $state(false);
  let petHovered = $state(false);
  let head = $state<PetHead>('hat');
  let pose = $state<ControlPose>('standing');
  let autoMove = $state(false);
  let tapTimer = 0;
  let book = $state<HTMLButtonElement>();
  let viewportWidth = $state(window.innerWidth);
  let controlsVisible = $state(false);
  let bookCovered = $state(false);
  let dragging = false;
  const hover = controlsHover((visible) => {
    controlsVisible = visible;
    if (!visible) bookCovered = false;
  });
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
  // 大号探头时若书已抵着原窗口右边，向上给按钮让出一行。输入框和气泡共用这条避让线。
  const peekRoom = $derived(Math.max(
    petStage.peekHeight * scale,
    book && viewportWidth < 2 * ((pose === 'gliding' ? 74 : 64) * scale + 95) ? 128 : 0,
  ));
  $effect(() => {
    motion?.setMovement(autoMove, petHovered || controlsVisible);
  });

  // 按钮在独立窗口。只把书的外侧位置交给二级菜单避让，不把按钮计入桌宠自身的布局。
  $effect(() => {
    const bookRight = controlsVisible && book ? book.getBoundingClientRect().right - viewportWidth / 2 : undefined;
    void setPetControls(controlsVisible ? { head, pose, scale, bookRight } : null).catch((error) => {
      hover.dismiss();
      fail(error);
    });
  });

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
  const reminderId = $derived(activeKind === 'reminder_due' ? activeId : undefined);
  $effect(() => {
    // 麦克风捕获到用户说话时就收书，不等转写完成。待听、主动气泡和桌宠自己的朗读不算用户开口。
    const userActive = thinking || composerVisible ||
      voice.state === 'speaking' || voice.state === 'recognizing' || voice.state === 'thinking';
    motion?.setInteracting(Boolean(active || todoNotice || userActive), userActive);
  });
  $effect(() => {
    // 麦克风的 speaking 代表用户在说话，不能当作桌宠的口型信号。
    const reply = activeKind === 'error' || activeKind?.startsWith('local_action_') ? null : active;
    motion?.speech.message(reply?.id ?? '', reply?.content.length ?? 0);
  });
  const quizDeadline = $derived(active?.quiz ? active.created_at + quizSeconds * 1000 : null);
  $effect(() => {
    if (!activeId || reminderId) return;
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
    const layout = observePetLayout(root, image, idle);
    const player = playPetIdle(image, idle, layout.publish, (next) => (pose = next), fail);
    motion = player;
    const events = subscriptionScope(fail);
    events.on('pet-dragged', () => {
      clearTimeout(tapTimer);
      dragging = true;
      hover.dismiss();
      player.drag();
    });
    function tap() {
      clearTimeout(tapTimer);
      if (dragging || composerVisible || mousePassthrough || document.hidden) return;
      // 给双击打开输入框留出判断时间，避免一次双击连续触发变身和变回。
      if (isTaskbarPose(pose)) tapTimer = window.setTimeout(player.tap, 270);
      else player.tap();
    }
    events.on('pet-tapped', tap);
    events.on('pet-position-reset', () => {
      clearTimeout(tapTimer);
      dragging = false;
      hover.dismiss();
      player.reset();
    });
    events.on('pet-dropped', (drop) => {
      dragging = false;
      player.drop(drop);
    });
    events.on('pet-pose-requested', (choice) => {
      clearTimeout(tapTimer);
      hover.dismiss();
      if (!mousePassthrough && !dragging) player.selectPose(choice);
    });
    events.on('pet-playback', player.speech.playback);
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
      if (enabled) {
        clearTimeout(tapTimer);
        hover.dismiss();
        composerVisible = false;
      }
    });
    events.on('pet-hover-changed', (value) => {
      petHovered = value;
      hover.pet(value && !dragging && !mousePassthrough && !composerVisible && !document.hidden);
    });
    events.on('pet-controls-hover', hover.panel);
    events.on('pet-controls-cover-book', (covered) => (bookCovered = controlsVisible && covered));
    events.on('pet-controls-dismissed', hover.dismiss);
    events.on('pet-outfit-changed', (id) => (outfit = id));
    let changedMove = false;
    events.on('pet-auto-move-changed', (value) => {
      changedMove = true;
      autoMove = value;
    });
    let changedHead = false;
    events.on('pet-head-changed', (value) => {
      changedHead = true;
      head = value;
      void player.selectHead(head).catch(fail);
    });
    events.on('study-enabled-changed', refreshMood);
    events.on('study-quiz-closed', (id) => {
      ({ active, queue, answer } = closeQuiz({ active, queue, answer }, id, quizSeconds));
    });
    events.on('study-quiz-ttl-changed', (seconds) => (quizSeconds = seconds));
    void getSettings()
      .then((s) => {
        if (disposed) return;
        outfit = s.pet_outfit;
        if (!changedMove) autoMove = s.pet_auto_move;
        if (!changedHead) {
          head = s.pet_head;
          void player.selectHead(head).catch(fail);
        }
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
      clearTimeout(tapTimer);
      hover.dismiss();
      motion = undefined;
      player.dispose();
      layout.dispose();
      events.close();
      clearInterval(timer);
    };
  });

  async function openComposer() {
    clearTimeout(tapTimer);
    if (mousePassthrough) return;
    hover.dismiss();
    composerVisible = true;
    await tick();
    input?.focus();
  }
  function showMenu(event: MouseEvent) {
    event.preventDefault();
    clearTimeout(tapTimer);
    hover.dismiss();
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

<svelte:window bind:innerWidth={viewportWidth} onstorage={loadDisplay} oncontextmenu={(e) => e.preventDefault()} />
<svelte:document onvisibilitychange={() => {
  if (document.hidden) {
    clearTimeout(tapTimer);
    hover.dismiss();
  }
}} />
<main
  class="pet-window"
  bind:this={root}
  style:--peek-height={peekRoom + 'px'}
  style:--glide-height={Math.max(peekRoom, glideHeight * scale) + 'px'}
  style:--transform-height={Math.max(peekRoom, transformHeight * scale) + 'px'}
  style:--above-feet={(petStage.height - petStage.inset) * scale + 'px'}
  data-tauri-drag-region
>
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

  {#if reminderId && active}
    {#key reminderId}
      <ReminderScroll
        content={active.content}
        summon={(reveal) => motion?.remind(reveal)}
        clearance={pose === 'standing'
          ? (reminderStage.height - reminderStage.inset - petStage.height + petStage.inset) * scale
          : 0}
        waiting={queue.length}
        seconds={bubbleSeconds}
        {mousePassthrough}
        {next}
      />
    {/key}
  {:else if active || thinking}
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
    style:--pet-width={petStage.width * scale + 'px'}
    style:--pet-height={petStage.height * scale + 'px'}
    style:--action-width={standingStage.width * scale + 'px'}
    style:--action-height={standingStage.height * scale + 'px'}
    style:--action-inset={standingStage.inset * scale + 'px'}
    style:--reminder-width={reminderStage.width * scale + 'px'}
    style:--reminder-height={reminderStage.height * scale + 'px'}
    style:--reminder-inset={reminderStage.inset * scale + 'px'}
    style:--standing-height={petStage.standingHeight * scale + 'px'}
    style:--pet-inset={petStage.inset * scale + 'px'}
    aria-label="洛琪希，打瞌睡时单击唤醒，看书时单击收书，任务栏上单击切换探头和 Q 版，双击输入消息"
    title={mood?.label}
    ondblclick={openComposer}
    onpointerdown={(event) => {
      if (event.button === 0) motion?.twitch();
    }}
    onclick={(event) => {
      if (event.detail === 0) void openComposer();
      // Windows 拖动区可能吞掉 click，桌面版以原生松键后的判断为准。
      else if (event.detail === 1 && !inTauri()) motion?.tap();
    }}
    oncontextmenu={showMenu}
    data-tauri-drag-region
  >
    <canvas bind:this={idle} hidden aria-hidden="true"></canvas>
    <img bind:this={image} {src} alt="洛琪希" draggable="false" />
  </button>
  <MagicBook bind:button={book} covered={bookCovered} {scale} {mousePassthrough} {composerVisible} {fail} />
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
    width: var(--pet-width);
    height: var(--pet-height);
    --foot-inset: var(--pet-inset);
    /* 静态立绘的脚底始终在窗口底部上方 16px，给指尖的余量不改变吸附位置。 */
    margin-bottom: calc(-1 * var(--foot-inset));
    border: 0;
    background: transparent;
    filter: drop-shadow(0 14px 10px rgba(50, 35, 24, 0.18));
    transition: filter 0.18s ease-out;
  }
  .pet.hovered {
    filter: drop-shadow(0 12px 9px rgba(50, 35, 24, 0.25)) brightness(1.035);
  }
  .pet:active {
    filter: drop-shadow(0 10px 7px rgba(50, 35, 24, 0.22)) brightness(0.97);
  }
  .pet:has(:global(canvas:is([data-pose='spell'], [data-pose='reading']))) {
    width: var(--action-width);
    height: var(--action-height);
    --foot-inset: var(--action-inset);
  }
  .pet-window:has(:global(canvas[data-pose='spell'])) {
    /* 挥杖时让开右侧的杖尖。 */
    --book-bottom: 16px;
  }
  .pet:has(
    :global(
      canvas:is(
        [data-pose='sink'],
        [data-pose='peek'],
        [data-pose='peeking'],
        [data-pose='gliding'],
        [data-pose='transforming'],
        [data-pose='watching'],
        [data-pose='talking']
      )
    )
  ) {
    /* 落到栏后只剩预先裁好的像素，禁止阴影越过窗口和屏幕边界。 */
    filter: none;
    transition: none;
    clip-path: inset(0);
  }
  .pet-window:has(:global(canvas:is([data-pose='gliding'], [data-pose='transforming']))) {
    --form-height: var(--glide-height);
  }
  .pet-window:has(:global(canvas[data-pose='transforming'])) {
    --form-height: var(--transform-height);
  }
  .pet-window:has(
    :global(canvas:is([data-pose='peek'], [data-pose='peeking'], [data-pose='watching'], [data-pose='talking'], [data-pose='gliding'], [data-pose='transforming']))
  ) {
    /* 书的点击框高 58px，书顶留在气泡下方 8px。输入框展开时再给气泡腾出一行。 */
    --peek-gap: calc(var(--above-feet) - var(--form-height, var(--peek-height)));
    --book-bottom: calc(var(--form-height, var(--peek-height)) + 30px - 58px);
    --peek-input-bottom: calc(var(--form-height, var(--peek-height)) + 40px);
  }
  .pet-window:has(.pet-composer) {
    --composer-clearance: 76px;
  }
  .pet:has(:global(canvas:is([data-pose='peek'], [data-pose='peeking'], [data-pose='watching'], [data-pose='talking'], [data-pose='gliding'], [data-pose='transforming']))) {
    /* 让气泡贴近最高的帽尖，缩掉的透明区域也不能盖住输入、答题或关闭按钮。 */
    margin-top: calc(20px + var(--composer-clearance, 0px) - var(--peek-gap));
    clip-path: inset(calc(var(--peek-gap) - 1px) 0 0);
  }
  .pet img,
  .pet canvas {
    position: absolute;
    left: 0;
    bottom: var(--foot-inset);
    width: 100%;
    height: var(--standing-height);
    object-fit: contain;
    pointer-events: none;
  }
  .pet img {
    display: block;
  }
  .pet :global(canvas[data-pose]) {
    bottom: 0;
    height: 100%;
  }
  /* 挥杖越过待机画幅，画布沿脚底扩展。卷轴提前留出高度，收杖后正文仍在原位。 */
  .pet :global(canvas[data-pose='reminder']) {
    left: 50%;
    transform: translateX(-50%);
    bottom: calc(var(--foot-inset) - var(--reminder-inset));
    width: var(--reminder-width);
    height: var(--reminder-height);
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
    flex-shrink: 0;
    pointer-events: auto;
  }
  .todo-notice {
    position: relative;
    flex-shrink: 0;
    width: min(264px, 100% - 28px);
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
    width: min(264px, 100% - 28px);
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
    left: max(22px, 50% - 138px);
    right: max(22px, 50% - 138px);
    bottom: var(--peek-input-bottom, 76px);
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
