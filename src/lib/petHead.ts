import kit from '../assets/pet/heads/kit.json';
import { earTimeline, type earAngles, type EarDirection } from './earMotion';
import { ART_HEIGHT, ART_WIDTH, HEAD_LIFT, breathPose } from './petMotion';
import type { PetHead } from './types';

export const headLabels = { hat: '帽子', cat: '猫耳', bare: '无帽' } satisfies Record<
  PetHead,
  string
>;
const heads = Object.keys(headLabels) as PetHead[];
export const nextHead = (current: PetHead) => heads[(heads.indexOf(current) + 1) % heads.length];

// 双眼中点、相对原立绘的倍率和转角。换图集、换动作时只改变这个坐标系。
export type HeadPosition = readonly [x: number, y: number, scale: number, angle: number];
type Angles = ReturnType<typeof earAngles>;
const still = { left: 0, right: 0 };
const cx = 520,
  cy = 624.5;
const sources = import.meta.glob<string>('../assets/pet/heads/*.png', {
  eager: true,
  query: '?url',
  import: 'default',
});
type Part = 'clear' | 'hair' | 'left' | 'right' | 'front' | 'back';
const parts: Partial<Record<Part, HTMLImageElement>> = {};
let loading: Promise<void> | undefined;

export function loadHeads() {
  if (!loading) {
    const names: Part[] = ['clear', 'hair', 'left', 'right', 'front', 'back'];
    loading = Promise.all(
      names.map(async (name) => {
        const image = new Image();
        image.src = sources['../assets/pet/heads/' + name + '.png'];
        await image.decode();
        parts[name] = image;
      }),
    )
      .then(() => {})
      .catch((error) => {
        loading = undefined;
        throw error;
      });
  }
  return loading;
}

// 用原尺寸的差分替换帽子，之后才缩放。表情、衣服和法杖继续取自当前立绘。
export function barePortrait(image: HTMLImageElement) {
  const canvas = document.createElement('canvas');
  canvas.width = ART_WIDTH;
  canvas.height = ART_HEIGHT;
  const ctx = canvas.getContext('2d')!;
  ctx.drawImage(image, 0, 0);
  ctx.globalCompositeOperation = 'destination-out';
  ctx.drawImage(parts.clear!, kit.clear[0], kit.clear[1]);
  ctx.globalCompositeOperation = 'source-over';
  ctx.drawImage(parts.hair!, kit.hair[0], kit.hair[1]);
  return canvas;
}

export function standingHead(width: number, height: number, body: number): HeadPosition {
  const s = height / ART_HEIGHT;
  return [(cx * width) / ART_WIDTH, (cy - breathPose(body).head * HEAD_LIFT) * s, s, 0];
}

// 耳根藏在头发后。先按脚底坐标系裁到栏沿，再应用头部旋转，不能随转头改变裁切线。
export function attachHead(
  ctx: CanvasRenderingContext2D,
  style: 'cat' | 'hat',
  [x, y, scale, angle]: HeadPosition,
  angles: Angles = still,
  clipY?: number,
) {
  ctx.save();
  if (clipY !== undefined) {
    ctx.beginPath();
    ctx.rect(0, 0, ctx.canvas.width, clipY);
    ctx.clip();
  }
  ctx.imageSmoothingQuality = 'high';
  ctx.globalCompositeOperation = 'destination-over';
  ctx.translate(x, y);
  ctx.rotate(angle);
  if (style === 'cat') {
    ctx.scale(scale, scale);
    ctx.translate(-cx, -cy);
    for (const side of ['left', 'right'] as const) {
      const { pivot, offset } = kit.ears[side === 'left' ? 0 : 1];
      ctx.save();
      ctx.translate(pivot[0], pivot[1]);
      ctx.rotate((angles[side] * Math.PI) / 180);
      ctx.drawImage(parts[side]!, offset[0] - pivot[0], offset[1] - pivot[1]);
      ctx.restore();
    }
  } else {
    const { at, back, front } = kit.hat;
    ctx.scale(scale / at[2], scale / at[2]);
    ctx.rotate(-at[3]);
    ctx.translate(-at[0], -at[1]);
    ctx.drawImage(parts.back!, back[0], back[1]);
    ctx.globalCompositeOperation = 'source-over';
    ctx.drawImage(parts.front!, front[0], front[1]);
  }
  ctx.restore();
}

export interface HeadPlayback {
  readonly style: PetHead;
  clear?: () => void;
  sampleEars?: () => Angles;
  // 只有播放两套旧底片的动作需要提前读取另一页。
  prepare?: (next: PetHead) => Promise<void>;
  present(pixels: ImageData, position: HeadPosition | null, clipY?: number, addHat?: boolean): void;
}

// 只保留一张不含耳朵的当前画面（含眼睑和嘴型）。摆耳补画时不会重启动作、重复解码或留影。
export function headLayer(
  canvas: HTMLCanvasElement,
  reduced: MediaQueryList,
  publish: (pixels: ImageData) => void,
) {
  const clock = earTimeline();
  let style: PetHead = 'hat';
  let current: { pixels: ImageData; position: HeadPosition; clipY?: number } | undefined;
  let timer = 0;
  let version = 0;
  const quiet = () => document.hidden || reduced.matches;

  function clear() {
    clearTimeout(timer);
    current = undefined;
  }
  function paint(restore = true) {
    if (!current) return;
    const { pixels, position, clipY } = current;
    const ctx = canvas.getContext('2d')!;
    if (restore) ctx.putImageData(pixels, 0, 0);
    const sample = clock.sample(performance.now());
    if (style !== 'bare') attachHead(ctx, style, position, quiet() ? still : sample, clipY);
    publish(ctx.getImageData(0, 0, canvas.width, canvas.height));
    if (style === 'cat' && !quiet()) timer = window.setTimeout(paint, sample.interval);
  }
  function twitch(direction: EarDirection = 'out') {
    if (style !== 'cat' || quiet()) return;
    clock.twitch(performance.now(), direction);
    clearTimeout(timer);
    paint();
  }
  const layer = {
    prepare: undefined as HeadPlayback['prepare'],
    get style() {
      return style;
    },
    async select(next: PetHead) {
      const request = ++version;
      if (next === style) return false;
      if (next !== 'hat') await loadHeads();
      if (request !== version) return false;
      if (layer.prepare) await layer.prepare(next);
      if (request !== version) return false;
      clear();
      style = next;
      if (next === 'cat') clock.twitch(performance.now());
      return true;
    },
    present(pixels: ImageData, position: HeadPosition | null, clipY?: number, addHat = false) {
      clear();
      canvas.dataset.head = style;
      if (!position || style === 'bare' || (style === 'hat' && !addHat)) {
        publish(pixels);
        return;
      }
      current = { pixels, position, clipY };
      paint(false);
    },
    twitch,
    sampleEars: () => quiet() ? still : clock.sample(performance.now()),
    clear,
    dispose() {
      ++version;
      layer.prepare = undefined;
      clear();
    },
  };
  return layer;
}
