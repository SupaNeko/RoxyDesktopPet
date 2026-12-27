<script lang="ts">
  import type { AppSettings } from '../../lib/types';
  let { settings = $bindable() }: { settings: AppSettings } = $props();
  // 题型配置：存储为逗号分隔字符串，保存时由后端规范化（至少保留一种）。
  const QUIZ_TYPE_OPTIONS = [
    { id: 'meaning', label: '给日文单词选中文意思' },
    { id: 'spelling', label: '给中文意思选日文单词' },
    { id: 'reading', label: '给日文单词选平假名读音' },
  ];
  const quizTypeOn = (id: string) => settings.study_quiz_types.split(',').includes(id);
  function toggleQuizType(id: string) {
    const selected = new Set(settings.study_quiz_types.split(',').filter(Boolean));
    if (selected.has(id)) {
      if (selected.size === 1) return;
      selected.delete(id);
    } else selected.add(id);
    settings.study_quiz_types = QUIZ_TYPE_OPTIONS.map((t) => t.id)
      .filter((t) => selected.has(t))
      .join(',');
  }
</script>

<section>
  <h2>会话与复习</h2>
  <button
    class="option"
    class:on={settings.study_isolated}
    aria-pressed={settings.study_isolated}
    onclick={() => (settings.study_isolated = !settings.study_isolated)}
    disabled={!settings.study_enabled}
  >
    <span
      ><strong>与主会话隔离</strong><small
        >{settings.study_isolated
          ? '学习模式下的对话使用独立会话，不影响日常聊天上下文'
          : '学习模式与日常聊天共享同一会话'}</small
      ></span
    >
  </button>
  <p class="note">开启隔离后，学习对话使用独立历史，日常主动搭话暂停。普通聊天不会附带词表。</p>
</section>
<section>
  <h2>主动复习</h2>
  <button
    class="option"
    class:on={settings.study_continuous_enabled}
    aria-pressed={settings.study_continuous_enabled}
    onclick={() => (settings.study_continuous_enabled = !settings.study_continuous_enabled)}
    disabled={!settings.study_enabled}
  >
    <span
      ><strong>持续出题模式</strong><small
        >{settings.study_continuous_enabled
          ? '答完接着练，词条都已掌握或今日没有可练的词时暂停'
          : '已关闭（使用下方间隔复习）'}</small
      ></span
    >
  </button>
  <button
    class="option"
    class:on={settings.study_review_enabled}
    aria-pressed={settings.study_review_enabled}
    onclick={() => (settings.study_review_enabled = !settings.study_review_enabled)}
    disabled={!settings.study_enabled || settings.study_continuous_enabled}
  >
    <span
      ><strong>主动巩固复习</strong><small
        >{settings.study_continuous_enabled
          ? '持续出题模式下不生效'
          : settings.study_review_enabled
            ? '在随机间隔到达时主动出一道选择题考你'
            : '已关闭'}</small
      ></span
    >
  </button>
  <div class="interval-grid">
    <label
      >最短间隔（分钟）<input
        type="number"
        min="1"
        max="10080"
        bind:value={settings.study_review_min_minutes}
        disabled={!settings.study_enabled ||
          !settings.study_review_enabled ||
          settings.study_continuous_enabled}
      /></label
    >
    <label
      >最长间隔（分钟）<input
        type="number"
        min="1"
        max="10080"
        bind:value={settings.study_review_max_minutes}
        disabled={!settings.study_enabled ||
          !settings.study_review_enabled ||
          settings.study_continuous_enabled}
      /></label
    >
    <label
      >每日上限<input
        type="number"
        min="1"
        max="50"
        bind:value={settings.study_review_daily_limit}
        disabled={!settings.study_enabled ||
          !settings.study_review_enabled ||
          settings.study_continuous_enabled}
      /></label
    >
  </div>
  <label
    >答题气泡显示时间（秒）<input
      type="number"
      min="5"
      max="3600"
      bind:value={settings.study_quiz_ttl_seconds}
      disabled={!settings.study_enabled}
    /></label
  >
  <p class="note">
    按学习节奏在上述区间内安排练习。没有到期的词或已达新词上限时可跳过。未答完的题不会重复出现。
  </p>
  <div class="voice-modes">
    {#each QUIZ_TYPE_OPTIONS as quizType (quizType.id)}
      <label
        ><input
          type="checkbox"
          checked={quizTypeOn(quizType.id)}
          disabled={!settings.study_enabled}
          onchange={() => toggleQuizType(quizType.id)}
        />{quizType.label}</label
      >
    {/each}
  </div>
  <p class="note">勾选启用的题型（至少保留一种），洛琪希出题时会严格使用勾选的题型。</p>
</section>
