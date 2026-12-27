// 仅在浏览器预览中使用。草稿留在当前页面内存，不写入磁盘，也不模拟凭据或系统授权。
import { sameCommand } from './localActions';
import { createSettings } from './settings';
import type {
  AppSettings,
  LocalActionChange,
  LocalActionSnapshot,
  MemoryDocument,
  Mood,
  VoiceRuntime,
  UsageSummary,
  Message,
} from './types';

export let settings = createSettings();
export function save(value: AppSettings): AppSettings {
  settings = {
    ...value,
    pet_head: settings.pet_head,
    asr_api_key: '',
    asr_api_secret: '',
    search_api_key: '',
  };
  return { ...settings };
}

export const mood: Mood = {
  label: '平静',
  emotion: 'calm',
  description: '自在地陪伴，顺着对方的话题聊。',
  quiet_until: 0,
  updated_at: 0,
};

const titles: Record<MemoryDocument['id'], string> = {
  profile: '基本信息',
  preferences: '喜好与交流方式',
  routines: '日常习惯',
  plans: '计划与目标',
  shared: '共同经历',
};
export const documents: MemoryDocument[] = (Object.keys(titles) as MemoryDocument['id'][]).map(
  (id) => ({ id, title: titles[id], body: '', updated_at: 0, revision: 1, source: 'initial' }),
);

export function updateDocument(
  id: MemoryDocument['id'],
  body: string,
  revision: number,
): MemoryDocument {
  const index = documents.findIndex((d) => d.id === id);
  if (documents[index]?.revision !== revision)
    throw Error('记忆文档已有新版本，请重新读取后再保存');
  const next: MemoryDocument = {
    ...documents[index],
    body: body.trim(),
    revision: revision + 1,
    updated_at: Date.now(),
    source: 'manual',
  };
  documents[index] = next;
  return next;
}

export const voiceOutput: VoiceRuntime['output'] = {
  status: 'not_configured',
  detail: '语音硬件检测需要桌面应用',
  gpu: null,
  memory: null,
  monitor_unavailable: false,
  external: false,
};

export async function reply(content: string): Promise<Message> {
  await new Promise((resolve) => setTimeout(resolve, 250));
  return {
    id: crypto.randomUUID(),
    session: 'main',
    role: 'assistant',
    content: '我听见了，“' + content + '”。这是浏览器预览。',
    emotion: 'happy',
    trigger_type: 'user_text',
    created_at: Date.now(),
  };
}

export const usage: UsageSummary[] = [
  {
    category: 'asr',
    calls_today: 12,
    prompt_today: 0,
    completion_today: 0,
    calls_total: 340,
    prompt_total: 0,
    completion_total: 0,
  },
  {
    category: 'chat',
    calls_today: 25,
    prompt_today: 41200,
    completion_today: 3600,
    calls_total: 1024,
    prompt_total: 1830000,
    completion_total: 152000,
  },
  {
    category: 'agent',
    calls_today: 3,
    prompt_today: 18600,
    completion_today: 900,
    calls_total: 41,
    prompt_total: 265000,
    completion_total: 12400,
  },
  {
    category: 'observer',
    calls_today: 6,
    prompt_today: 15800,
    completion_today: 640,
    calls_total: 187,
    prompt_total: 412000,
    completion_total: 18900,
  },
];

// 浏览器只预览当前页面的表单和状态，不连接真实程序或文件系统。
export let localActions: LocalActionSnapshot = { revision: 0, enabled: false, actions: [] };

export function changeLocalActions(revision: number, change: LocalActionChange) {
  if (revision !== localActions.revision) throw Error('登记内容已变化，请重新核对');
  const next = structuredClone(localActions);
  if (change.type === 'master') next.enabled = change.enabled;
  else if (change.type === 'save') {
    const { draft } = change;
    const current = next.actions.find((item) => item.id === draft.id);
    if (current)
      Object.assign(current, draft, { enabled: current.enabled && sameCommand(current, draft) });
    else
      next.actions.push({
        ...draft,
        id: crypto.randomUUID(),
        pinned: false,
        enabled: false,
        lastRun: null,
      });
  } else {
    const current = next.actions.find((item) => item.id === change.id);
    if (!current) throw Error('动作已移除');
    if (change.type === 'remove') next.actions = next.actions.filter((item) => item !== current);
    else if (change.type === 'pin') current.pinned = change.pinned;
    else current.enabled = change.type === 'trust';
  }
  next.revision++;
  localActions = next;
}
