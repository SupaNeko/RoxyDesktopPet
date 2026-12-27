const due = new Intl.DateTimeFormat('zh-CN', {
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});
const day = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric',
  month: 'long',
  day: 'numeric',
  weekday: 'short',
});
const time = new Intl.DateTimeFormat('zh-CN', {
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});
export const formatDue = (ts: number) => due.format(ts);
export const formatDay = (ts: number) => day.format(ts);
export const formatTime = (ts: number) => time.format(ts);
export const sameDay = (a: number, b: number) =>
  new Date(a).toDateString() === new Date(b).toDateString();

export const formatRepeat = (minutes: number) =>
  minutes % 1440 === 0
    ? `每 ${minutes / 1440} 天`
    : minutes % 60 === 0
      ? `每 ${minutes / 60} 小时`
      : `每 ${minutes} 分钟`;

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
