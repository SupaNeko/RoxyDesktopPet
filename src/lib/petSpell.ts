import actor from '../assets/pet/spell/actor/animation.json';
import heads from '../assets/pet/spell/actor/heads.json';
import cloud from '../assets/pet/spell/cloud/animation.json';
import scene from '../assets/pet/spell/scene.json';
import { cloudFrame, cloudPose } from './cloudMotion';
import { sprite } from './petAtlas';
import { playStanding, standingStage, type StandingFrame, type StandingPlayer } from './petStanding';

const { timing } = scene;
const { width } = standingStage;
export const spellDuration = actor.durationUs / 1000;

// 人物的眼睛、脚底和杖尖都在原片坐标系里，云层独立使用桌面逻辑像素。
export function spellCloud(ms: number) {
  const { x, y, time } = cloudPose(ms, timing);
  const i = cloudFrame(time, cloud.segments.rolling[0]);
  const ratio = timing.size / cloud.scale;
  const dx = x - cloud.anchor.x * ratio;
  if (i < 0 || dx + cloud.rect.x * ratio >= width) return null;
  return { i, x: dx, y: y - cloud.anchor.y * ratio, ratio };
}

// 云飞离时在同一格底片上多绘制一次云，保持 193 格人物原片的实际时长。
const frames: StandingFrame[] = [];
for (const [index, frame] of actor.frames.entries()) {
  const ms = frame.startUs / 1000;
  const steps = ms >= timing.launch && spellCloud(ms) ? 2 : 1;
  for (let i = 0; i < steps; i++) frames.push({ index, durationUs: frame.durationUs / steps });
}

export const playSpell: StandingPlayer = (...args) =>
  playStanding(
    {
      pose: 'spell',
      actor,
      positions: heads.positions,
      frames,
      foreground: scene.foreground,
      reactAt: timing.react,
      overlay: {
        dir: '../assets/pet/spell/cloud/',
        page: cloud.pages[0],
        draw(ctx, sheet, ms) {
          const puff = spellCloud(ms);
          if (!puff) return;
          ctx.translate(puff.x, puff.y);
          ctx.scale(puff.ratio, puff.ratio);
          sprite(ctx, sheet, cloud, puff.i);
        },
      },
    },
    ...args,
  );
