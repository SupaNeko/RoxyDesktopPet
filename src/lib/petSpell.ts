import actor from '../assets/pet/spell/actor/animation.json';
import heads from '../assets/pet/spell/actor/heads.json';
import cloud from '../assets/pet/spell/cloud/animation.json';
import scene from '../assets/pet/spell/scene.json';
import { cloudFrame, cloudPose } from './cloudMotion';
import { earAngles } from './earMotion';
import { clipPages, waitUntil } from './petAtlas';
import { attachHead, loadHeads, type HeadPlayback } from './petHead';

const { stage, timing } = scene;
const { width, height, foot, scale, anchor } = stage;
const density = 2;
const left = width / 2 - anchor[0] * scale;
const top = foot - anchor[1] * scale;
export const spellStage = { width, height, inset: height - foot };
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

function sprite(
  ctx: CanvasRenderingContext2D,
  sheet: ImageBitmap,
  clip: typeof actor | typeof cloud,
  index: number,
) {
  const { x, y } = clip.frames[index].sprite;
  const rect = clip.rect;
  ctx.drawImage(sheet, x, y, rect.width, rect.height, rect.x, rect.y, rect.width, rect.height);
}

// 保持原片的 193 个时间戳。两层共用一只时钟，切换头型不会重播，离开站姿时立即释放图集。
export async function playSpell(
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  head: Pick<HeadPlayback, 'style'>,
  begin: () => void,
  publish: (pixels: ImageData) => void,
) {
  signal.throwIfAborted();
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw Error('无法绘制施法动作');
  const foreground = new Map<number, Path2D>();
  for (const group of scene.foreground) {
    const path = new Path2D(group.path);
    for (const i of group.frames) foreground.set(i, path);
  }
  const pages = clipPages('../assets/pet/spell/actor/', signal);
  const sky = clipPages('../assets/pet/spell/cloud/', signal);
  const release = () => {
    pages.releaseExcept();
    sky.releaseExcept();
  };
  signal.addEventListener('abort', release, { once: true });
  try {
    // 首格和云体都可用再交接画布，取资源时仍保留正常呼吸。
    const [clouds] = await Promise.all([
      sky.read(cloud.pages[0]),
      pages.read(actor.pages[0]),
      loadHeads(),
    ]);
    signal.throwIfAborted();
    if ('error' in clouds) throw clouds.error;
    let start = 0;
    let current = -1;
    for (const [i, frame] of actor.frames.entries()) {
      signal.throwIfAborted();
      const page = frame.sprite.page;
      const spec = actor.pages[page];
      const sheet = await pages.read(spec);
      signal.throwIfAborted();
      if ('error' in sheet) throw sheet.error;
      if (current !== page) {
        current = page;
        pages.releaseExcept(spec.file);
        if (actor.pages[page + 1]) void pages.read(actor.pages[page + 1]);
      }
      if (!i) {
        begin();
        canvas.width = width * density;
        canvas.height = height * density;
        canvas.dataset.pose = 'spell';
        canvas.hidden = false;
        ctx.imageSmoothingQuality = 'high';
        start = performance.now();
      }
      const elapsed = frame.startUs / 1000;
      const duration = frame.durationUs / 1000;
      const now = performance.now();
      if (now >= start + elapsed + duration) start = now - elapsed;
      // 飞行时每格再更新一次云的位置，人物仍用本格底片。只裁出界的部分，不做淡出。
      const steps = elapsed >= timing.launch && spellCloud(elapsed) ? 2 : 1;
      for (let step = 0; step < steps; step++) {
        signal.throwIfAborted();
        const ms = elapsed + (step * duration) / steps;
        const puff = spellCloud(ms);
        ctx.save();
        try {
          ctx.scale(density, density);
          ctx.clearRect(0, 0, width, height);
          ctx.translate(left, top);
          ctx.scale(scale, scale);
          sprite(ctx, sheet, actor, i);
          const [x, y, s, angle] = heads.positions[i];
          if (head.style !== 'bare') {
            attachHead(ctx, head.style, [x, y, s, angle], earAngles(ms, ms - timing.react));
            // 法杖在面前经过时，只在标定区内复画同一帧，避免帽檐截断杖身。
            const mask = foreground.get(i);
            if (head.style === 'hat' && mask) {
              ctx.clip(mask);
              sprite(ctx, sheet, actor, i);
            }
          }
        } finally {
          ctx.restore();
        }
        if (puff) {
          ctx.save();
          try {
            ctx.scale(density, density);
            ctx.translate(puff.x, puff.y);
            ctx.scale(puff.ratio, puff.ratio);
            sprite(ctx, clouds, cloud, puff.i);
          } finally {
            ctx.restore();
          }
        }
        canvas.dataset.head = head.style;
        publish(ctx.getImageData(0, 0, canvas.width, canvas.height));
        await waitUntil(start + elapsed + ((step + 1) * duration) / steps, signal);
      }
    }
  } finally {
    signal.removeEventListener('abort', release);
    release();
  }
}
