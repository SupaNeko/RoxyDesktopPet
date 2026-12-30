import type { AppSettings, CapturedBinding } from './types';

// 与 Rust AppSettings::default 对应。每次创建独立对象，避免窗口或测试之间共享可变状态。
export function createSettings(): AppSettings {
  return {
    pet_name: '洛琪希',
    persona: '',
    user_name: '你',
    api_base_url: '',
    api_model: '',
    api_key_configured: false,
    voice_output_enabled: false,
    voice_output_mode: 'disabled',
    voice_vram_guard: true,
    voice_pause_fullscreen: false,
    voice_idle_minutes: 0,
    microphone_device_name: null,
    asr_app_id: '',
    asr_api_key: '',
    asr_api_secret: '',
    asr_configured: false,
    proactive_enabled: false,
    proactive_min_minutes: 45,
    proactive_max_minutes: 120,
    proactive_daily_limit: 6,
    memory_observer_enabled: true,
    memory_observer_interval: 30,
    tool_hook_enabled: false,
    tool_hook_mode: 'fixed',
    tool_hook_port: 34125,
    tool_hook_tool_texts: {},
    tool_hook_include_last_message: true,
    tool_hook_min_interval_minutes: 10,
    tool_hook_daily_limit: 20,
    tool_hook_debounce_seconds: 0,
    tool_hook_voice_enabled: true,
    system_status_enabled: false,
    taskbar_apps_enabled: false,
    now_playing_enabled: false,
    voice_input_mode: 'disabled',
    push_to_talk_shortcut: '',
    pet_show_on_fullscreen: true,
    pet_outfit: 'default',
    pet_head: 'hat',
    pet_auto_move: true,
    search_provider: '',
    search_api_key: '',
    search_base_url: '',
    search_api_configured: false,
    agent_max_tool_rounds: 30,
    autostart_enabled: false,
    study_enabled: false,
    study_isolated: true,
    study_review_enabled: true,
    study_review_min_minutes: 30,
    study_review_max_minutes: 90,
    study_review_daily_limit: 8,
    study_quiz_types: 'meaning,spelling,reading',
    study_continuous_enabled: false,
    study_quiz_ttl_seconds: 60,
  };
}

export function parseShortcut(value: string): CapturedBinding {
  try {
    const binding: unknown = JSON.parse(value);
    if (
      binding &&
      typeof binding === 'object' &&
      'tokens' in binding &&
      'label' in binding &&
      Array.isArray(binding.tokens) &&
      binding.tokens.length > 0 &&
      binding.tokens.every((token: unknown) => typeof token === 'string' && token.length > 0) &&
      typeof binding.label === 'string' &&
      binding.label.trim()
    ) {
      return { tokens: binding.tokens, label: binding.label };
    }
  } catch {
    // 兼容没有保存过快捷键的旧配置。
  }
  return { tokens: ['VK:119'], label: 'F8' };
}

const ranges = { petImageSize: [60, 150, 100], bubbleDisplaySeconds: [1, 600, 30] } as const;

export function displayValue(key: keyof typeof ranges, raw: unknown): number {
  const [min, max, fallback] = ranges[key];
  if (raw == null || raw === '') return fallback;
  const value = Number(raw);
  return Number.isFinite(value) ? Math.max(min, Math.min(max, Math.round(value))) : fallback;
}

export function displaySetting(key: keyof typeof ranges): number {
  return displayValue(key, localStorage.getItem(key));
}

export function validateSettings(settings: AppSettings, bubbleSeconds: number) {
  // Svelte 数值框清空后会临时绑定 undefined，及早提示，避免提交残缺的 IPC 请求。
  const defaults = createSettings();
  for (const key of Object.keys(defaults) as (keyof AppSettings)[]) {
    if (typeof defaults[key] === 'number' && !Number.isInteger(settings[key])) {
      throw Error('请将设置中的数值填写为完整的整数');
    }
  }
  if (!Number.isInteger(bubbleSeconds) || bubbleSeconds < 1 || bubbleSeconds > 600)
    throw Error('气泡显示时间应为 1 到 600 秒');
  if (settings.voice_idle_minutes < 0 || settings.voice_idle_minutes > 1440)
    throw Error('语音空闲时间应为 0 到 1440 分钟，填 0 表示保持加载');
  if (settings.proactive_min_minutes > settings.proactive_max_minutes)
    throw Error('主动消息的最短间隔不能大于最长间隔');
  if (settings.study_review_min_minutes > settings.study_review_max_minutes)
    throw Error('复习的最短间隔不能大于最长间隔');
}
