import actor from '../assets/pet/reminder/actor/animation.json';
import heads from '../assets/pet/reminder/actor/heads.json';
import scene from '../assets/pet/reminder/scene.json';
import { playStanding, type StandingPlayer } from './petStanding';

export const reminderDuration = actor.durationUs / 1000;
export const reminderStage = scene.stage;
export type Reveal = (progress: number) => void;

const frames = actor.frames.map(({ durationUs }, index) => ({ index, durationUs }));
const { arrive, sweep } = scene;
const left = sweep[0][1];
const right = sweep[sweep.length - 1][1];

// 杖头先到左侧才显形。标记为 [原片帧号, 蓝宝石横坐标]，去掉停顿时的轻微回摆。
// 按已画完的帧推进，换页时即使解码慢了一拍，右轴也不会抢先滑走。
export function reminderProgress(frame: number) {
  if (frame < arrive) return null;
  if (frame <= sweep[0][0]) return 0;
  for (let i = 1; i < sweep.length; i++) {
    const [end, x] = sweep[i];
    if (frame > end) continue;
    const [start, prev] = sweep[i - 1];
    const tip = prev + (x - prev) * ((frame - start) / (end - start));
    return (tip - left) / (right - left);
  }
  return 1;
}

export function reminderPlayer(reveal: Reveal): StandingPlayer {
  return (...args) => playStanding({
    pose: 'reminder',
    actor,
    positions: heads.positions,
    frames,
    viewport: reminderStage,
    foreground: scene.foreground,
    reactFrame: arrive,
    presented(index) {
      const progress = reminderProgress(index);
      if (progress !== null) reveal(progress);
    },
  }, ...args);
}
