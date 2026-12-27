<script lang="ts">
  import { onMount } from 'svelte';
  import { Mic, MicOff } from 'lucide-svelte';
  import {
    getVoiceRuntime,
    listMicrophoneDevices,
    testVoiceOutput,
    beginShortcutCapture,
    cancelShortcutCapture,
    startVoiceListening,
    stopVoiceListening,
  } from '../../lib/api';
  import { subscriptionScope, latestRead } from '../../lib/events';
  import { errorText } from '../../lib/format';
  import { parseShortcut } from '../../lib/settings';
  import type { AppSettings, PetEmotion, VoiceRuntime, VoiceStatus } from '../../lib/types';

  let {
    settings = $bindable(),
    error = $bindable(),
    persist,
  }: { settings: AppSettings; error: string; persist: () => Promise<boolean> } = $props();
  let runtime = $state<VoiceRuntime | null>(null);
  let voice = $state<VoiceStatus>({ state: 'disabled' });
  let microphones = $state<string[]>([]);
  let testingVoice = $state(false);
  let testEmotion = $state<PetEmotion>('calm');
  const voiceLabels = {
    calm: '平静',
    happy: '欣慰',
    shy: '害羞',
    affectionate: '撒娇',
    sad: '委屈',
    angry: '责备',
    battle: '战斗',
    self_deprecating: '自嘲',
  } satisfies Record<PetEmotion, string>;

  let capturingShortcut = $state(false);
  let preview = $state('');
  let committedAt = 0;
  const pushToTalkLabel = $derived(
    capturingShortcut ? preview : parseShortcut(settings.push_to_talk_shortcut).label,
  );
  const fail = (e: unknown) => (error = errorText(e));
  const refreshMicrophones = latestRead(
    listMicrophoneDevices,
    (list) => (microphones = list),
    fail,
  );
  const outputLabels: Record<NonNullable<VoiceRuntime['output']>['status'], string> = {
    not_configured: '未安装扩展',
    not_started: '未启动',
    checking: '检查显存',
    available: '已就绪',
    starting: '启动中',
    paused_vram: '显存保护',
    paused_fullscreen: '全屏暂停',
    idle: '已休眠',
    unsupported_gpu: '不支持',
    error: '启动失败',
  };
  const output = $derived(runtime?.output);
  const memory = $derived(output?.memory);
  const paused = $derived(
    (output?.status === 'paused_vram' && settings.voice_vram_guard) ||
      (output?.status === 'paused_fullscreen' && settings.voice_pause_fullscreen),
  );
  const gib = (mib: number) => Number((mib / 1024).toFixed(2));
  const refresh = latestRead(
    () => getVoiceRuntime(settings.voice_output_mode === 'gpt_sovits'),
    (value) => {
      if (voice.state === 'disabled' || voice.state === 'listening')
        voice = { state: value.listening ? 'listening' : 'disabled' };
      runtime = value;
    },
    fail,
  );

  function cancel() {
    if (capturingShortcut) {
      capturingShortcut = false;
      void cancelShortcutCapture().catch(fail);
    }
  }

  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('voice-status', (v) => (voice = v));
    events.on('shortcut-capture-preview', (binding) => {
      if (capturingShortcut) preview = binding.label;
    });
    events.on('shortcut-captured', (binding) => {
      if (!capturingShortcut) return;
      settings.push_to_talk_shortcut = JSON.stringify(binding);
      capturingShortcut = false;
      committedAt = Date.now();
    });
    void refreshMicrophones();
    const timer = window.setInterval(() => {
      if (document.hasFocus() && settings.voice_output_mode === 'gpt_sovits') void refresh();
    }, 4000);
    return () => {
      cancel();
      events.close();
      window.clearInterval(timer);
    };
  });
  $effect(() => {
    void refresh();
  });
  $effect(() => {
    if (settings.voice_input_mode !== 'push_to_talk') cancel();
  });

  async function toggleShortcutCapture() {
    if (capturingShortcut) {
      cancel();
      return;
    }
    if (Date.now() - committedAt < 300) return;
    error = '';
    capturingShortcut = true;
    preview = '请按下新的键或鼠标键…';
    try {
      await beginShortcutCapture();
    } catch (e) {
      capturingShortcut = false;
      fail(e);
    }
  }
  async function toggleVoice() {
    error = '';
    try {
      if (voice.state === 'disabled' || voice.state === 'error') {
        if (await persist()) await startVoiceListening();
      } else await stopVoiceListening();
    } catch (e) {
      fail(e);
    }
  }
  async function testVoice() {
    testingVoice = true;
    error = '';
    try {
      if (await persist()) await testVoiceOutput(testEmotion);
    } catch (e) {
      fail(e);
    } finally {
      testingVoice = false;
      void refresh();
    }
  }
</script>

<svelte:window onblur={cancel} onfocus={refresh} />
<section>
  <h2>语音与麦克风</h2>
  <div class="voice-settings">
    <div class="model-summary engine">
      <strong>语音输出</strong><small>洛琪希 · 日语朗读</small>
      <span role="status" class:ready={output?.status === 'available'} class:paused>
        {settings.voice_output_mode !== 'gpt_sovits' ? '关闭' : output ? outputLabels[output.status] : '检测中'}
      </span>
    </div>
    <div class="voice-modes">
      <label
        ><input
          type="radio"
          bind:group={settings.voice_output_mode}
          value="disabled"
        />不启用语音</label
      >
      <label
        ><input
          type="radio"
          bind:group={settings.voice_output_mode}
          value="gpt_sovits"
        />GPT-SoVITS</label
      >
    </div>
    {#if settings.voice_output_mode === 'gpt_sovits'}
      <p class="note">v2ProPlus · {output?.gpu ?? '仅支持 NVIDIA GPU'}</p>
      {#if output?.status !== 'available'}
        <p class="note">{output?.detail ?? '正在检测显卡与语音扩展…'}</p>
      {/if}
      {#if output?.external}
        <p class="note">正在使用外部语音服务。暂停时只停止朗读，外部进程仍会占用显存。</p>
      {/if}
      <div class="voice-preview">
        <label for="voice-emotion">试听语气</label>
        <select id="voice-emotion" bind:value={testEmotion} disabled={testingVoice}>
          {#each Object.entries(voiceLabels) as [key, label]}
            <option value={key}>{label}</option>
          {/each}
        </select>
        <button type="button" class="test-button" onclick={testVoice} disabled={testingVoice || paused}>
          {paused ? '已暂停' : testingVoice ? '正在试听…' : '保存并试听'}
        </button>
      </div>
      <p class="note">用同一句日语试听。聊天时会根据回复自动切换语气。</p>
      <div class="resource-options">
        <strong>语音资源管理</strong>
        <label class="choice">
          <input type="checkbox" bind:checked={settings.voice_vram_guard} />
          显存紧张时自动释放语音模型
        </label>
        {#if settings.voice_vram_guard}
          {#if memory}
            <div class="memory" class:low={memory.free_mib <= memory.pause_mib}>
              <div class="memory-row">
                <span>可用显存</span>
                <strong>{gib(memory.free_mib)} / {gib(memory.total_mib)} GiB</strong>
              </div>
              <div class="track" aria-hidden="true">
                <div style:width={100 * memory.free_mib / memory.total_mib + '%'}></div>
                <i style:left={100 * memory.pause_mib / memory.total_mib + '%'}></i>
                <i style:left={100 * memory.resume_mib / memory.total_mib + '%'}></i>
              </div>
              <p class="note">低至 {gib(memory.pause_mib)} GiB 时暂停，回升至
                {gib(memory.resume_mib)} GiB 并稳定 20 秒后重新加载。</p>
            </div>
          {:else if output?.status === 'idle'}
            <p class="note">休眠期间不监测显存，唤醒时重新检查。</p>
          {:else if output?.monitor_unavailable}
            <p class="note">暂时读不到显存，正在自动重试。显存保护期间会等到读数恢复。</p>
          {:else}
            <p class="note">只读取显卡容量和余量。显存恢复后自动加载，期间仍可文字聊天。</p>
          {/if}
        {/if}
        <label class="choice">
          <input type="checkbox" bind:checked={settings.voice_pause_fullscreen} />
          桌宠所在屏幕有全屏应用时也暂停
        </label>
        <label class="idle-time">
          空闲后卸载模型
          <input type="number" min="0" max="1440" step="1" bind:value={settings.voice_idle_minutes} />
          分钟
        </label>
        <p class="note">填 0 关闭空闲卸载。休眠后首次朗读需等待模型加载，可能要几十秒。</p>
      </div>
    {/if}
  </div>
  <div class="asr-settings">
    <div class="model-summary">
      <strong>讯飞流式语音识别</strong><span class:ready={settings.asr_configured}
        >{settings.asr_configured ? '凭据已配置' : '尚未配置完整凭据'}</span
      >
    </div>
    <label>APPID<input bind:value={settings.asr_app_id} autocomplete="off" /></label>
    <label
      >APIKey<input
        type="password"
        bind:value={settings.asr_api_key}
        autocomplete="new-password"
        placeholder={settings.asr_configured ? '留空则保持现有配置' : '请输入 APIKey'}
      /></label
    >
    <label
      >APISecret<input
        type="password"
        bind:value={settings.asr_api_secret}
        autocomplete="new-password"
        placeholder={settings.asr_configured ? '留空则保持现有配置' : '请输入 APISecret'}
      /></label
    >
    <p class="note">
      凭据以明文保存在本机。留空保留原值，尚未设置时读取 .env。Key 和 Secret 不会回显。
    </p>
  </div>
  <label
    >麦克风设备
    <span class="device-row"
      ><select
        bind:value={settings.microphone_device_name}
        disabled={voice.state !== 'disabled' && voice.state !== 'error'}
        ><option value={null}>系统默认（跟随系统设置）</option>{#each microphones as device}<option
            value={device}>{device}</option
          >{/each}</select
      ><button
        type="button"
        onclick={refreshMicrophones}
        disabled={voice.state !== 'disabled' && voice.state !== 'error'}>刷新</button
      ></span
    >
  </label>
  <div class="voice-settings">
    <div class="model-summary"><strong>语音输入方式</strong></div>
    <div class="voice-modes">
      <label
        ><input type="radio" bind:group={settings.voice_input_mode} value="disabled" />关闭</label
      >
      <label
        ><input
          type="radio"
          bind:group={settings.voice_input_mode}
          value="continuous"
        />持续监听</label
      >
      <label
        ><input
          type="radio"
          bind:group={settings.voice_input_mode}
          value="push_to_talk"
        />按住说话</label
      >
    </div>
    {#if settings.voice_input_mode === 'push_to_talk'}
      <label
        >全局按键<button
          type="button"
          class:capturing={capturingShortcut}
          class="shortcut-capture"
          onclick={toggleShortcutCapture}>{pushToTalkLabel}</button
        ></label
      >
      <p class="note">离开窗口会取消录制。保存后新快捷键生效。</p>
    {:else if settings.voice_input_mode === 'continuous'}
      <button
        class="option"
        class:on={voice.state !== 'disabled' && voice.state !== 'error'}
        onclick={toggleVoice}
      >
        {#if voice.state === 'disabled' || voice.state === 'error'}<MicOff size={18} />{:else}<Mic
            size={18}
          />{/if}
        <span
          ><strong>持续语音监听</strong><small
            >{voice.state === 'speaking'
              ? '检测到语音'
              : voice.state === 'recognizing'
                ? '正在调用讯飞识别…'
                : voice.state === 'thinking'
                  ? `识别结果：${voice.detail ?? ''}`
                  : voice.state === 'listening'
                    ? `正在监听${voice.detail ? `：${voice.detail}` : ''}`
                    : voice.detail || '已关闭'}</small
          ></span
        >
      </button>
    {/if}
  </div>
</section>

<style>
  .engine {
    margin-bottom: 0;
  }
  .engine .paused {
    color: #924520;
  }
  .resource-options {
    display: grid;
    gap: 8px;
    border-top: 1px solid var(--border);
    padding-top: 12px;
  }
  .resource-options label,
  .memory-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .choice {
    cursor: pointer;
  }
  .idle-time input {
    width: 78px;
    margin-left: auto;
  }
  .memory {
    padding-left: 24px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .memory-row {
    justify-content: space-between;
  }
  .track {
    position: relative;
    background: #e6dbce;
    height: 6px;
    border-radius: 3px;
    margin: 8px 0;
    overflow: hidden;
  }
  .track div {
    height: 100%;
    background: #568069;
  }
  .low .track div {
    background: #ad5530;
  }
  .track i {
    position: absolute;
    inset-block: 0;
    width: 2px;
    background: var(--field);
  }
  .voice-settings .note {
    margin: 0;
  }
  .voice-preview {
    display: grid;
    grid-template-columns: auto minmax(72px, 1fr) auto;
    align-items: center;
    gap: 9px;
  }
  .device-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 7px;
  }
  .device-row select {
    min-width: 0;
    border: 1px solid #d3c6b8;
    border-radius: 9px;
    padding: 9px 10px;
    color: #39332d;
    background: #fffaf3;
  }
  .device-row button {
    border: 1px solid #d3c6b8;
    border-radius: 9px;
    padding: 0 12px;
    color: #5e554d;
    background: #fffaf3;
  }
  .device-row :disabled {
    cursor: default;
    opacity: 0.55;
  }
  .voice-settings + .asr-settings {
    margin-top: 12px;
  }
  .asr-settings label,
  .voice-settings label {
    margin: 2px 0;
  }
  .asr-settings,
  .voice-settings {
    display: grid;
    gap: 10px;
    padding: 12px;
    border: 1px solid #e1d5c8;
    border-radius: 12px;
    background: rgba(255, 250, 243, 0.55);
  }
  .shortcut-capture {
    width: 100%;
    border: 1px solid #d3c6b8;
    border-radius: 9px;
    padding: 10px;
    color: #513f34;
    background: #fffaf3;
    text-align: left;
  }
  .shortcut-capture.capturing {
    border-color: #a05f43;
    background: #f5e5d7;
    color: #8d482f;
  }
  .test-button {
    justify-self: start;
    border: 0;
    border-radius: 9px;
    padding: 8px 13px;
    color: white;
    background: #8d563f;
  }
  .test-button:disabled {
    opacity: 0.6;
    cursor: default;
  }
</style>
