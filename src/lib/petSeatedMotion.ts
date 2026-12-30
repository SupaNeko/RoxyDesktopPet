import actor from '../assets/pet/siesta/actor/animation.json';
import scene from '../assets/pet/siesta/scene.json';
import type { SeatedAction } from './petPosture';

export type SeatedPhase = 'settle' | 'sleep' | 'startle' | 'rise' | 'stretch';
export interface SeatedFrame {
  index: number;
  phase: SeatedPhase;
  durationUs: number;
}

function frame(index: number, phase: SeatedPhase, speed = 1): SeatedFrame {
  return { index, phase, durationUs: Math.round(actor.frames[index].durationUs / speed) };
}

// 使用左闭右开的原片帧区间，整段只存一套图集。每次出帧前才检查唤醒请求。
export function* seatedTimeline(
  action: SeatedAction,
  wake: AbortSignal,
  still = false,
): Generator<SeatedFrame> {
  const [first, end] = scene.sleep;
  if (still) {
    // 系统减少动态效果下，只在用户手选时显示定格，单击直接回到抱膝帧。
    if (action === 'dozing') {
      while (!wake.aborted) yield { index: first, phase: 'sleep', durationUs: 80_000 };
    } else {
      for (let n = 0; n < 15 && !wake.aborted; n++)
        yield { index: scene.stretchHold, phase: 'stretch', durationUs: 80_000 };
    }
    return;
  }
  if (action === 'stretching') {
    for (let i = scene.stretch[0]; i < scene.stretch[1]; i++) yield frame(i, 'stretch');
    return;
  }

  let next = 0;
  while (next < first && !wake.aborted) yield frame(next++, 'settle');
  while (!wake.aborted) {
    yield frame(next, 'sleep', scene.breathSpeed);
    if (++next === end) next = first;
  }
  if (wake.reason === 'tap' && next >= scene.asleep) {
    for (let i = scene.startle[0]; i < scene.startle[1]; i++) yield frame(i, 'startle');
    return;
  }

  // 刚开始点头时被打断，沿已经播过的姿势回坐，避免突然切到完全睡着的画面。
  for (let i = Math.min(first, next) - 2; i >= 0; i--) yield frame(i, 'rise', scene.riseSpeed);
}
