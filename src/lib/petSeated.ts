import actor from '../assets/pet/siesta/actor/animation.json';
import heads from '../assets/pet/siesta/actor/heads.json';
import hatUrl from '../assets/pet/siesta/hat.png';
import scene from '../assets/pet/siesta/scene.json';
import { petStage } from './petClip';
import { attachHead, loadHeads, type HeadPlayback } from './petHead';
import { clipPages, sprite, waitUntil } from './petAtlas';
import { BREATH_FRAMES, breathPose } from './petMotion';
import type { SeatedAction } from './petPosture';
import { seatedTimeline, type SeatedFrame } from './petSeatedMotion';

export const seatedDuration = actor.durationUs / 1000;
const folder = '../assets/pet/siesta/actor/';

// 坐下末帧的帽尖和站姿不同。这张小图上下两半分别是帽冠与前檐、后檐。
function drawHat(ctx: CanvasRenderingContext2D, hat: HTMLImageElement, point: number[]) {
  const [x, y, scale, angle] = point;
  const { at, offset } = scene.hat;
  const w = hat.naturalWidth;
  const h = hat.naturalHeight / 2;
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(angle - at[3]);
  ctx.scale(scale / at[2], scale / at[2]);
  ctx.translate(offset[0] - at[0], offset[1] - at[1]);
  ctx.globalCompositeOperation = 'destination-over';
  ctx.drawImage(hat, 0, h, w, h, 0, 0, w, h);
  ctx.globalCompositeOperation = 'source-over';
  ctx.drawImage(hat, 0, 0, w, h, 0, 0, w, h);
  ctx.restore();
}

interface SeatedSample extends SeatedFrame {
  action: SeatedAction;
  sheet: ImageBitmap;
  hat: HTMLImageElement;
  still: boolean;
}

// 播放器只提供当下的一帧。画布在绘制时读取最新头型，换头不重设时间线。
export function seatedCanvas(
  canvas: HTMLCanvasElement,
  head: HeadPlayback,
  begin: () => void,
  publish?: (pixels: ImageData) => void,
) {
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw Error('无法绘制坐姿动作');
  const foreground = new Map<number, Path2D>();
  for (const {
    frames: [start, end],
    path,
  } of scene.foreground) {
    const shape = new Path2D(path);
    for (let i = start; i < end; i++) foreground.set(i, shape);
  }
  const [first, end] = scene.sleep;
  let previous = -1;
  return ({ action, index, phase, sheet, hat, still }: SeatedSample) => {
    if (previous < 0) {
      begin();
      canvas.dataset.pose = action;
    }
    canvas.dataset.phase = phase;
    if (previous === index && head.style === canvas.dataset.head) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.save();
    try {
      ctx.imageSmoothingQuality = 'high';
      ctx.translate(petStage.anchorX, petStage.anchorY);
      // 闭眼停格沿用站姿的吸气、呼气节奏。脚底不动，头与饰品在同一坐标系内起伏。
      if (phase === 'sleep' && !still) {
        const { head: lift } = breathPose(((index - first) * BREATH_FRAMES) / (end - first));
        ctx.scale(1, 1 + lift * scene.breathLift);
      }
      ctx.translate(-actor.anchor.x, -actor.anchor.y);
      sprite(ctx, sheet, actor, index);
      const point = heads.positions[index];
      if (head.style === 'cat') {
        const angles = still ? undefined : head.sampleEars?.();
        attachHead(ctx, 'cat', [point[0], point[1], point[2], point[3]], angles);
      } else if (head.style === 'hat') {
        drawHat(ctx, hat, point);
        // 画面左侧的拳头抬过前檐时，使用同一帧的袖口和手指盖回帽檐上方。
        const mask = foreground.get(index);
        if (mask) {
          ctx.clip(mask);
          sprite(ctx, sheet, actor, index);
        }
      }
    } finally {
      ctx.restore();
    }
    previous = index;
    canvas.dataset.head = head.style;
    publish?.(ctx.getImageData(0, 0, canvas.width, canvas.height));
  };
}

export async function playSeated(
  action: SeatedAction,
  signal: AbortSignal,
  wake: AbortSignal,
  still: boolean,
  paint: (sample: SeatedSample) => void,
) {
  signal.throwIfAborted();
  const frames = seatedTimeline(action, wake, still);
  let current = frames.next();
  if (current.done) return;
  const hat = new Image();
  hat.src = hatUrl;
  const pages = clipPages(folder, signal);
  const release = () => pages.releaseExcept();
  signal.addEventListener('abort', release, { once: true });
  const pageAt = (i: number) => actor.pages[actor.frames[i].sprite.page];
  try {
    await Promise.all([loadHeads(), hat.decode(), pages.read(pageAt(current.value.index))]);
    let deadline = performance.now();
    while (!current.done) {
      signal.throwIfAborted();
      const { index, durationUs, phase } = current.value;
      const spec = pageAt(index);
      const sheet = await pages.read(spec);
      signal.throwIfAborted();
      if ('error' in sheet) throw sheet.error;
      paint({ ...current.value, action, sheet, hat, still });
      // 只在临近页尾时预读。睡眠段保持可随时点醒，不把几分钟的循环铺成数组。
      const ahead = phase === 'rise' ? index - 4 : index + 4;
      const next = still
        ? spec
        : phase === 'sleep'
          ? pageAt(scene.startle[0])
          : pageAt(Math.max(0, Math.min(ahead, actor.frames.length - 1)));
      pages.releaseExcept(spec.file, next.file);
      if (next.file !== spec.file) void pages.read(next);
      const now = performance.now();
      const duration = durationUs / 1000;
      if (now >= deadline + duration) deadline = now;
      deadline += duration;
      await waitUntil(deadline, signal);
      current = frames.next();
    }
  } finally {
    signal.removeEventListener('abort', release);
    release();
  }
}
