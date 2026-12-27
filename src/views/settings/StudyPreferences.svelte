<script lang="ts">
  import { applyStudyChange } from '../../lib/api';
  import {
    preferences,
    preferenceChange,
    mergePreferences,
    paceLabels,
    focusLabels,
    type StudyAction,
  } from '../../lib/learning';
  import type { LearningProfile, Preferences } from '../../lib/types';
  let { profile, busy, run }: { profile: LearningProfile; busy: boolean; run: StudyAction } =
    $props();
  let base = $state<LearningProfile>();
  let draft = $state<Preferences>();
  const dirty = $derived(
    !!base && !!draft && JSON.stringify(preferences(base)) !== JSON.stringify(draft),
  );
  const conflict = $derived(base && base.revision !== profile.revision && dirty);

  function load(keep = false) {
    draft = keep && base && draft ? mergePreferences(base, draft, profile) : preferences(profile);
    base = profile;
  }
  $effect(() => {
    if (!base || (!dirty && base.revision !== profile.revision)) load();
  });
  async function save() {
    if (!draft || !base || conflict || !dirty) return;
    const value = $state.snapshot(draft);
    const revision = base.revision;
    if (await run(() => applyStudyChange('', preferenceChange(value), revision))) load();
  }
</script>

{#if draft}
  <section>
    <div class="study-head">
      <h2>洛琪希记住的偏好</h2>
      <span class="muted">{dirty ? '有未保存的修改' : '聊天和整理任务可以更新'}</span>
    </div>
    <div class="interval-grid">
      <label
        >练习重点<select bind:value={draft.focus}>
          {#each Object.entries(focusLabels) as [key, label]}<option value={key}>{label}</option
            >{/each}
        </select></label
      >
      <label
        >复习节奏<select bind:value={draft.pace}>
          {#each Object.entries(paceLabels) as [key, label]}<option value={key}>{label}</option
            >{/each}
        </select></label
      >
      <label
        >每日新词上限<input
          type="number"
          min="0"
          max="30"
          step="1"
          bind:value={draft.daily_new}
        /></label
      >
    </div>
    <p class="note">
      设置为 0
      时，计划复习只练学过的词。节奏会在「复习设置」的时间范围内调整，已关闭的题型不会被重新开启。
    </p>
    <label
      >感兴趣的场景<input
        maxlength="120"
        bind:value={draft.interests}
        placeholder="旅行、点餐、在车站问路…"
      /></label
    >
    <label
      >希望怎么教<input
        maxlength="320"
        bind:value={draft.notes}
        placeholder="例如，先给简单例句，再解释助词。"
      /></label
    >
    <button
      class="option"
      class:on={draft.auto_organize}
      aria-pressed={draft.auto_organize}
      disabled={busy}
      onclick={() => {
        if (draft) draft.auto_organize = !draft.auto_organize;
      }}
    >
      <span
        ><strong>自动整理日语学习内容</strong><small
          >根据学习交流和答题情况，后台补充、修订或移除词条，整理学习偏好。</small
        ></span
      >
    </button>
    <p class="note">
      启用学习模式后，每 3 次日语交流或 5 次答题可触发一次，间隔至少 10
      分钟。整理会把相关片段、学习偏好、词本节选和作答情况发给当前模型。关闭后仍可手动交办。
    </p>
    {#if conflict}
      <div class="notice" role="alert">
        <strong>后台更新了偏好，你的草稿已保留。</strong>
        <p>
          {focusLabels[profile.focus]} · {paceLabels[profile.pace]} · 每天 {profile.daily_new} 个新词
          · 自动整理{profile.auto_organize ? '开' : '关'}
        </p>
        <p>{profile.interests} {profile.notes}</p>
        <div class="study-actions">
          <button class="ghost-button" onclick={() => load()}>使用最新偏好</button>
          <button class="ghost-button" onclick={() => load(true)}>保留草稿继续修改</button>
        </div>
      </div>
    {:else}
      <div class="study-actions">
        <button class="test-button" disabled={!dirty || busy} onclick={save}>保存学习偏好</button>
        {#if dirty}<button class="text-action" disabled={busy} onclick={() => load()}
            >撤销修改</button
          >{/if}
      </div>
    {/if}
  </section>
{/if}
