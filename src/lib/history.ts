import type { Message, QuizRecord, StudyHistory } from './types';

type TimelineItem =
  { ts: number; kind: 'quiz'; quiz: QuizRecord } | { ts: number; kind: 'msg'; msg: Message };

// 同一题同时出现在会话和记录中时，保留引导语，题干与选项只展示一次。
export function studyTimeline({ messages, quizzes }: StudyHistory): TimelineItem[] {
  const questions = new Map(quizzes.map((q) => [q.quiz_id, q.question.trim()]));
  const timeline: TimelineItem[] = [];
  for (const msg of messages) {
    const question = msg.quiz && questions.get(msg.quiz.quiz_id);
    if (question && msg.content.trim() === question) continue;
    timeline.push({ ts: msg.created_at, kind: 'msg', msg });
  }
  for (const quiz of quizzes) timeline.push({ ts: quiz.created_at, kind: 'quiz', quiz });
  return timeline.sort((a, b) => a.ts - b.ts);
}

export const triggerLabels: Record<string, string> = {
  reminder_due: '提醒',
  companion_tick: '主动搭话',
  tool_hook: '工具提醒',
  agent_followup: '任务转告',
  user_voice: '语音',
  study_review: '主动复习',
  study_practice: '加练',
  study_feedback: '答题反馈',
};
