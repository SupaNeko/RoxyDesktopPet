import type { UsageSummary } from './types';
export const categoryLabels: Record<string, string> = {
  chat: 'AI 对话',
  agent: '代理任务',
  observer: '记忆整理',
};
const empty = (category: string): UsageSummary => ({
  category,
  calls_today: 0,
  prompt_today: 0,
  completion_today: 0,
  calls_total: 0,
  prompt_total: 0,
  completion_total: 0,
});

// 未来增加的模型消费类别也要纳入合计。语音识别按次计费，单列展示。
export function summarizeUsage(stats: UsageSummary[]) {
  const byCategory = new Map(stats.map((row) => [row.category, row]));
  const categories = new Set([...Object.keys(categoryLabels), ...byCategory.keys()]);
  categories.delete('asr');
  const rows = [...categories].map((category) => byCategory.get(category) ?? empty(category));
  const total = empty('total');
  for (const row of rows) {
    total.calls_today += row.calls_today;
    total.prompt_today += row.prompt_today;
    total.completion_today += row.completion_today;
    total.calls_total += row.calls_total;
    total.prompt_total += row.prompt_total;
    total.completion_total += row.completion_total;
  }
  return { rows, total, asr: byCategory.get('asr') };
}
