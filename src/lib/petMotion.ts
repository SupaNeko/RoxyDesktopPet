// 两条独立的时间线。按经过的时间选帧，窗口忙过一阵后不用补播错过的帧。
export const BREATH_FRAMES = 48;
export type LidFrame = 0 | 1 | 2 | 3 | 4;

// 闭眼快，睁眼缓。用非等时帧让完全合眼的姿势也能看清。
const blink = [
  [0, 1],
  [25, 3],
  [55, 4],
  [110, 3],
  [142, 2],
  [177, 1],
  [210, 0],
] as const;

// 坐姿只在眼睑变化时重绘，不需要为静止的身体启动呼吸计时器。
export function blinkTimeline(random = Math.random) {
  let nextBlink = 1400 + random() * 1600;
  let second = false;

  return (ms: number) => {
    let due = Infinity;
    let lid: LidFrame = 0;
    if (ms >= nextBlink + blink[blink.length - 1][0]) {
      second = !second && random() < 0.12;
      nextBlink = ms + (second ? 145 + random() * 90 : 2650 + random() * 3550);
    }
    for (const [offset, pose] of blink) {
      if (ms < nextBlink + offset) {
        due = nextBlink + offset;
        break;
      }
      lid = pose;
    }
    return { lid, due };
  };
}

export function idleTimeline(random = Math.random) {
  const eyes = blinkTimeline(random);
  let start = 0;
  let period = 4200;
  return (ms: number) => {
    if (ms >= start + period) {
      start += period;
      period = 3950 + random() * 850;
      if (ms - start >= period) start = ms;
    }
    const frameMs = period / BREATH_FRAMES;
    const body = Math.floor((ms - start) / frameMs);
    const { lid, due } = eyes(ms);
    return { body, lid, due: Math.min(due, start + (body + 1) * frameMs) };
  };
}

function smooth(t: number) {
  t = Math.max(0, Math.min(1, t));
  return t * t * (3 - 2 * t);
}

// 吸气稍快，呼气后短暂停留。肩先动，头与发梢依次跟随，首尾都回到静止姿势。
export function breathPose(frame: number) {
  const phase = frame / BREATH_FRAMES;
  const lift = (delay: number) => {
    const t = phase - delay;
    return t < 0.38 ? smooth(t / 0.38) : 1 - smooth((t - 0.38) / 0.52);
  };
  return { chest: lift(0), head: lift(0.035), hair: lift(0.09) };
}

// 原图坐标。头部保持刚性，围巾至腰间缓慢展开，独立约束手杖、握杖的手和靴子。
export const ART_WIDTH = 1070;
export const ART_HEIGHT = 1470;
export const HEAD_LIFT = 15;

export function jointWeights(x: number, y: number) {
  const torso = smooth((y - 715) / 85);
  const free = 1 - smooth((x - 680) / 90);
  const body = free * (1 - smooth((y - 805) / 340));
  const left = 1 - smooth((x - 255 + (y - 810) * 0.35) / 65);
  const right = smooth((x - 830) / 42) * smooth((y - 892) / 74);
  const braid = (left + right) * smooth((y - 695) / 360) * (1 - smooth((y - 1250) / 65));
  return {
    head: free * (1 - torso) * (1 - braid),
    chest: body * torso * (1 - braid),
    spread: Math.max(-1, Math.min(1, (x - 525) / 180)),
    braid,
  };
}
