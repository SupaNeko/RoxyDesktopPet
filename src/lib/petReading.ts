import rules from '../assets/pet/posture.json';
import actor from '../assets/pet/reading/actor/animation.json';
import heads from '../assets/pet/reading/actor/heads.json';
import scene from '../assets/pet/reading/scene.json';
import { playStanding, type StandingFrame, type StandingPlayer } from './petStanding';

const { scansPerPage, pauseMs } = rules.reading;
const [first, end] = scene.loop;
const [scanStart, scanEnd] = scene.scan;
const frame = (index: number): StandingFrame => ({ index, durationUs: actor.frames[index].durationUs });
const canClose = (index: number) => scene.rests.some(([a, b]) => a <= index && index < b);

// 只在书稳、眼睛睁开时接收书段。翻到一半先让纸页落下，已经开始收书就不再响应重复请求。
export function* readingTimeline(finish: AbortSignal, random = Math.random): Generator<StandingFrame> {
  reading: for (let i = 0; ; i = i + 1 === end ? first : i + 1) {
    if (finish.aborted) {
      if (i < scene.takeStaffAway) return;
      if (canClose(i)) break;
    }
    yield frame(i);
    if (!scene.pauseAfter.includes(i)) continue;
    // 每页停留期间复用原片里的扫读、眨眼，不重复拿书或快进翻页。
    const scans = scansPerPage[0] + Math.floor(random() * (scansPerPage[1] - scansPerPage[0] + 1));
    for (let n = 0; n < scans; n++) {
      const pause = pauseMs[0] + (pauseMs[1] - pauseMs[0]) * random();
      // 小段等待让换头、收书、猫耳摆动能及时响应。相同底片由播放器跳过重绘。
      const hold = frame(n === 0 ? i : scanEnd - 1);
      for (let ms = 0; ms < pause; ms += 50) {
        if (finish.aborted) break reading;
        yield { index: hold.index, durationUs: Math.round(Math.min(50, pause - ms) * 1000) };
      }
      for (let j = scanStart; j < scanEnd; j++) {
        if (finish.aborted && canClose(j)) break reading;
        yield frame(j);
      }
    }
  }
  for (let i = end; i < actor.frames.length; i++) yield frame(i);
}

// 系统减少动态效果时仍可手动看书。静帧只在头饰变化时重绘。
function* stillReading(finish: AbortSignal): Generator<StandingFrame> {
  while (!finish.aborted) yield { index: scene.pauseAfter[0], durationUs: 100_000 };
}

export function readingPlayer(finish: AbortSignal, still = false): StandingPlayer {
  return (...args) => playStanding(
    {
      pose: 'reading',
      actor,
      positions: heads.positions,
      foreground: scene.foreground,
      frames: still ? stillReading(finish) : readingTimeline(finish),
      still,
      reactFrame: scene.lookUp,
    },
    ...args,
  );
}
