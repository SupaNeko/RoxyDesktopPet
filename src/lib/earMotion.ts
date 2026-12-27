// 两耳共用一个开合角，正数向外张、负数向内收。休息时停在原画姿势，耳根只跟随头部。
export type EarDirection = 'out' | 'in';
const idle = [
  [0, 0],
  [800, 0],
  [1320, 4],
  [1540, 4],
  [2130, 0],
  [4050, 0],
  [4490, -3.5],
  [4710, -3.5],
  [5260, 0],
  [7200, 0],
] as const;
const period = idle[idle.length - 1][0];
const reach = 96;
const release = 180;
const duration = 360;

function blend(from: number, to: number, t: number) {
  return from + (to - from) * t * t * (3 - 2 * t);
}

function relaxed(ms: number) {
  const time = ((ms % period) + period) % period;
  for (let i = 1; i < idle.length; i++) {
    const [end, to] = idle[i];
    if (time >= end) continue;
    const [start, from] = idle[i - 1];
    return {
      angle: blend(from, to, (time - start) / (end - start)),
      interval: from === to ? end - time : Math.min(50, end - time),
    };
  }
  return { angle: 0, interval: 50 };
}

// 快摆只做一次转动、停顿和复位。两端采样待机角，动作中途不会叠加轻摆或越过目标角。
export function earAngles(ms: number, sinceFlick = Infinity, direction: EarDirection = 'out') {
  let angle: number;
  if (sinceFlick < 0 || sinceFlick >= duration) {
    angle = relaxed(ms).angle;
  } else {
    const start = ms - sinceFlick;
    const peak = direction === 'out' ? 15 : -12;
    if (sinceFlick < reach) angle = blend(relaxed(start).angle, peak, sinceFlick / reach);
    else if (sinceFlick < release) angle = peak;
    else
      angle = blend(
        peak,
        relaxed(start + duration).angle,
        (sinceFlick - release) / (duration - release),
      );
  }
  return { left: -angle, right: angle };
}

export function earTimeline(random = Math.random) {
  let start = -Infinity;
  let next = Infinity;
  let direction: EarDirection = 'out';
  function twitch(now: number, toward: EarDirection = 'out') {
    if (now - start < duration) return;
    start = now;
    direction = toward;
    next = now + 10_000 + 12_000 * random();
  }
  return {
    twitch,
    sample(now: number) {
      if (now >= next) twitch(now, random() < 0.5 ? 'out' : 'in');
      const elapsed = now - start;
      return {
        ...earAngles(now, elapsed, direction),
        interval: elapsed < duration ? 1000 / 60 : Math.min(next - now, relaxed(now).interval),
      };
    },
  };
}
