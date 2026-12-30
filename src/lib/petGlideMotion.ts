import { glide as rules } from '../assets/pet/posture.json';

export type BraidPose = { root: number; ribbon: number; end: number };
export interface GlidePose {
  direction: -1 | 1;
  blink: number;
  blinkR: number;
  look: number;
  lookY: number;
  tilt: number;
  y: number;
  stem: number;
  tip: number;
  left: BraidPose;
  right: BraidPose;
}

function ease(t: number) {
  t = Math.min(1, Math.max(0, t));
  return t * t * (3 - 2 * t);
}

// 以固定上限的小步积分，后台恢复时不追赶错过的时间。
function spring(hz: number, damping: number) {
  const w = 2 * Math.PI * hz;
  let x = 0,
    v = 0;
  return (target: number, dt: number) => {
    const steps = Math.ceil(dt * 120);
    for (let i = 0; i < steps; i++) {
      v += ((w * w * (target - x) - 2 * damping * w * v) * dt) / steps;
      x += (v * dt) / steps;
    }
    return x;
  };
}

function plait(side: number) {
  const root = spring(1.27 + side * 0.06, 0.57);
  const bow = spring(1.57 + side * 0.15, 0.55);
  const end = spring(1.9, 0.49);
  return (t: number, dt: number, breath: number, drag: number, nod: number): BraidPose => {
    const a = root(
      0.42 * breath + 0.29 * Math.sin(t * 2.3 + side * 1.6) + side * drag + 0.34 * nod,
      dt,
    );
    const b = bow(a + 0.17 * Math.sin(t * 3.35 + side), dt);
    return { root: a, ribbon: b, end: end(b + 0.14 * Math.sin(t * 3.98 + side * 0.84), dt) };
  };
}

// 动作时钟与行走时钟分离。关闭移动、悬停或聊天只会停步，眼睛与两条辫子继续活动。
export function glideMotion(random: () => number = Math.random) {
  const pick = ([a, b]: number[]) => a + (b - a) * random();
  const stem = spring(1.1, 0.57),
    tip = spring(1.27, 0.55);
  const left = plait(-1),
    right = plait(1);
  const nod = spring(2.2, 0.68),
    lean = spring(0.96, 0.83);
  let direction: -1 | 1 = random() < 0.5 ? -1 : 1;
  let flipped = false;
  let state: 'moving' | 'waiting' | 'turning' = 'moving';
  let t = 0,
    elapsed = 0,
    fraction = 0,
    resume = 0,
    velocity = 0;
  let legs = Math.round(pick(rules.legsBeforeTurn));
  let duration = pick(rules.moveSeconds),
    speed = pick(rules.speedPxPerSecond);
  let blinkAt = pick(rules.blinkSeconds),
    length = 0.41;

  function pause(turn: boolean) {
    state = 'waiting';
    elapsed = fraction = 0;
    duration = pick(rules.pauseSeconds);
    if (turn) legs = 0;
  }
  function move() {
    state = 'moving';
    elapsed = fraction = 0;
    duration = pick(rules.moveSeconds);
    speed = pick(rules.speedPxPerSecond);
  }
  function advance(ms: number, allow: boolean, dpi: number) {
    const dt = Math.min(0.1, Math.max(0, ms / 1000));
    t += dt;
    let turn = 0,
      delta = 0,
      rate = 0;
    if (allow || state === 'turning') {
      elapsed += dt;
      resume += dt;
      if (state === 'moving') {
        const ramp = ease(Math.min(elapsed, resume, duration - elapsed) / 0.9);
        rate = speed * ramp * (0.92 + 0.08 * Math.sin(t * 1.58));
        fraction += rate * dt * dpi;
        delta = direction * Math.min(3, Math.floor(fraction));
        fraction -= Math.floor(fraction);
        if (elapsed >= duration) pause(--legs <= 0);
      } else if (state === 'waiting') {
        if (elapsed >= duration) {
          if (legs > 0) move();
          else {
            state = 'turning';
            flipped = false;
            elapsed = 0;
            duration = rules.turnMs / 1000;
            blinkAt = t + duration + pick(rules.blinkSeconds);
          }
        }
      } else {
        const u = elapsed / duration;
        // 在停稳且眼睑合拢的那一拍镜像，换向后才允许迈出下一步。
        if (u >= 0.5 && !flipped) {
          direction = direction === 1 ? -1 : 1;
          flipped = true;
        }
        turn = ease((u - 0.21) / 0.2) - ease((u - 0.59) / 0.3);
        if (u >= 1) {
          legs = Math.round(pick(rules.legsBeforeTurn));
          move();
        }
      }
    } else {
      resume = fraction = 0;
    }
    if (t > blinkAt + length) {
      blinkAt = t + pick(rules.blinkSeconds);
      length = 0.35 + 0.16 * random();
    }
    const lid = (lag: number) => {
      const u = (t - blinkAt - lag) / length;
      return Math.max(turn, ease(u / 0.29) - ease((u - 0.47) / 0.53));
    };
    const blink = lid(0);
    const down = nod(blink, dt);
    const breath = 0.8 * Math.sin(t * 1.46 + 0.5) + 0.2 * Math.sin(t * 2.07 + 2);
    const v = rate / rules.speedPxPerSecond[1];
    const accel = Math.max(-2, Math.min(2, (v - velocity) / Math.max(dt, 0.001)));
    velocity = v;
    const bend = stem(
      0.56 * breath + 0.19 * Math.sin(t * 2.94 - 0.74) - 0.29 * v + 0.18 * accel + 0.52 * down,
      dt,
    );
    const drag = -0.28 * v + 0.35 * accel;
    const pose: GlidePose = {
      direction,
      blink,
      blinkR: lid(0.007),
      look: 0.04 + 0.36 * (1 - v) + 0.045 * Math.sin(t * 1.87),
      lookY: 1.7 * Math.sin(t * 1.47 + 0.6) + 0.62 * Math.sin(t * 2.73) - 3 * (1 - v),
      y: 5.4 * breath + 3.7 * down + 1.2 * Math.sin(t * 2.72) + 6 * turn,
      tilt: -0.0085 * lean(v, dt) + 0.0032 * Math.sin(t * 1.27 + 0.45),
      stem: bend,
      tip: tip(
        0.88 * bend + 0.28 * Math.sin(t * 2.31 + 0.25) + 0.19 * Math.sin(t * 3.56 + 0.9),
        dt,
      ),
      left: left(t, dt, breath, drag, down),
      right: right(t, dt, breath, drag, down),
    };
    return { pose, delta };
  }
  return { advance, edge: () => pause(true) };
}
