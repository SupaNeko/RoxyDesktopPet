import type { Message, LocalActionNotice } from './types';

export type Bubble = Pick<
  Message,
  'id' | 'content' | 'emotion' | 'trigger_type' | 'quiz' | 'created_at'
>;
export type Answer = { selected: number; correct?: number; error?: string };

interface Display {
  active: Bubble | null;
  queue: Bubble[];
  answer: Answer | null;
}

function priority(message: Bubble) {
  switch (message.trigger_type) {
    case 'reminder_due':
      return 3;
    case 'user_text':
    case 'user_voice':
    case 'error':
      return 2;
    case 'local_action_result':
    case 'agent_followup':
    case 'tool_hook':
    case 'study_feedback':
      return 1;
    default:
      return 0;
  }
}

function expired(message: Bubble, now: number, ttl: number) {
  return Boolean(message.quiz && message.created_at + ttl * 1000 <= now);
}

// 通知可以打断聊天，聊天也能打断自动出题。未答的题按原来的截止时间恢复。
export function present(
  current: Display,
  incoming: Bubble,
  ttl: number,
  now = Date.now(),
): Display {
  const { active, queue, answer } = current;
  if (
    active?.id === incoming.id ||
    queue.some((item) => item.id === incoming.id) ||
    expired(incoming, now, ttl)
  ) {
    return current;
  }
  if (!active) return { active: incoming, queue, answer: null };

  const rank = priority(incoming);
  const keep = (item: Bubble) =>
    !expired(item, now, ttl) && !(rank === 2 && item.trigger_type === 'companion_tick');
  const waiting = queue.filter(keep);
  const interrupt =
    rank >= 2 && (rank > priority(active) || (rank === 2 && active.quiz && !incoming.quiz));
  if (interrupt) {
    // 未答或提交失败的题仍可继续操作。已作答的题不二次弹出，反馈会独立送达。
    if (keep(active) && (!active.quiz || !answer || answer.error)) waiting.unshift(active);
  } else {
    waiting.push(incoming);
  }
  // 同优先级保持到达顺序。突发时先移除已存入历史的普通通知，保留到期提醒和题目。
  waiting.sort((a, b) => priority(b) - priority(a));
  if (waiting.length > 8) {
    let discard = -1;
    for (const [index, item] of waiting.entries()) {
      if (
        !item.quiz &&
        priority(item) < 3 &&
        (discard < 0 || priority(item) < priority(waiting[discard]))
      ) {
        discard = index;
      }
    }
    if (discard >= 0) waiting.splice(discard, 1);
  }
  return {
    active: interrupt ? incoming : active,
    queue: waiting,
    answer: interrupt ? null : answer,
  };
}

export function advance(queue: Bubble[], ttl: number, now = Date.now()): Display {
  const [active, ...waiting] = queue.filter((item) => !expired(item, now, ttl));
  return { active: active ?? null, queue: waiting, answer: null };
}

// 只移除后端明确关闭的题。打断它的提醒、聊天以及随后发出的新题不受影响。
export function closeQuiz(
  current: Display,
  quizId: string,
  ttl: number,
  now = Date.now(),
): Display {
  const queue = current.queue.filter((item) => item.quiz?.quiz_id !== quizId);
  if (current.active?.quiz?.quiz_id === quizId) return advance(queue, ttl, now);
  return queue.length === current.queue.length ? current : { ...current, queue };
}

// 每次运行最多占用一个气泡位置。用户已关掉的进度不重弹，最终结果仍会送达。
export function presentAction(
  current: Display,
  notice: LocalActionNotice,
  ttl: number,
  now = Date.now(),
): Display {
  const id = 'local-action-' + notice.runId;
  const active = current.active?.id === id;
  const prior = active ? current.active : current.queue.find((item) => item.id === id);
  if (prior?.trigger_type === 'local_action_result' || (!prior && notice.phase === 'progress'))
    return current;
  const finished = notice.phase === 'finished';
  const bubble: Bubble = {
    id,
    content: notice.name + ' · ' + notice.message,
    created_at: finished ? now : (prior?.created_at ?? now),
    trigger_type: finished ? 'local_action_result' : 'local_action_progress',
  };
  if (active) return { ...current, active: bubble };
  if (prior && !finished)
    return { ...current, queue: current.queue.map((item) => (item.id === id ? bubble : item)) };
  const remaining = prior
    ? { ...current, queue: current.queue.filter((item) => item.id !== id) }
    : current;
  return present(remaining, bubble, ttl, now);
}
