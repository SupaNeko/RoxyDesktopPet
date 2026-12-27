import { describe, expect, it } from 'vitest';
import { advance, present, closeQuiz, type Bubble } from './bubbles';

const message = (trigger_type: string, id = trigger_type): Bubble => ({
  id,
  trigger_type,
  content: '测试',
  created_at: 1000,
});
const quiz = {
  ...message('study_review'),
  quiz: { quiz_id: 'q', question: '选择', options: ['甲', '乙', '丙'] },
};
const reminder = message('reminder_due');
const response = message('user_text');

describe('桌宠消息排队', () => {
  it('聊天回复可以打断自动复习，提醒优先于聊天，原题按截止时间恢复', () => {
    const initial = advance([quiz], 60, 1000);
    const chat = present(initial, response, 60, 5000);
    expect(chat.active).toBe(response);
    const due = present(chat, reminder, 60, 6000);
    expect(due.active).toBe(reminder);
    const resume = advance(due.queue, 60, 7000);
    expect(resume.active).toBe(response);
    expect(advance(resume.queue, 60, 8000).active).toBe(quiz);
    expect(advance(resume.queue, 60, 61000).active).toBeNull();
  });
  it('忽略重复消息，提交过答案的题不再次出现', () => {
    const state = { ...advance([quiz], 60, 1000), answer: { selected: 1, correct: 2 } };
    expect(present(state, quiz, 60, 2000)).toBe(state);
    expect(present(state, reminder, 60, 2000).queue).toEqual([]);
    expect(
      present({ ...state, answer: { selected: 1, error: '失败' } }, reminder, 60, 2000).queue,
    ).toEqual([quiz]);
  });
  it('收到用户回复时放下旧的主动话题，不重复搭话', () => {
    const state = advance([message('companion_tick')], 60, 1000);
    const chat = present(state, message('user_voice'), 60, 1200);
    expect(chat.active?.trigger_type).toBe('user_voice');
    expect(chat.queue).toEqual([]);
  });
  it('切组只撤下作废的题，不丢失新题、提醒和用户消息', () => {
    const fresh = { ...quiz, id: 'new', quiz: { ...quiz.quiz, quiz_id: 'new' } };
    const state = advance([reminder, quiz, response, fresh], 60, 1000);
    expect(closeQuiz(state, 'q', 60, 1000)).toEqual({
      active: reminder,
      queue: [response, fresh],
      answer: null,
    });
    const current = advance([quiz, response], 60, 1000);
    expect(closeQuiz(current, 'q', 60, 1000).active).toBe(response);
    expect(closeQuiz(current, 'other', 60, 1000)).toBe(current);
  });
  it('突发通知不能挤掉提醒、交互回复和未答题', () => {
    let state = advance([reminder, quiz], 60, 1000);
    state = present(state, message('reminder_due', 'other'), 60, 1200);
    for (let i = 0; i < 20; i++) state = present(state, message('tool_hook', String(i)), 60, 2000);
    state = present(state, response, 60, 3000);
    expect(state.queue).toHaveLength(8);
    expect(state.queue.map((m) => m.id).slice(0, 2)).toEqual(['other', 'user_text']);
    expect(state.queue).toContain(quiz);
  });
});
