import { describe, expect, it } from 'vitest';
import {
  entryFields,
  entryChange,
  preferences,
  preferenceChange,
  filterWords,
  describeVersion,
  mergePreferences,
  mergeEntry,
} from './learning';
import * as preview from './learningPreview';

const initial = preview.home();
const group = initial.groups[0].id;
const words = preview.list(group);
const [first] = words;

describe('学习内容和偏好', () => {
  it('半角、片假名和平假名都可以检索例句与读音，掌握度独立筛选', () => {
    for (const term of ['べんきょう', 'ベンキョウ', ' ﾍﾞﾝｷｮｳ ', '我每天学习', '日本語']) {
      expect(filterWords(words, term, 'all')).toEqual([first]);
    }
    expect(filterWords(words, 'べんきょう', 'unlearned')).toEqual([]);
    expect(filterWords(words, '', 'all')).toHaveLength(3);
  });
  it('新增校验必填内容与例句对，编辑不会改动自然键', () => {
    expect(() => entryChange(entryFields())).toThrow(/释义/);
    const value = {
      ...entryFields(first),
      word: ' 猫 ',
      kana: 'ねこ',
      meaning: ' 猫 ',
      example: ' 猫がいます。 ',
      example_zh: '',
    };
    expect(() => entryChange(value)).toThrow(/一起/);
    value.example_zh = ' 有只猫。 ';
    expect(() => entryChange({ ...value, kana: 'neko' })).toThrow(/假名/);
    expect(entryChange(value)).toEqual({
      action: 'add',
      word: '猫',
      kana: 'ねこ',
      meaning: '猫',
      example: '猫がいます。',
      example_zh: '有只猫。',
    });
    expect(entryChange(value, 1)).toEqual({
      action: 'edit',
      id: 1,
      meaning: '猫',
      example: '猫がいます。',
      example_zh: '有只猫。',
    });
  });
  it('每日限额允许 0 和 30，修订号不混入工具参数', () => {
    for (const daily_new of [-1, 0.1, 31, Number.NaN, Infinity]) {
      expect(() => preferenceChange({ ...initial.profile, daily_new })).toThrow(/整数/);
    }
    for (const daily_new of [0, 30]) {
      const request = preferenceChange({ ...initial.profile, daily_new, notes: '  先讲读音 ' });
      expect(request).not.toHaveProperty('revision');
      expect(request).not.toHaveProperty('updated_at');
      expect(request).toMatchObject({ action: 'preferences', daily_new, notes: '先讲读音' });
    }
  });
  it('保留草稿只合并用户改过的字段，例句与翻译保持对应', () => {
    const latest = {
      ...first,
      revision: 1,
      meaning: '新释义',
      example: '新例句',
      example_zh: '新翻译',
    };
    expect(mergeEntry(first, { ...entryFields(first), meaning: '我的释义' }, latest)).toMatchObject(
      {
        meaning: '我的释义',
        example: '新例句',
        example_zh: '新翻译',
      },
    );
    expect(
      mergeEntry(first, { ...entryFields(first), example_zh: '我的翻译' }, latest),
    ).toMatchObject({
      meaning: '新释义',
      example: first.example,
      example_zh: '我的翻译',
    });
    expect(() => mergeEntry(first, entryFields(first), words[1])).toThrow(/无法合并/);
    const prev = preferences(initial.profile);
    const merged = mergePreferences(
      prev,
      { ...prev, pace: 'gentle' },
      { ...prev, pace: 'intensive', auto_organize: false, daily_new: 3 },
    );
    expect(merged).toMatchObject({ auto_organize: false, pace: 'gentle', daily_new: 3 });
  });
});

describe('浏览器演示与桌面版的修订规则', () => {
  it('新增、标记、移除、恢复与撤销依赖当前版本', () => {
    const input = entryChange({
      word: '雲',
      kana: 'くも',
      meaning: '云',
      example: '雲が白いです。',
      example_zh: '云是白色的。',
    });
    preview.apply(group, input);
    const word = preview.list(group).find((w) => w.word === '雲')!;
    const addId = preview.home().changes[0].id;
    preview.apply(group, { action: 'mark', id: word.id, mastery: 'shaky' }, word.revision);
    expect(() => preview.undo(addId)).toThrow(/新版本/);
    expect(() => preview.apply(group, { action: 'archive', id: word.id }, word.revision)).toThrow(
      /变化/,
    );
    const marked = preview.list(group).find((w) => w.id === word.id)!;
    preview.apply(group, { action: 'archive', id: word.id }, marked.revision);
    expect(() => preview.apply(group, input)).toThrow(/存在/);
    const trash = preview.home();
    expect(describeVersion(trash.archived[0])).toContain('已移至回收站');
    preview.undo(trash.changes[0].id);
    expect(preview.list(group).find((w) => w.id === word.id)).toMatchObject({
      mastery: 'shaky',
      archived_at: null,
      correct_count: 0,
    });
  });
  it('偏好可撤销，已完成的任务不可取消', () => {
    const profile = preview.home().profile;
    const change = preferenceChange({ ...profile, daily_new: 0 });
    preview.apply('', change, profile.revision);
    expect(() => preview.apply('', change, profile.revision)).toThrow(/新版本/);
    expect(describeVersion(preview.home().profile)).toContain('每天 0 个新词');
    preview.undo(preview.home().changes[0].id);
    expect(preferences(preview.home().profile)).toEqual(preferences(profile));
    preview.cancel(1);
    expect(preview.tasks.find((t) => t.id === 1)?.status).toBe('done');
  });
});
