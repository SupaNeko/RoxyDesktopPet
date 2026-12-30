import { describe, expect, it, vi } from 'vitest';
import { latestRead, subscriptionScope } from './events';
import { adoptVersion, dirty, documentLength, reconcileEditors, startEditor } from './memory';
import { alphaRuns, containImage, petImage } from './petLayout';
import { createSettings, displayValue, parseShortcut, validateSettings } from './settings';
import { studyTimeline } from './history';
import { summarizeUsage } from './usage';
import type { MemoryDocument, QuizRecord, Message } from './types';

describe('文档编辑', () => {
  const doc: MemoryDocument = {
    id: 'preferences',
    title: '喜好与交流方式',
    body: '爱看小说',
    revision: 1,
    source: 'manual',
    updated_at: 0,
  };
  const updated: MemoryDocument = { ...doc, revision: 2, body: '爱看科幻小说' };
  it('无草稿时同步后台版本，乱序的旧结果不能倒退', () => {
    const latest = reconcileEditors([startEditor(doc)], [updated]);
    expect(latest[0].draft).toBe(updated.body);
    expect(reconcileEditors(latest, [doc])).toEqual(latest);
  });
  it('自己的保存事件先于 IPC 返回时不会产生误报冲突', () => {
    const edit = { ...startEditor(doc), draft: updated.body };
    const [result] = reconcileEditors([edit], [updated]);
    expect(result.base.revision).toBe(2);
    expect(dirty(result)).toBe(false);
    expect(result.newer).toBeUndefined();
  });
  it('保留有冲突的草稿和最新记录，用户可决定使用哪一份', () => {
    const edit = { ...startEditor(doc), draft: '爱看游记' };
    const [result] = reconcileEditors([edit], [updated]);
    expect(result.newer).toEqual(updated);
    expect(result.base.revision).toBe(1);
    expect(result.draft).toBe(edit.draft);
    expect(adoptVersion(result, true)).toEqual({ ...startEditor(updated), draft: edit.draft });
    expect(adoptVersion(result, false)).toEqual(startEditor(updated));
  });
  it('按 Unicode 码点与 Rust 保持一致', () => expect(documentLength('你好𠮷')).toBe(3));
});

describe('窗口生命周期', () => {
  it('异步注册结束前卸载时仍会注销一次，且不分发迟到的消息', async () => {
    const unlisten = vi.fn(),
      handle = vi.fn(),
      fail = vi.fn();
    const scope = subscriptionScope(fail);
    scope.register(async (emit) => {
      await Promise.resolve();
      emit(42);
      return unlisten;
    }, handle);
    scope.close();
    await Promise.resolve();
    await Promise.resolve();
    scope.close();
    expect(unlisten).toHaveBeenCalledTimes(1);
    expect(handle).not.toHaveBeenCalled();
    expect(fail).not.toHaveBeenCalled();
  });
  it('一项监听注册失败不会阻塞其他监听', async () => {
    const unlisten = vi.fn(),
      fail = vi.fn();
    const scope = subscriptionScope(fail);
    scope.register(() => Promise.reject('失败'), vi.fn());
    scope.register(() => Promise.resolve(unlisten), vi.fn());
    await Promise.resolve();
    await Promise.resolve();
    scope.close();
    scope.close();
    expect(fail).toHaveBeenCalledOnce();
    expect(unlisten).toHaveBeenCalledOnce();
  });
  it('只应用最后一次读取，旧错误不覆盖新数据', async () => {
    const apply = vi.fn(),
      fail = vi.fn();
    let rejectOld!: (reason: string) => void;
    const slow = new Promise<number>((_, reject) => (rejectOld = reject));
    const load = vi.fn().mockReturnValueOnce(slow).mockResolvedValue(7);
    const reload = latestRead(load, apply, fail);
    const first = reload();
    await reload();
    rejectOld('旧错误');
    await first;
    expect(apply).toHaveBeenCalledWith(7);
    expect(fail).not.toHaveBeenCalled();
  });
});

describe('桌宠显示和设置', () => {
  it('透明区不接收点击，右边界采用半开区间', () => {
    const data = Uint8ClampedArray.from(
      [0, 17, 255, 16, 45, 0, 0, 0, 0, 0].flatMap((a) => [0, 0, 0, a]),
    );
    expect(alphaRuns({ data, width: 5, height: 2 })).toEqual([
      [
        { start: 1, end: 3 },
        { start: 4, end: 5 },
      ],
      [],
    ]);
    expect(containImage({ x: 10, y: 20, width: 200, height: 100 }, 20, 20)).toEqual({
      x: 60,
      y: 20,
      width: 100,
      height: 100,
    });
    expect(petImage('不存在', 'happy')).toBe('/roxy-happy.png');
  });
  it('Q 版只传可见行，缩放和留白不改变任务栏裁切线', () => {
    for (const scale of [.6, 1, 1.5]) {
      const box = { x: 8, y: 19, width: 484 * scale + 16, height: 581 * scale };
      const full = containImage(box, 484, 581);
      const head = containImage(box, 484, 581, 252, 320);
      expect(head.x).toBeCloseTo(full.x);
      expect(head.width).toBeCloseTo(full.width);
      expect(head.y).toBeCloseTo(full.y + 252 * scale);
      expect(head.y + head.height).toBeCloseTo(full.y + 572 * scale);
    }
  });
  it('损坏的显示设置不会把桌宠缩成零像素', () => {
    expect(displayValue('petImageSize', 'bad')).toBe(100);
    expect(displayValue('petImageSize', '0')).toBe(60);
    expect(displayValue('bubbleDisplaySeconds', null)).toBe(30);
    expect(displayValue('bubbleDisplaySeconds', 10000)).toBe(600);
  });
  it('快捷键兼容空配置并拒绝错误类型', () => {
    expect(parseShortcut('')).toEqual({ tokens: ['VK:119'], label: 'F8' });
    expect(parseShortcut('{"tokens":[1],"label":"无效"}').label).toBe('F8');
    expect(parseShortcut('{"tokens":["VK:120"],"label":"F9"}').label).toBe('F9');
  });
  it('不同设置草稿不会互相污染，数值异常在 IPC 之前拦截', () => {
    const a = createSettings();
    a.tool_hook_tool_texts.x = { fixed_text: '测试', fixed_voice_text: '' };
    expect(createSettings().tool_hook_tool_texts).toEqual({});
    expect(() => validateSettings(a, 30)).not.toThrow();
    expect(() => validateSettings({ ...a, study_review_daily_limit: NaN }, 30)).toThrow();
    expect(() => validateSettings({ ...a, proactive_min_minutes: 900 }, 30)).toThrow();
  });
  it('显存管理默认保护已启用的语音，空闲时间支持关闭和整分钟', () => {
    const a = createSettings();
    expect(a.voice_output_mode).toBe('disabled');
    expect(a.voice_vram_guard).toBe(true);
    expect(a.voice_pause_fullscreen).toBe(false);
    expect(a.voice_idle_minutes).toBe(0);
    for (const minutes of [0, 30, 1440])
      expect(() => validateSettings({ ...a, voice_idle_minutes: minutes }, 30)).not.toThrow();
    for (const minutes of [1.5, -1, 1441, NaN])
      expect(() => validateSettings({ ...a, voice_idle_minutes: minutes }, 30)).toThrow();
  });
});

describe('历史记录和统计', () => {
  it('按时间穿插学习消息和题目，去掉完全重复的题干', () => {
    const quiz: QuizRecord = {
      quiz_id: 'a',
      quiz_type: 'reading',
      question: '读音？',
      options: ['a', 'b', 'c'],
      correct_index: 1,
      selected_index: null,
      is_correct: null,
      word: '字',
      kana: 'じ',
      meaning: '字',
      source: 'chat',
      created_at: 100,
      answered_at: null,
    };
    const message: Message = {
      id: 'b',
      content: '试一试',
      role: 'assistant',
      session: 'study',
      trigger_type: 'study_review',
      created_at: 99,
    };
    const result = studyTimeline({
      quizzes: [quiz],
      messages: [
        { ...message, id: 'c', created_at: 200 },
        message,
        { ...message, id: 'd', content: quiz.question, quiz },
      ],
    });
    expect(result.map((item) => item.kind)).toEqual(['msg', 'quiz', 'msg']);
    expect(result.map((item) => item.ts)).toEqual([99, 100, 200]);
  });
  it('新增模型类别纳入汇总，语音识别分开计算', () => {
    const row = {
      category: 'chat',
      calls_today: 1,
      calls_total: 2,
      prompt_today: 3,
      prompt_total: 6,
      completion_today: 1,
      completion_total: 2,
    };
    const result = summarizeUsage([
      row,
      { ...row, category: 'asr' },
      { ...row, category: 'future' },
    ]);
    expect(result.total.prompt_today).toBe(6);
    expect(result.total.calls_total).toBe(4);
    expect(result.asr?.calls_total).toBe(2);
  });
});
