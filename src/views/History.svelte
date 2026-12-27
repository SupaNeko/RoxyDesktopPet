<script lang="ts">
  import AgentRuns from './AgentRuns.svelte';
  import { onWindowActive } from '../lib/window';
  import { onMount, tick } from 'svelte';
  import { MessageCircle } from 'lucide-svelte';
  import { listMainSessionHistory, listStudyHistory } from '../lib/api';
  import { studyTimeline as timeline, triggerLabels } from '../lib/history';
  import { errorText, formatDay, formatTime, sameDay } from '../lib/format';
  import type { Message, StudyHistory } from '../lib/types';

  const PAGE_SIZE = 50;
  let error = $state('');
  let historyTab = $state<'main' | 'study' | 'tasks'>('main');
  let historyMessages = $state<Message[]>([]);
  let historyExhausted = $state(false);
  let studyHistory = $state<StudyHistory>({ messages: [], quizzes: [] });
  const studyTimeline = $derived(timeline(studyHistory));
  const studyAnswered = $derived(studyHistory.quizzes.filter((q) => q.selected_index !== null));
  const studyCorrectRate = $derived(
    studyAnswered.length === 0
      ? 0
      : Math.round((studyAnswered.filter((q) => q.is_correct).length / studyAnswered.length) * 100),
  );

  let loading = $state(true);
  let request = 0;

  async function load(initial = true) {
    if (historyTab === 'tasks') {
      request++;
      loading = false;
      error = '';
      return;
    }
    if (!initial && (loading || historyExhausted)) return;
    const key = ++request;
    const height = document.documentElement.scrollHeight;
    loading = true;
    error = '';
    try {
      if (historyTab === 'study') {
        const result = await listStudyHistory();
        if (key !== request) return;
        studyHistory = result;
      } else {
        const page = await listMainSessionHistory(
          initial ? undefined : historyMessages[0],
          PAGE_SIZE,
        );
        if (key !== request) return;
        historyExhausted = page.length < PAGE_SIZE;
        historyMessages = initial ? page : [...page, ...historyMessages];
      }
      loading = false;
      await tick();
      if (key !== request) return;
      // 前插一页时锚定原本阅读的位置。
      const next = document.documentElement.scrollHeight;
      if (initial) window.scrollTo(0, next);
      else window.scrollBy(0, next - height);
    } catch (e) {
      if (key === request) error = errorText(e);
    } finally {
      if (key === request) loading = false;
    }
  }

  function show(tab: 'main' | 'study' | 'tasks') {
    historyTab = tab;
    void load();
  }

  onMount(() => onWindowActive(() => load()));
</script>

{#snippet bubble(message: Message)}
  <div class="history-row" class:user={message.role === 'user'}>
    <div class="history-bubble">
      <p>{message.content}</p>
      <time
        >{formatTime(message.created_at)}{#if triggerLabels[message.trigger_type]}
          · {triggerLabels[message.trigger_type]}{/if}</time
      >
    </div>
  </div>
{/snippet}

<main class="page history-page">
  <header>
    <h1>历史会话</h1>
    <small
      >{historyTab === 'main'
        ? '含主动消息与提醒'
        : historyTab === 'study'
          ? '学习对话与答题记录'
          : '最近 50 项任务'}</small
    >
  </header>
  <nav class="settings-tabs history-tabs" aria-label="历史会话">
    <button
      class:on={historyTab === 'main'}
      aria-pressed={historyTab === 'main'}
      onclick={() => show('main')}>主会话</button
    >
    <button
      class:on={historyTab === 'study'}
      aria-pressed={historyTab === 'study'}
      onclick={() => show('study')}>学习会话</button
    >
    <button
      class:on={historyTab === 'tasks'}
      aria-pressed={historyTab === 'tasks'}
      onclick={() => show('tasks')}>后台任务</button
    >
  </nav>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if historyTab === 'tasks'}<AgentRuns />{:else if historyTab === 'main'}
    <div class="history-list" style="overflow-anchor:none">
      {#if !historyExhausted && historyMessages.length > 0}
        <button class="ghost-button history-more" onclick={() => load(false)} disabled={loading}
          >{loading ? '加载中…' : '加载更早的对话'}</button
        >
      {/if}
      {#if historyMessages.length === 0 && !loading}
        <div class="todo-empty">
          <MessageCircle size={30} /><strong>暂无历史会话</strong><span
            >和洛琪希聊几句之后再来吧。</span
          >
        </div>
      {/if}
      {#each historyMessages as message, i (message.id)}
        {@const prev = i > 0 ? historyMessages[i - 1] : null}
        {#if !prev || !sameDay(prev.created_at, message.created_at)}
          <div class="history-day">{formatDay(message.created_at)}</div>
        {/if}

        {@render bubble(message)}
      {/each}
      {#if loading && !historyMessages.length}<p class="history-hint">加载中…</p>{/if}
    </div>
  {:else}
    <div class="history-list">
      <p class="usage-asr">
        最近共 {studyHistory.quizzes.length} 题 · 已作答 {studyAnswered.length} 题 · 正确率 {studyCorrectRate}%
      </p>
      {#if loading}<p class="history-hint">加载中…</p>{/if}
      {#if !loading && studyTimeline.length === 0}
        <div class="todo-empty">
          <MessageCircle size={30} /><strong>暂无学习记录</strong><span
            >在设置中开启日语学习模式并启用单词组后，复习题会记录在这里。</span
          >
        </div>
      {/if}
      {#each studyTimeline as item, i (item.kind === 'quiz' ? 'quiz-' + item.quiz.quiz_id : 'msg-' + item.msg.id)}
        {@const prev = i > 0 ? studyTimeline[i - 1] : null}
        {#if !prev || !sameDay(prev.ts, item.ts)}
          <div class="history-day">{formatDay(item.ts)}</div>
        {/if}
        {#if item.kind === 'quiz'}
          {@const quiz = item.quiz}
          <div class="quiz-card">
            <div class="quiz-card-head">
              <strong>{quiz.question}</strong>
              <span
                class="status-badge"
                class:configured={quiz.is_correct === true}
                class:error={quiz.is_correct === false}
                >{quiz.selected_index === null
                  ? '未作答'
                  : quiz.is_correct
                    ? '答对了'
                    : '答错了'}</span
              >
            </div>
            <div class="quiz-card-options">
              {#each quiz.options as option, i}
                <span
                  class="quiz-card-option"
                  class:correct={i === quiz.correct_index}
                  class:wrong={quiz.selected_index === i && quiz.is_correct === false}
                  >{option}{#if i === quiz.correct_index}
                    ✓{:else if quiz.selected_index === i && quiz.is_correct === false}
                    ✗ 你的选择{/if}</span
                >
              {/each}
            </div>
            <p class="note">
              {#if quiz.word}{quiz.word}（{quiz.kana}）· {quiz.meaning} ·
              {/if}{formatTime(quiz.created_at)}{quiz.source === 'study_review'
                ? ' · 主动复习'
                : ''}
            </p>
          </div>
        {:else}
          {@render bubble(item.msg)}
        {/if}
      {/each}
    </div>
  {/if}
</main>

<style>
  .history-list {
    display: grid;
    gap: 8px;
  }
  .history-more {
    justify-self: center;
  }
  .history-more:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .history-day {
    justify-self: center;
    margin: 10px 0 2px;
    padding: 3px 12px;
    border-radius: 999px;
    color: #81766b;
    background: #eae2d5;
    font-size: 11px;
  }
  .history-row {
    display: flex;
  }
  .history-row.user {
    justify-content: flex-end;
  }
  .history-bubble {
    max-width: 78%;
    padding: 10px 13px 6px;
    border: 1px solid #ded2c4;
    border-radius: 14px;
    background: #fffaf3;
  }
  .history-row.user .history-bubble {
    color: #fff;
    border-color: #9b6047;
    background: #9b6047;
  }
  .history-bubble p {
    margin: 0;
    font-size: 13px;
    line-height: 1.6;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .history-bubble time {
    display: block;
    margin-top: 3px;
    color: #a3968a;
    font-size: 10px;
    text-align: right;
  }
  .history-row.user .history-bubble time {
    color: rgba(255, 255, 255, 0.72);
  }
  .history-hint {
    justify-self: center;
    margin: 4px 0 0;
    color: #81766b;
    font-size: 11px;
  }
  /* 历史页：学习标签与答题记录卡片 */
  .history-tabs {
    margin: -10px 0 12px;
  }
  .quiz-card {
    display: grid;
    gap: 8px;
    padding: 12px 13px;
    border: 1px solid #ded2c4;
    border-radius: 12px;
    background: #fffaf3;
  }
  .quiz-card-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .quiz-card-head strong {
    font-size: 13px;
    line-height: 1.5;
  }
  .quiz-card-options {
    display: grid;
    gap: 5px;
  }
  .quiz-card-option {
    padding: 6px 10px;
    border: 1px solid #e4d9ca;
    border-radius: 8px;
    font-size: 12px;
    color: #5e554d;
  }
  .quiz-card-option.correct {
    border-color: #6ca46f;
    color: #38663c;
    background: #eef6ec;
  }
  .quiz-card-option.wrong {
    border-color: #c45e50;
    color: #803b37;
    background: #f9e9e7;
  }
  .quiz-card .note {
    margin: 0;
  }
</style>
