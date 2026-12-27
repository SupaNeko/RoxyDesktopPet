import { describe, it, expect } from 'vitest';
import { advance, presentAction, present, type Bubble } from './bubbles';
import {
  actionDraft,
  sameCommand,
  validateAction,
  workingDirectory,
  writingGuide,
} from './localActions';
import { getLocalActions, listQuickActions, runLocalAction, updateLocalActions } from './api';
import type { LocalAction, LocalActionNotice } from './types';

const action: LocalAction = {
  id: 'id',
  name: '演示',
  program: 'D:\\中文 空格\\tool.exe',
  args: ['-File', 'D:\\示例 文档.ps1', '', '  原样  '],
  timeoutSec: 180,
  enabled: true,
  pinned: true,
  lastRun: null,
};

describe('本地插件登记', () => {
  it('默认未启用，复制编写说明仅含模板，预览不会执行本地程序', async () => {
    expect(writingGuide).toContain('【填写目标】');
    expect(writingGuide).toContain('不要输出凭据');
    expect(writingGuide).not.toContain(action.program);
    expect(await getLocalActions()).toEqual({ revision: 0, enabled: false, actions: [] });
    expect(await listQuickActions()).toEqual([]);
    await expect(runLocalAction('fake')).rejects.toThrow('无法启动');
  });

  it('表单不包含授权位，按项保留空字符串、空白和参数顺序', () => {
    expect(actionDraft().timeoutSec).toBe(180);
    const draft = actionDraft(action);
    expect(draft).not.toHaveProperty('pinned');
    expect(draft).not.toHaveProperty('enabled');
    expect(validateAction(action)).not.toHaveProperty('lastRun');
    expect(workingDirectory(draft)).toBe('D:\\中文 空格');
    expect(workingDirectory({ ...draft, program: 'D:\\tool.exe' })).toBe('D:\\');
    expect(validateAction(draft).args).toEqual(action.args);
    expect(sameCommand(action, draft)).toBe(true);
    draft.args.reverse();
    expect(sameCommand(action, draft)).toBe(false);
    expect(action.args[0]).toEqual('-File');
    expect(sameCommand(action, { ...action, cwd: 'C:\\test' })).toBe(false);
    expect(sameCommand(action, { ...action, program: 'C:\\test.exe' })).toBe(false);
    expect(sameCommand(action, { ...action, name: '重命名', timeoutSec: 1 })).toBe(true);
  });

  it('保存、确认和变更对应明确的修订号，旧确认不能启用新目标', async () => {
    const draft = validateAction({ ...action, id: undefined });
    await updateLocalActions(0, { type: 'save', draft });
    let [item] = (await getLocalActions()).actions;
    expect(item.enabled).toBe(false);
    await updateLocalActions(1, { type: 'trust', id: item.id });
    [item] = (await getLocalActions()).actions;
    expect(item.enabled).toBe(true);
    await updateLocalActions(2, {
      type: 'save',
      draft: { ...actionDraft(item), args: ['新参数'] },
    });
    await expect(updateLocalActions(2, { type: 'trust', id: item.id })).rejects.toThrow('已变化');
    expect((await getLocalActions()).actions[0].enabled).toBe(false);
  });

  it('及时拦截空名称、相对路径、批处理和非法超时', () => {
    for (const patch of [
      { name: '  ' },
      { program: 'tool.exe' },
      { program: 'D:\\bad.bat' },
      { cwd: 'relative' },
      { timeoutSec: 0 },
      { timeoutSec: 3601 },
      { timeoutSec: 1.5 },
      { timeoutSec: NaN },
    ])
      expect(() => validateAction({ ...action, ...patch })).toThrow();
    expect(validateAction({ ...action, program: 'D:/工具.EXE', timeoutSec: 3600 }).timeoutSec).toBe(
      3600,
    );
  });
});

const notice = (phase: LocalActionNotice['phase'], runId = 'r1'): LocalActionNotice => ({
  phase,
  runId,
  name: '动作',
  message: phase === 'finished' ? '<b>已结束</b>' : phase === 'started' ? '已启动' : '进行中',
});
const empty = advance([], 60, 1);
const reminder: Bubble = {
  id: 'todo',
  content: '提醒',
  created_at: 10,
  trigger_type: 'reminder_due',
};
describe('插件通知和聊天独立排队', () => {
  it('更新进度不改变开始时间，终态替换后不受迟到输出影响', () => {
    const first = presentAction(empty, notice('started'), 60, 10);
    const next = presentAction(first, notice('progress'), 60, 20);
    expect(next.active?.content).toEqual('动作 · 进行中');
    expect(next.active?.created_at).toBe(10);
    expect(next.queue).toEqual([]);
    const done = presentAction(next, notice('finished'), 60, 30);
    expect(done.active?.created_at).toBe(30);
    expect(done.active?.content).toEqual('动作 · <b>已结束</b>');
    expect(presentAction(done, notice('progress'), 60, 40)).toBe(done);
    expect(presentAction(done, notice('finished'), 60, 40)).toBe(done);
  });
  it('用户关闭进度后只再展示结果，两个运行编号相互独立', () => {
    expect(presentAction(empty, notice('progress'), 60, 5)).toBe(empty);
    const started = presentAction(empty, notice('started', 'r2'), 60, 6);
    const done = presentAction(started, notice('finished'), 60, 7);
    expect(done.queue).toHaveLength(1);
    expect(done.queue[0].id).not.toBe(done.active?.id);
  });
  it('不打断提醒、聊天或答题，排队期间多次刷新也只占一项', () => {
    for (const active of [
      reminder,
      { ...reminder, trigger_type: 'user_text' },
      {
        ...reminder,
        trigger_type: 'study_review',
        quiz: { quiz_id: 'q', question: '题', options: ['甲', '乙', '丙'] },
      },
    ]) {
      const current = present(empty, active, 60, 10);
      const started = presentAction(current, notice('started'), 60, 11);
      const updated = presentAction(started, notice('progress'), 60, 12);
      const done = presentAction(updated, notice('finished'), 60, 13);
      expect(done.active).toBe(active);
      expect(done.queue.map((i) => i.trigger_type)).toEqual(['local_action_result']);
    }
  });
});
