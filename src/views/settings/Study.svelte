<script lang="ts">
  import { onMount } from 'svelte';
  import { BookOpen, Check, Play, RefreshCw } from 'lucide-svelte';
  import {
    getLearningHome,
    inTauri,
    organizeStudy,
    practiceNow,
    dismissStudyGuide,
    listAgentRuns,
  } from '../../lib/api';
  import { latestRead, subscriptionScope } from '../../lib/events';
  import { errorText } from '../../lib/format';
  import { focusLabels } from '../../lib/learning';
  import type { AppSettings, LearningHome, AgentRun } from '../../lib/types';
  import StudyNotebook from './StudyNotebook.svelte';
  import StudyPreferences from './StudyPreferences.svelte';
  import StudyChanges from './StudyChanges.svelte';
  import StudySchedule from './StudySchedule.svelte';
  import './study.css';

  let { settings = $bindable() }: { settings: AppSettings } = $props();
  const tabs = {
    today: '今日计划',
    words: '词本',
    preferences: '偏好',
    changes: '整理记录',
    schedule: '复习设置',
  };
  type Tab = keyof typeof tabs;
  const keys = Object.keys(tabs) as Tab[];
  let tab = $state<Tab>('today');
  let visited = $state<Partial<Record<Tab, boolean>>>({});
  let home = $state<LearningHome>();
  let task = $state<AgentRun>();
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let instruction = $state('');
  const active = $derived(home?.groups.find((g) => g.enabled && !g.file_missing));
  const plan = $derived(home?.plan);
  const ready = $derived(home?.enabled && settings.study_enabled && !!active);

  function fail(e: unknown) {
    error = errorText(e);
  }
  const reload = latestRead(getLearningHome, (value) => (home = value), fail);
  const tasks = latestRead(
    listAgentRuns,
    (rows) => (task = rows.find((row) => row.kind === 'study' || row.kind === 'study_auto')),
    fail,
  );
  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('study-progress-changed', reload);
    events.on('study-enabled-changed', reload);
    events.on('agent-runs-changed', tasks);
    void reload();
    void tasks();
    return events.close;
  });
  function open(key: Tab) {
    tab = key;
    visited[key] = true;
    notice = '';
    error = '';
    window.scrollTo(0, 0);
  }
  async function run(action: () => Promise<string>) {
    if (busy) return false;
    busy = true;
    notice = '';
    error = '';
    try {
      notice = await action();
      await reload();
      return true;
    } catch (e) {
      fail(e);
      await reload();
      return false;
    } finally {
      busy = false;
    }
  }
  async function organize() {
    const text = instruction.trim() || '整理近期日语学习内容，补全薄弱词的双语例句，维护学习偏好';
    if (
      await run(async () => {
        const id = await organizeStudy(text);
        await tasks();
        return '已交给后台任务 #' + id + '。可以继续聊天。';
      })
    )
      instruction = '';
  }
  function requestGuide() {
    return run(async () => {
      const id = await organizeStudy('根据最近的作答和学习偏好，帮我制定日语学习计划');
      await tasks();
      return '洛琪希正在准备学习建议，任务 #' + id + '。';
    });
  }
  function exercise() {
    return run(async () => {
      await practiceNow();
      return '题目已发到桌宠气泡。';
    });
  }
</script>

<div class="study">
  <div class="study-switch">
    <button
      class="option"
      class:on={settings.study_enabled}
      aria-pressed={settings.study_enabled}
      onclick={() => (settings.study_enabled = !settings.study_enabled)}
    >
      <span
        ><strong>启用日语学习模式</strong><small>
          {#if home && home.enabled !== settings.study_enabled}
            点击底部「保存设置」使切换生效
          {:else if settings.study_enabled}
            {settings.study_isolated ? '学习会话独立保存' : '与日常聊天共享会话'} · {home?.profile
              .auto_organize
              ? '自动整理已开'
              : '仅按要求整理'}
          {:else}
            可先浏览内置词本，开启后由洛琪希安排复习
          {/if}
        </small></span
      >
    </button>
  </div>
  <nav class="study-tabs" aria-label="学习内容">
    {#each keys as key}
      <button aria-pressed={tab === key} class:chosen={tab === key} onclick={() => open(key)}
        >{tabs[key]}</button
      >
    {/each}
  </nav>
  {#if !home}
    {#if error}<p class="error" role="alert">{error}</p>
      <button class="ghost-button" onclick={reload}>重试</button>
    {:else}<p class="note">正在读取学习记录…</p>{/if}
  {:else}
    {#if tab === 'today'}
      <section>
        {#if active && plan}
          <div class="study-head">
            <h2><BookOpen size={17} />{active.name}</h2>
            <button class="text-action" onclick={() => open('words')}
              >查看单词（{active.word_count}）</button
            >
          </div>
          <dl class="today-stats">
            <div>
              <dt>今日新词</dt>
              <dd>{plan.introduced}<small> / {home.profile.daily_new}</small></dd>
            </div>
            <div>
              <dt>答对 / 作答</dt>
              <dd>{plan.correct}<small> / {plan.attempts}</small></dd>
            </div>
            <div>
              <dt>到期复习</dt>
              <dd>{plan.due}</dd>
            </div>
          </dl>
          <p class="plan-text">{plan.reason}</p>
          {#if plan.next.length}<p class="next-words" lang="ja">{plan.next.join('　·　')}</p>{/if}
          <div class="study-actions">
            <button
              class="test-button"
              disabled={!ready || busy || !inTauri() || active.word_count < 3}
              onclick={exercise}><Play size={14} />现在练一题</button
            >
            <button class="text-action" onclick={() => open('preferences')}
              >重点 · {focusLabels[plan.focus]}</button
            >
            {#if ready && inTauri() && !plan.guide}
              <button
                class="text-action"
                disabled={busy || task?.status === 'running'}
                onclick={requestGuide}>请洛琪希安排学习</button
              >
            {/if}
          </div>
          {#if plan.guide}
            {@const guide = plan.guide}
            <div class="lesson-note">
              <div class="study-head">
                <strong>洛琪希的学习建议</strong>
                <button
                  class="text-action"
                  disabled={busy}
                  onclick={() => run(() => dismissStudyGuide(guide.id))}>撤回建议</button
                >
              </div>
              <p>{guide.observation}</p>
              <p>{guide.next_step}</p>
              <small class="muted"
                >任务 #{guide.run_id} · 最长保留 7 天或 24 次作答，学习偏好优先</small
              >
            </div>
          {/if}
        {:else}
          <h2>先选一本词本</h2>
          <p class="note">可以从内置入门词开始，也可以导入自己的 Excel 词表。</p>
          <button class="ghost-button" onclick={() => open('words')}>选择词本</button>
        {/if}
      </section>
      <section>
        <div class="study-head">
          <h2>交给洛琪希整理</h2>
          <button class="text-action" onclick={() => open('changes')}>查看整理记录</button>
        </div>
        <label class="task-input"
          >整理要求（选填）
          <textarea
            rows="2"
            maxlength="1000"
            placeholder="比如，为去车站买票准备 5 个生词，每个配一句例句。"
            bind:value={instruction}
          ></textarea>
        </label>
        <div class="study-actions">
          <button
            class="ghost-button"
            disabled={!ready || busy || !inTauri() || task?.status === 'running'}
            onclick={organize}
          >
            <RefreshCw size={14} />后台整理
          </button>
          {#if !inTauri()}<span class="note">请在桌面应用中试用整理和出题</span>
          {:else if !ready}<span class="note">启用学习并保存设置后可用</span>{/if}
        </div>
        {#if task}
          <p role="status" class="task-state">
            <strong
              >#{task.id} · {task.status === 'running'
                ? '进行中'
                : task.status === 'done'
                  ? '已完成'
                  : task.status === 'cancelled'
                    ? '已取消'
                    : '未完成'}</strong
            >
            {task.summary || '正在排队'}
          </p>
        {/if}
        <p class="note">
          整理内容会发送给当前模型。修改会留记录，移除的词可以找回。在「历史会话 →
          后台任务」可查看或取消任务。
        </p>
      </section>
    {/if}
    {#if visited.words}<div hidden={tab !== 'words'}>
        <StudyNotebook {home} {busy} {run} />
      </div>{/if}
    {#if visited.preferences}<div hidden={tab !== 'preferences'}>
        <StudyPreferences profile={home.profile} {busy} {run} />
      </div>{/if}
    {#if visited.changes}<div hidden={tab !== 'changes'}>
        <StudyChanges {home} {busy} {run} />
      </div>{/if}
    {#if tab === 'schedule'}<StudySchedule bind:settings />{/if}
    {#if error || notice}
      <div class="study-status">
        {#if error}<p class="error" role="alert">{error}</p>
        {:else}<p class="success" role="status"><Check size={14} />{notice}</p>{/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .study-switch {
    padding: 16px 0 12px;
  }
  .study-tabs {
    display: flex;
    gap: 3px;
    flex-wrap: wrap;
    background: #eae3d8;
    padding: 3px;
    border-radius: 9px;
  }
  .study-tabs button {
    border: 0;
    color: var(--muted);
    background: transparent;
    border-radius: 6px;
    flex: 1 0 auto;
    min-height: 32px;
    padding: 6px 9px;
    font-size: 13px;
  }
  .study-tabs .chosen {
    color: var(--accent);
    font-weight: 650;
    background: var(--field);
    box-shadow: 0 1px 3px #603d1917;
  }
  .study-tabs button:hover {
    color: var(--accent);
  }
  .today-stats {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin: 17px 0;
  }
  dt {
    font-size: 12px;
    color: var(--muted);
  }
  dd {
    font-size: 25px;
    font-weight: 600;
    line-height: 1.5;
    font-variant-numeric: tabular-nums;
    margin: 0;
  }
  dd small {
    font-size: 15px;
    color: var(--muted);
    font-weight: 400;
  }
  .plan-text {
    margin: 12px 0 4px;
    font-size: 13px;
  }
  .next-words {
    margin: 6px 0 12px;
    color: var(--accent);
    line-height: 1.8;
  }
  .task-state {
    padding: 9px 0 0;
    margin-bottom: 0;
    font-size: 13px;
    line-height: 1.6;
  }
  .task-state strong {
    margin-right: 4px;
  }
  .study-status {
    position: sticky;
    z-index: 2;
    bottom: 67px;
  }
  .study-status p {
    display: flex;
    gap: 6px;
    align-items: center;
    margin: 0 0 8px;
    box-shadow: 0 1px 5px #603d1917;
  }
</style>
