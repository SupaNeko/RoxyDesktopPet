import { settings } from './preview';
import { preferences } from './learning';
// 浏览器只在内存里演示词本和修订操作，不请求模型。
import type {
  AgentRun,
  LearningHome,
  LearningGuide,
  LearningProfile,
  StudyChange,
  StudyEdit,
  WordGroup,
  WordItem,
} from './types';
const id = 'demo-n5';
const group: WordGroup = {
  id,
  name: 'N5-样例',
  file_name: '',
  file_missing: false,
  enabled: true,
  word_count: 3,
  mastered: 1,
  shaky: 1,
  forgotten: 1,
  unlearned: 0,
};
let profile: LearningProfile = {
  focus: 'balanced',
  pace: 'normal',
  daily_new: 5,
  interests: '旅行、图书馆',
  notes: '答错时希望看到例句',
  auto_organize: true,
  revision: 0,
  updated_at: 0,
};
const common = {
  group_id: id,
  origin: 'builtin' as const,
  customized: false,
  revision: 0,
  mastery_override: null,
  archived_at: null,
  last_reviewed_at: null,
  next_review_at: null,
};
const items: WordItem[] = [
  {
    ...common,
    id: 1,
    word: '勉強',
    kana: 'べんきょう',
    meaning: '学习',
    example: '毎日、日本語を勉強します。',
    example_zh: '我每天学习日语。',
    mastery: 'mastered',
    correct_count: 3,
    wrong_count: 0,
  },
  {
    ...common,
    id: 2,
    word: '図書館',
    kana: 'としょかん',
    meaning: '图书馆',
    example: '図書館で本を読みます。',
    example_zh: '我在图书馆看书。',
    mastery: 'shaky',
    correct_count: 1,
    wrong_count: 1,
  },
  {
    ...common,
    id: 3,
    word: '約束',
    kana: 'やくそく',
    meaning: '约定',
    example: '約束を守ります。',
    example_zh: '我会遵守约定。',
    mastery: 'forgotten',
    correct_count: 0,
    wrong_count: 2,
  },
];
const changes: StudyChange[] = [];
export const list = (groupId: string) =>
  structuredClone(items.filter((w) => w.group_id === groupId && w.archived_at === null));
export const choose = (groupId: string | null) => {
  group.enabled = groupId === id;
};
let guide: LearningGuide | null = {
  id: 1,
  run_id: 1,
  created_at: Date.now(),
  observation: '你已经记住了「勉強」，「約束」还需要巩固。',
  next_step: '试着用「約束」说一句约朋友去图书馆的话。',
  focus: 'balanced',
};
export function dismissGuide(id: number) {
  if (guide?.id !== id) throw Error('学习建议已变化');
  guide = null;
  return '已撤回这条学习建议';
}
export function home(): LearningHome {
  const words = list(id);
  group.word_count = words.length;
  group.mastered = group.shaky = group.forgotten = group.unlearned = 0;
  words.forEach((w) => group[w.mastery]++);
  const next = words
    .filter((w) => w.mastery !== 'mastered')
    .map((w) => w.word)
    .slice(0, 5);
  return structuredClone({
    enabled: settings.study_enabled,
    groups: [group],
    profile,
    changes: changes.slice(0, 30),
    archived: items.filter((w) => w.archived_at !== null),
    plan: group.enabled
      ? {
          guide,
          attempts: 4,
          correct: 3,
          introduced: 2,
          due: next.length,
          focus: profile.focus,
          reason: '先复习到期的词。根据近期答题调整练习重点。',
          next,
        }
      : null,
  });
}
function key(v: LearningProfile | WordItem) {
  return 'word' in v ? v.id : 'preferences';
}
function record(
  before: LearningProfile | WordItem | null,
  after: LearningProfile | WordItem,
  action: StudyChange['action'],
) {
  for (const row of changes) if (key(row.after) === key(after)) row.can_undo = false;
  changes.unshift({
    id: changes.length + 1,
    before,
    after: structuredClone(after),
    action,
    source: action === 'undo' ? 'undo' : 'manual',
    run_id: null,
    label: 'word' in after ? after.word : '学习偏好',
    created_at: Date.now(),
    can_undo: true,
  });
}
export function apply(groupId: string, edit: StudyEdit, revision?: number): string {
  if (edit.action === 'preferences') {
    if (profile.revision !== revision) throw Error('学习偏好已有新版本');
    const old = profile;
    profile = { ...preferences(edit), revision: old.revision + 1, updated_at: Date.now() };
    guide = null;
    record(old, profile, 'preferences');
  } else if (edit.action === 'add') {
    if (items.some((w) => w.group_id === groupId && w.word === edit.word && w.kana === edit.kana))
      throw Error('词条已存在');
    const added: WordItem = {
      ...common,
      ...edit,
      id: items.length + 1,
      group_id: groupId,
      origin: 'local',
      mastery: 'unlearned',
      correct_count: 0,
      wrong_count: 0,
    };
    items.push(added);
    record(null, added, 'add');
  } else {
    const item = items.find((w) => w.id === edit.id && w.group_id === groupId);
    if (!item || item.revision !== revision) throw Error('学习内容已变化，请刷新后再试');
    if ((item.archived_at != null) !== (edit.action === 'restore'))
      throw Error('词条的移除状态已变化');
    const old = { ...item };
    if (edit.action === 'archive') item.archived_at = Date.now();
    else if (edit.action === 'restore') item.archived_at = null;
    else if (edit.action === 'mark') item.mastery_override = item.mastery = edit.mastery;
    else if (edit.action === 'edit') {
      item.meaning = edit.meaning;
      item.example = edit.example;
      item.example_zh = edit.example_zh;
      item.customized = true;
    }
    item.revision++;
    record(old, item, edit.action);
  }
  return '已更新预览';
}
export function undo(changeId: number) {
  const item = changes.find((row) => row.id === changeId && row.can_undo);
  if (!item) throw Error('该条目已有新版本');
  const { before, after } = item;
  if ('word' in after) {
    const current = items.find((w) => w.id === after.id);
    if (!current) throw Error('词条不存在');
    Object.assign(current, before ?? { archived_at: Date.now() }, {
      revision: current.revision + 1,
    });
    record(after, current, 'undo');
  } else if (before && 'focus' in before) {
    profile = { ...before, revision: profile.revision + 1 };
    record(after, profile, 'undo');
  }
  return '已撤销预览修改';
}
export const tasks: AgentRun[] = [
  {
    id: 2,
    kind: 'study',
    session: 'study',
    task: '为易错词补充例句',
    status: 'running',
    summary: '正在整理日语词本与偏好',
    created_at: Date.now() - 12000,
    finished_at: null,
  },
  {
    id: 1,
    kind: 'general',
    session: 'main',
    task: '整理周末读书计划',
    status: 'done',
    summary: '周六读第一章，周日整理笔记。',
    created_at: Date.now() - 720000,
    finished_at: Date.now() - 690000,
  },
];
export function cancel(runId: number) {
  const row = tasks.find((r) => r.id === runId);
  if (row?.status === 'running') {
    row.status = 'cancelled';
    row.summary = '已取消';
    row.finished_at = Date.now();
  }
}
