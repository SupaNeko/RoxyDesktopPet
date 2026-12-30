export type PetHead = 'hat' | 'bare' | 'cat';

export interface AppSettings {
  pet_name: string;
  persona: string;
  user_name: string;
  api_base_url: string;
  api_model: string;
  api_key_configured: boolean;
  voice_output_enabled: boolean;
  voice_output_mode: 'disabled' | 'gpt_sovits';
  voice_vram_guard: boolean;
  voice_pause_fullscreen: boolean;
  voice_idle_minutes: number;
  microphone_device_name: string | null;
  asr_app_id: string;
  asr_api_key: string;
  asr_api_secret: string;
  asr_configured: boolean;
  proactive_enabled: boolean;
  proactive_min_minutes: number;
  proactive_max_minutes: number;
  proactive_daily_limit: number;
  memory_observer_enabled: boolean;
  memory_observer_interval: number;
  tool_hook_enabled: boolean;
  tool_hook_mode: 'fixed' | 'ai';
  tool_hook_port: number;
  tool_hook_tool_texts: Record<string, ToolHookToolText>;
  tool_hook_include_last_message: boolean;
  tool_hook_min_interval_minutes: number;
  tool_hook_daily_limit: number;
  tool_hook_debounce_seconds: number;
  tool_hook_voice_enabled: boolean;
  system_status_enabled: boolean;
  taskbar_apps_enabled: boolean;
  now_playing_enabled: boolean;
  voice_input_mode: 'disabled' | 'continuous' | 'push_to_talk';
  push_to_talk_shortcut: string;
  pet_show_on_fullscreen: boolean;
  pet_outfit: string;
  pet_head: PetHead;
  pet_auto_move: boolean;
  search_provider: '' | 'bocha' | 'tavily';
  search_api_key: string;
  search_base_url: string;
  search_api_configured: boolean;
  agent_max_tool_rounds: number;
  autostart_enabled: boolean;
  study_enabled: boolean;
  study_isolated: boolean;
  study_review_enabled: boolean;
  study_review_min_minutes: number;
  study_review_max_minutes: number;
  study_review_daily_limit: number;
  /** 启用的题型，逗号分隔：meaning 给日文单词选中文 / spelling 给中文选日文单词 / reading 给单词选平假名 */
  study_quiz_types: string;
  /** 持续出题模式：答完立即出下一题，与主动巩固复习互斥 */
  study_continuous_enabled: boolean;
  /** 答题气泡显示时间（秒）：超时气泡消失后该题视为放弃 */
  study_quiz_ttl_seconds: number;
}

/** 发给前端的选择题视图：不含 correct_index，答案以后端 quiz_records 为准 */
export interface QuizView {
  quiz_id: string;
  question: string;
  options: string[];
}

export interface Message {
  id: string;
  session: 'main' | 'study';
  role: 'user' | 'assistant' | 'system';
  content: string;
  japanese_text?: string | null;
  emotion?: PetEmotion | null;
  trigger_type: string;
  created_at: number;
  quiz?: QuizView | null;
}

/** 单词组概览（含掌握度统计），mastery 四档计数由后端派生 */
export interface WordGroup {
  id: string;
  name: string;
  file_name: string;
  enabled: boolean;
  word_count: number;
  mastered: number;
  shaky: number;
  forgotten: number;
  unlearned: number;
  file_missing: boolean;
}

export interface WordItem {
  id: number;
  group_id: string;
  revision: number;
  example: string;
  example_zh: string;
  archived_at: number | null;
  next_review_at: number | null;
  last_reviewed_at: number | null;
  origin: 'builtin' | 'local' | 'xlsx';
  customized: boolean;
  mastery_override: Mastery | null;
  word: string;
  kana: string;
  meaning: string;
  /** 后端派生的掌握度键：mastered 已掌握 / shaky 勉强记得 / forgotten 不记得 / unlearned 未学 */
  mastery: Mastery;
  correct_count: number;
  wrong_count: number;
}

/** 作答结果：already 表示之前已答过，expired 表示题目不存在或已失效 */
export interface QuizAnswerResult {
  status: 'ok' | 'already' | 'expired';
  correct_index?: number;
  selected_index?: number;
  is_correct?: boolean;
}

/** 学习历史中的一道题记录（含用户选择与单词本体，供回顾） */
export interface QuizRecord {
  quiz_id: string;
  quiz_type: 'meaning' | 'spelling' | 'reading';
  question: string;
  options: string[];
  correct_index: number;
  selected_index: number | null;
  is_correct: boolean | null;
  word: string;
  kana: string;
  meaning: string;
  source: 'chat' | 'study_review';
  created_at: number;
  answered_at: number | null;
}

export interface StudyHistory {
  messages: Message[];
  quizzes: QuizRecord[];
}

export interface VoiceRuntime {
  listening: boolean;
  output: {
    status:
      | 'not_configured'
      | 'not_started'
      | 'unsupported_gpu'
      | 'checking'
      | 'starting'
      | 'available'
      | 'paused_vram'
      | 'paused_fullscreen'
      | 'idle'
      | 'error';
    detail: string;
    gpu: string | null;
    memory: {
      total_mib: number;
      free_mib: number;
      pause_mib: number;
      resume_mib: number;
    } | null;
    monitor_unavailable: boolean;
    external: boolean;
  } | null;
}

export interface VoiceStatus {
  state: 'disabled' | 'listening' | 'speaking' | 'recognizing' | 'thinking' | 'error';
  detail?: string;
  duration_ms?: number;
}

export interface Todo {
  id: string;
  title: string;
  due_at_utc: number;
  timezone: string;
  status: string;
  repeat_interval_minutes: number | null;
  created_at: number;
}

export interface ToolHookStatus {
  status: 'not_configured' | 'configured' | 'needs_update' | 'error';
  detail: string;
}
export interface ToolHookItemInfo {
  id: string;
  label: string;
  status: string;
  detail: string;
}
export interface ToolHookToolText {
  fixed_text: string;
  fixed_voice_text: string;
}
export interface ToolHookToolInfo {
  id: string;
  name: string;
  default_fixed_text: string;
  default_fixed_voice_text: string;
  items: ToolHookItemInfo[];
}

export interface TaskbarApp {
  title: string;
  process_name: string;
  pid: number;
  foreground: boolean;
}

export type McpTransport = 'stdio' | 'remote';
export type McpConnectionStatus =
  'disabled' | 'connected' | 'connecting' | 'pending_restart' | 'error';

export interface McpServer {
  id: number;
  name: string;
  transport: McpTransport;
  command: string;
  args: string;
  env: string;
  url: string;
  headers: string;
  timeout_seconds: number;
  enabled: boolean;
  created_at: number;
  updated_at: number;
}

export interface McpServerStatus extends McpServer {
  status: McpConnectionStatus;
  tool_count: number;
  requires_restart: boolean;
  error: string | null;
}

export interface McpServerRequest {
  name: string;
  transport: McpTransport;
  command: string;
  args: string;
  env: string;
  url: string;
  headers: string;
  /** 单次工具调用超时（秒） */
  timeout_seconds: number;
  /** 非空时后端忽略其余字段，直接按 JSON 配置解析 */
  config_json?: string;
}

export interface McpToolInfo {
  name: string;
  description: string;
}

export interface HardwareStats {
  cpu_usage_percent: number;
  memory_used_mb: number;
  memory_total_mb: number;
  gpu_name: string | null;
  gpu_usage_percent: number | null;
  gpu_memory_used_mb: number | null;
  gpu_memory_total_mb: number | null;
  gpu_temperature_celsius: number | null;
}

export interface NowPlaying {
  title: string;
  artist: string;
  album: string;
  source_app: string;
  playing: boolean;
}

/** 单个分类的 API 消耗汇总（今日 / 累计两段） */
export interface UsageSummary {
  category: string;
  calls_today: number;
  prompt_today: number;
  completion_today: number;
  calls_total: number;
  prompt_total: number;
  completion_total: number;
}

export type VoiceMode = AppSettings['voice_input_mode'];
export type PetEmotion =
  'shy' | 'affectionate' | 'sad' | 'happy' | 'calm' | 'angry' | 'battle' | 'self_deprecating';

export interface Mood {
  label: string;
  emotion: PetEmotion;
  description: string;
  quiet_until: number;
  updated_at: number;
}

export interface MemoryDocument {
  id: 'profile' | 'preferences' | 'routines' | 'plans' | 'shared';
  title: string;
  body: string;
  revision: number;
  updated_at: number;
  source: 'initial' | 'migration' | 'manual' | 'observer';
}

export interface CapturedBinding {
  tokens: string[];
  label: string;
}

export type AppWindow = 'settings' | 'todos' | 'history' | 'usage';

export interface PetHitTestRect {
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface PetHitTestAlphaRun {
  start: number;
  end: number;
}
export interface PetHitTestLayout {
  scaleFactor: number;
  anchorY: number;
  interactive: PetHitTestRect[];
  pet: {
    rect: PetHitTestRect;
    imageWidth: number;
    imageHeight: number;
    // 显示轮廓改变时传输像素区间，调整气泡位置或眨眼复用已有蒙版。
    rows?: PetHitTestAlphaRun[][];
  } | null;
  contentHeight: number;
}

export type Mastery = 'mastered' | 'shaky' | 'forgotten' | 'unlearned';
export type StudyFocus = 'balanced' | 'meaning' | 'spelling' | 'reading';
export type StudyPace = 'normal' | 'gentle' | 'intensive';

export interface LearningProfile {
  focus: StudyFocus;
  pace: StudyPace;
  daily_new: number;
  interests: string;
  notes: string;
  auto_organize: boolean;
  revision: number;
  updated_at: number;
}

export interface LearningGuide {
  id: number;
  run_id: number;
  created_at: number;
  observation: string;
  next_step: string;
  focus: StudyFocus;
}

export interface LearningPlan {
  guide: LearningGuide | null;
  attempts: number;
  correct: number;
  introduced: number;
  due: number;
  focus: StudyFocus;
  reason: string;
  next: string[];
}

export type EntryFields = Pick<WordItem, 'word' | 'kana' | 'meaning' | 'example' | 'example_zh'>;
export type Preferences = Omit<LearningProfile, 'revision' | 'updated_at'>;
export type StudyEdit =
  | ({ action: 'add' } & EntryFields)
  | ({ action: 'edit'; id: number } & Pick<EntryFields, 'meaning' | 'example' | 'example_zh'>)
  | { action: 'archive' | 'restore'; id: number }
  | { action: 'mark'; id: number; mastery: Mastery }
  | ({ action: 'preferences' } & Preferences);

export interface StudyChange {
  id: number;
  action: StudyEdit['action'] | 'undo';
  label: string;
  source: 'manual' | 'chat' | 'agent' | 'auto' | 'undo';
  created_at: number;
  can_undo: boolean;
  run_id: number | null;
  before: LearningProfile | WordItem | null;
  after: LearningProfile | WordItem;
}

export interface LearningHome {
  enabled: boolean;
  profile: LearningProfile;
  groups: WordGroup[];
  plan: LearningPlan | null;
  archived: WordItem[];
  changes: StudyChange[];
}

export interface AgentRun {
  id: number;
  kind: 'general' | 'external' | 'study' | 'study_auto';
  session: Message['session'];
  task: string;
  status: 'running' | 'done' | 'error' | 'cancelled';
  summary: string;
  created_at: number;
  finished_at: number | null;
}

// 只有设置窗口能读取完整配置，快捷菜单和气泡分别使用窄化后的公开字段。
export type LocalActionStatus = 'running' | 'success' | 'failed' | 'cancelled' | 'timedOut';

export interface LocalActionRun {
  runId: string;
  status: LocalActionStatus;
  message: string;
  exitCode: number | null;
  startedAt: number;
  finishedAt: number | null;
}

export interface ActionBookStatus {
  available: boolean;
  open: boolean;
}

export interface LocalActionDraft {
  id?: string;
  icon?: string;
  name: string;
  program: string;
  args: string[];
  cwd?: string;
  timeoutSec: number;
}

export interface LocalAction extends LocalActionDraft {
  id: string;
  enabled: boolean;
  pinned: boolean;
  lastRun: LocalActionRun | null;
}

export interface LocalActionSnapshot {
  revision: number;
  enabled: boolean;
  actions: LocalAction[];
}

export type LocalActionChange =
  | { type: 'master'; enabled: boolean }
  | { type: 'save'; draft: LocalActionDraft }
  | { type: 'trust' | 'disable' | 'remove'; id: string }
  | { type: 'pin'; id: string; pinned: boolean };

export type ActionPathKind = 'program' | 'directory' | 'argument';
export type QuickAction = Pick<LocalAction, 'id' | 'name' | 'icon'> & { running: boolean };
export interface LocalActionNotice {
  runId: string;
  name: string;
  phase: 'started' | 'progress' | 'finished';
  message: string;
}
