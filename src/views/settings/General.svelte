<script lang="ts">
  import { onMount } from 'svelte';
  import {
    getHardwareStats,
    getNowPlaying,
    getTaskbarApps,
    getMood,
    setPetHead,
  } from '../../lib/api';
  import { subscriptionScope, latestRead } from '../../lib/events';
  import { formatDue, errorText } from '../../lib/format';
  import { displaySetting, displayValue } from '../../lib/settings';
  import { petImage } from '../../lib/petLayout';
  import { attachHead, barePortrait, loadHeads, standingHead } from '../../lib/petHead';
  import type { AppSettings, Mood, PetHead } from '../../lib/types';
  import HeadPicker from '../HeadPicker.svelte';

  let {
    settings = $bindable(),
    error = $bindable(),
    bubbleDisplaySeconds = $bindable(),
    persist,
  }: {
    settings: AppSettings;
    error: string;
    bubbleDisplaySeconds: number;
    persist: () => Promise<boolean>;
  } = $props();
  let petImageSize = $state(displaySetting('petImageSize'));
  let mood = $state<Mood | null>(null);
  let moodError = $state('');
  let changingHead = $state(false);
  let portrait: HTMLCanvasElement;
  async function chooseHead(value: PetHead) {
    if (changingHead) return;
    changingHead = true;
    try {
      settings.pet_head = await setPetHead(value);
    } catch (e) {
      error = errorText(e);
    } finally {
      changingHead = false;
    }
  }
  $effect(() => {
    const image = new Image();
    image.src = petImage(settings.pet_outfit, mood?.emotion ?? 'calm');
    const head = settings.pet_head;
    let cancelled = false;
    void Promise.all([image.decode(), head === 'hat' ? undefined : loadHeads()])
      .then(() => {
        if (cancelled) return;
        const ctx = portrait.getContext('2d')!;
        const { width, height } = portrait;
        ctx.clearRect(0, 0, width, height);
        ctx.imageSmoothingQuality = 'high';
        ctx.drawImage(head === 'hat' ? image : barePortrait(image), 0, 0, width, height);
        if (head === 'cat') attachHead(ctx, head, standingHead(width, height, 0));
      })
      .catch(() => {
        if (!cancelled) moodError = '立绘预览加载失败';
      });
    return () => {
      cancelled = true;
    };
  });
  const refresh = latestRead(
    getMood,
    (data) => {
      mood = data;
      moodError = '';
    },
    (e) => (moodError = errorText(e)),
  );
  onMount(() => {
    const events = subscriptionScope((e) => (moodError = errorText(e)));
    events.on('mood-changed', (data) => (mood = data));
    events.on('study-enabled-changed', refresh);
    void refresh();
    const timer = window.setInterval(() => {
      if (document.hasFocus()) void refresh();
    }, 60000);
    return () => {
      events.close();
      clearInterval(timer);
    };
  });
  function updatePetImageSize(value: number) {
    petImageSize = displayValue('petImageSize', value);
    localStorage.setItem('petImageSize', String(petImageSize));
  }
  let systemPreview = $state('');
  let systemPreviewBusy = $state(false);
  async function previewSystemPerception() {
    systemPreviewBusy = true;
    error = '';
    try {
      systemPreview = '';
      if (!(await persist())) return;
      const parts: string[] = [];
      if (settings.system_status_enabled) {
        const stats = await getHardwareStats();
        let line = `硬件：CPU ${stats.cpu_usage_percent.toFixed(0)}%，内存 ${((stats.memory_used_mb / Math.max(1, stats.memory_total_mb)) * 100).toFixed(0)}%（${stats.memory_used_mb} / ${stats.memory_total_mb} MB）`;
        if (stats.gpu_name)
          line += `。显卡 ${stats.gpu_name} ${stats.gpu_usage_percent?.toFixed(0) ?? '-'}%${stats.gpu_temperature_celsius != null ? `，${stats.gpu_temperature_celsius.toFixed(0)}℃` : ''}`;
        parts.push(line);
      }
      if (settings.taskbar_apps_enabled) {
        const apps = await getTaskbarApps();
        parts.push(
          apps.length
            ? `任务栏应用：${apps.map((a) => `${a.title}（${a.process_name}）`).join('、')}`
            : '任务栏应用：未枚举到窗口',
        );
        const foreground = apps.find((a) => a.foreground);
        if (foreground) parts.push(`当前前台：${foreground.title}（${foreground.process_name}）`);
      }
      if (settings.now_playing_enabled) {
        const now = await getNowPlaying();
        parts.push(
          now
            ? `正在播放：${now.title} - ${now.artist}（${now.source_app}，${now.playing ? '播放中' : '已暂停'}）`
            : '当前播放：未检测到媒体会话',
        );
      }
      systemPreview = parts.join('\n') || '请先开启上方至少一项感知开关';
    } catch (e) {
      error = errorText(e);
    } finally {
      systemPreviewBusy = false;
    }
  }
</script>

<svelte:window onfocus={refresh} />
<section>
  <div class="mood">
    <canvas bind:this={portrait} aria-hidden="true" width="214" height="294"></canvas>
    <div>
      <h2>洛琪希{mood ? ' · ' + mood.label : ''}</h2>
      <p class="note">{moodError || mood?.description || '正在读取心情…'}</p>
      {#if mood?.quiet_until}<p class="note">
          主动搭话暂停到 {formatDue(mood.quiet_until)}，再次聊天即可恢复。
        </p>{/if}
    </div>
  </div>
  <p class="head-label">桌宠头型（即时生效）</p>
  <HeadPicker current={settings.pet_head} select={chooseHead} disabled={changingHead} />
  {#if settings.pet_head === 'cat'}
    <p class="note">双耳会一起轻摆。单击洛琪希时向外张，开始回复时向内收。</p>
  {/if}
  <label>如何称呼你<input bind:value={settings.user_name} /></label>
  <label
    >角色图片大小（即时生效） <span class="range-value">{petImageSize}%</span><input
      class="size-slider"
      type="range"
      min="60"
      max="150"
      step="1"
      value={petImageSize}
      oninput={(event) => updatePetImageSize(Number(event.currentTarget.value))}
    /></label
  >
  <label
    >对话气泡显示时间（秒）<input
      type="number"
      min="1"
      max="600"
      bind:value={bubbleDisplaySeconds}
    /></label
  >
  <p class="note">回复显示超过该时间后自动隐藏，默认 30 秒。气泡右上角也可以手动关闭。</p>
  <button
    class="option"
    class:on={settings.pet_show_on_fullscreen}
    aria-pressed={settings.pet_show_on_fullscreen}
    onclick={() => (settings.pet_show_on_fullscreen = !settings.pet_show_on_fullscreen)}
  >
    <span
      ><strong>在全屏应用上显示桌宠</strong><small
        >{settings.pet_show_on_fullscreen
          ? '全屏游戏 / 视频时桌宠仍保持显示'
          : '桌宠所在屏幕出现全屏应用时自动隐藏，退出全屏后恢复'}</small
      ></span
    >
  </button>
</section>
<section>
  <h2>主动陪伴</h2>
  <button
    class="option"
    class:on={settings.proactive_enabled}
    aria-pressed={settings.proactive_enabled}
    onclick={() => (settings.proactive_enabled = !settings.proactive_enabled)}
  >
    <span
      ><strong>主动消息</strong><small
        >{settings.proactive_enabled
          ? '在设定间隔内尝试搭话，话题重复或没有回应时会少说一些'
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
        bind:value={settings.proactive_min_minutes}
        disabled={!settings.proactive_enabled}
      /></label
    >
    <label
      >最长间隔（分钟）<input
        type="number"
        min="1"
        max="10080"
        bind:value={settings.proactive_max_minutes}
        disabled={!settings.proactive_enabled}
      /></label
    >
    <label
      >每日上限<input
        type="number"
        min="1"
        max="100"
        bind:value={settings.proactive_daily_limit}
        disabled={!settings.proactive_enabled}
      /></label
    >
  </div>
  <p class="note">
    搭话会参考最近聊天和心情，不会拿打开的应用找话题。说“晚安”或“别打扰我”可以暂停搭话，不影响待办提醒。
  </p>
</section>
<section>
  <h2>对话模型</h2>
  <div class="model-summary">
    <strong>{settings.api_model || '未配置'}</strong><small>{settings.api_base_url}</small><span
      class:ready={settings.api_key_configured}
      >{settings.api_key_configured ? '已从 .env 读取 API Key' : '.env 缺少 API Key'}</span
    >
  </div>
  <p class="note">
    普通聊天直接回复，需要时才查记忆、使用工具或安排后台任务。修改 .env 后请重启桌宠。
  </p>
</section>
<section>
  <h2>联网搜索</h2>
  <label
    >搜索服务商
    <select bind:value={settings.search_provider}>
      <option value="">关闭</option>
      <option value="bocha">博查</option>
      <option value="tavily">Tavily</option>
    </select>
  </label>
  {#if settings.search_provider}
    <label
      >搜索 API Key<input
        type="password"
        bind:value={settings.search_api_key}
        autocomplete="new-password"
        placeholder={settings.search_api_configured ? '留空则保持现有配置' : '请输入 API Key'}
      /></label
    >
    <label
      >自定义接口地址（可选）<input
        bind:value={settings.search_base_url}
        placeholder={settings.search_provider === 'bocha'
          ? 'https://api.bochaai.com/v1/web-search'
          : 'https://api.tavily.com/search'}
      /></label
    >
  {/if}
  <p class="note">
    查询天气、新闻等信息时，洛琪希可以在后台搜索，查到后另行回复。密钥以明文保存在本机，更换服务商、修改接口或重新启用时请重新填写。
  </p>
</section>
<section>
  <h2>后台代理</h2>
  <label
    >最大工具调用轮数<input
      type="number"
      min="1"
      max="100"
      bind:value={settings.agent_max_tool_rounds}
    /></label
  >
  <p class="note">
    后台代理执行联网搜索、MCP 等委派任务时，最多进行多少轮工具调用。轮数用尽后会结束任务。
  </p>
</section>

<section>
  <h2>系统感知</h2>
  <button
    class="option"
    class:on={settings.system_status_enabled}
    aria-pressed={settings.system_status_enabled}
    onclick={() => (settings.system_status_enabled = !settings.system_status_enabled)}
  >
    <span
      ><strong>硬件状态</strong><small
        >{settings.system_status_enabled ? '允许洛琪希查看 CPU、内存与显卡占用' : '已关闭'}</small
      ></span
    >
  </button>
  <button
    class="option"
    class:on={settings.taskbar_apps_enabled}
    aria-pressed={settings.taskbar_apps_enabled}
    onclick={() => (settings.taskbar_apps_enabled = !settings.taskbar_apps_enabled)}
  >
    <span
      ><strong>任务栏应用</strong><small
        >{settings.taskbar_apps_enabled
          ? '允许洛琪希查看任务栏正在运行的应用和当前前台窗口'
          : '已关闭'}</small
      ></span
    >
  </button>
  <button
    class="option"
    class:on={settings.now_playing_enabled}
    aria-pressed={settings.now_playing_enabled}
    onclick={() => (settings.now_playing_enabled = !settings.now_playing_enabled)}
  >
    <span
      ><strong>当前播放</strong><small
        >{settings.now_playing_enabled
          ? '允许洛琪希查看系统正在播放的音乐（QQ音乐需在客户端设置中开启 SMTC）'
          : '已关闭'}</small
      ></span
    >
  </button>
  {#if settings.system_status_enabled || settings.taskbar_apps_enabled || settings.now_playing_enabled}
    <button
      type="button"
      class="test-button"
      onclick={previewSystemPerception}
      disabled={systemPreviewBusy}>{systemPreviewBusy ? '正在读取…' : '保存设置并预览'}</button
    >
    {#if systemPreview}<p class="note system-preview">{systemPreview}</p>{/if}
  {/if}
  <p class="note">
    默认全部关闭。仅在你询问相关情况时读取，结果会交给当前对话模型生成答复。预览只在本机显示。
  </p>
</section>

<section>
  <h2>启动</h2>
  <button
    class="option"
    class:on={settings.autostart_enabled}
    aria-pressed={settings.autostart_enabled}
    onclick={() => (settings.autostart_enabled = !settings.autostart_enabled)}
  >
    <span
      ><strong>开机自启</strong><small
        >{settings.autostart_enabled
          ? '登录 Windows 后自动启动 RoxyDesktopPet'
          : '已关闭（默认）'}</small
      ></span
    >
  </button>
  <p class="note">保存后写入或移除当前用户的 Windows 启动项。仅影响当前系统用户。</p>
</section>

<style>
  .mood {
    display: flex;
    align-items: center;
    gap: 13px;
    margin-bottom: 16px;
  }
  .mood h2 {
    margin: 0;
    font-size: 17px;
  }
  .mood p {
    margin-top: 4px;
  }
  .mood canvas {
    object-fit: contain;
    width: 68px;
    height: 76px;
    flex-shrink: 0;
  }
  .head-label {
    margin: 0 0 6px;
    color: #51463c;
    font-size: 13px;
  }
  .system-preview {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .range-value {
    justify-self: end;
    margin-top: -20px;
    color: #9b6047;
    font-variant-numeric: tabular-nums;
  }
  input.size-slider {
    padding: 0;
    accent-color: #9b6047;
    cursor: pointer;
  }
</style>
