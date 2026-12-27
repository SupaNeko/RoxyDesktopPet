import type {
  EntryFields,
  LearningProfile,
  Mastery,
  Preferences,
  StudyEdit,
  StudyFocus,
  StudyPace,
  WordItem,
} from './types';

export const masteryLabels: Record<Mastery, string> = {
  unlearned: '未学',
  forgotten: '不记得',
  shaky: '勉强记得',
  mastered: '已掌握',
};
export const focusLabels: Record<StudyFocus, string> = {
  balanced: '根据答题调整',
  reading: '读音',
  meaning: '释义',
  spelling: '拼写',
};
export const paceLabels: Record<StudyPace, string> = {
  gentle: '轻松',
  normal: '适中',
  intensive: '紧凑',
};

export function preferences(profile: Preferences): Preferences {
  const { focus, pace, daily_new, interests, notes, auto_organize } = profile;
  return { focus, pace, daily_new, interests, notes, auto_organize };
}

export function preferenceChange(value: Preferences): StudyEdit {
  if (!Number.isInteger(value.daily_new) || value.daily_new < 0 || value.daily_new > 30)
    throw Error('每日新词需要填写 0 至 30 的整数');
  return {
    action: 'preferences',
    ...preferences(value),
    interests: value.interests.trim(),
    notes: value.notes.trim(),
  };
}

export function entryFields(item?: WordItem): EntryFields {
  return {
    word: item?.word ?? '',
    kana: item?.kana ?? '',
    meaning: item?.meaning ?? '',
    example: item?.example ?? '',
    example_zh: item?.example_zh ?? '',
  };
}

export function entryChange(fields: EntryFields, id?: number): StudyEdit {
  const word = fields.word.trim(),
    kana = fields.kana.trim(),
    meaning = fields.meaning.trim();
  const example = fields.example.trim(),
    example_zh = fields.example_zh.trim();
  if (!meaning) throw Error('请填写中文释义');
  if (Boolean(example) !== Boolean(example_zh)) throw Error('例句和中文翻译需要一起填写');
  if (id != null) return { action: 'edit', id, meaning, example, example_zh };
  if (!word || !kana) throw Error('请填写日语单词和假名');
  if (!/^[ぁ-ゖァ-ヺー・ 　]+$/u.test(kana)) throw Error('读音请使用日语假名');
  return { action: 'add', word, kana, meaning, example, example_zh };
}

// 作答也会更新词条版本。合并未动过的字段，双语例句始终作为一对处理。
export function mergeEntry(initial: WordItem, draft: EntryFields, latest: WordItem): EntryFields {
  if (
    initial.id !== latest.id ||
    initial.group_id !== latest.group_id ||
    latest.archived_at != null
  )
    throw Error('无法合并不同或已移除的词条');
  const result = entryFields(latest);
  if (draft.meaning !== initial.meaning) result.meaning = draft.meaning;
  if (draft.example !== initial.example || draft.example_zh !== initial.example_zh) {
    result.example = draft.example;
    result.example_zh = draft.example_zh;
  }
  return result;
}

export function mergePreferences(
  previous: Preferences,
  draft: Preferences,
  latest: Preferences,
): Preferences {
  const pick = <K extends keyof Preferences>(key: K) =>
    draft[key] === previous[key] ? latest[key] : draft[key];
  return {
    focus: pick('focus'),
    pace: pick('pace'),
    daily_new: pick('daily_new'),
    interests: pick('interests'),
    notes: pick('notes'),
    auto_organize: pick('auto_organize'),
  };
}

// 日语词本允许混用半角片假名、片假名和平假名搜索，保存时保留原文。
function normalized(value: string): string {
  return value
    .normalize('NFKC')
    .toLowerCase()
    .replace(/[ァ-ヶ]/gu, (ch) => String.fromCharCode(ch.charCodeAt(0) - 0x60));
}

export function filterWords(words: WordItem[], query: string, filter: Mastery | 'all'): WordItem[] {
  const term = normalized(query.trim());
  return words.filter(
    (w) =>
      (filter === 'all' || filter === w.mastery) &&
      (!term ||
        [w.word, w.kana, w.meaning, w.example, w.example_zh].some((s) =>
          normalized(s).includes(term),
        )),
  );
}

export function describeVersion(version: WordItem | LearningProfile | null): string {
  if (!version) return '新增前无词条';
  if ('word' in version)
    return [
      version.word + '（' + version.kana + '） · ' + version.meaning,
      version.example,
      version.example_zh,
      version.archived_at != null ? '已移至回收站' : masteryLabels[version.mastery],
    ]
      .filter(Boolean)
      .join('\n');
  return [
    focusLabels[version.focus] +
      ' · ' +
      paceLabels[version.pace] +
      ' · 每天 ' +
      version.daily_new +
      ' 个新词',
    version.interests,
    version.notes,
    version.auto_organize ? '自动整理已开启' : '自动整理已关闭',
  ]
    .filter(Boolean)
    .join('\n');
}

export type StudyAction = (action: () => Promise<string>) => Promise<boolean>;
