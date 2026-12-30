import stage from '../assets/pet/standing-stage.json';
import { earAngles } from './earMotion';
import { clipPages, sprite, waitUntil, type AtlasPage, type Film } from './petAtlas';
import { attachHead, loadHeads, type HeadPlayback } from './petHead';

const { scale, anchor } = stage;
export const standingStage = { width: stage.width, height: stage.height, inset: stage.height - stage.foot };

export interface StandingFrame {
  index: number;
  durationUs: number;
}

export type StandingPlayer = (
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  head: Pick<HeadPlayback, 'style'>,
  begin: () => void,
  publish: (pixels: ImageData) => void,
) => Promise<void>;

interface StandingScene {
  pose: 'spell' | 'reading' | 'reminder';
  actor: Film;
  positions: number[][];
  frames: Iterable<StandingFrame>;
  viewport?: typeof standingStage;
  presented?: (index: number) => void;
  still?: boolean;
  reactAt?: number;
  reactFrame?: number;
  foreground?: { frames: number[]; path: string }[];
  overlay?: {
    dir: string;
    page: AtlasPage;
    draw(ctx: CanvasRenderingContext2D, sheet: ImageBitmap, ms: number): void;
  };
}

// 时间线只引用帧号，翻页回环复用同一份底片。摆耳计时连续向前，不跟着页码回跳。
export async function playStanding(
  scene: StandingScene,
  ...[canvas, signal, head, begin, publish]: Parameters<StandingPlayer>
) {
  signal.throwIfAborted();
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw Error('无法绘制站立动作');
  const { actor, positions, pose, overlay, frames } = scene;
  const { width, height, inset } = scene.viewport ?? standingStage;
  const density = 2;
  const left = width / 2 - anchor[0] * scale;
  const top = height - inset - anchor[1] * scale;
  const foreground = new Map<number, Path2D>();
  for (const group of scene.foreground ?? []) {
    const path = new Path2D(group.path);
    for (const i of group.frames) foreground.set(i, path);
  }
  const pages = clipPages('../assets/pet/' + pose + '/actor/', signal);
  const extra = overlay && clipPages(overlay.dir, signal);
  const release = () => {
    pages.releaseExcept();
    extra?.releaseExcept();
  };
  const pageAt = (frame: StandingFrame) => actor.frames[frame.index].sprite.page;
  signal.addEventListener('abort', release, { once: true });
  try {
    // 全部首格就绪再交接画布，取资源时仍保留普通呼吸。
    const [layer] = await Promise.all([
      overlay && extra?.read(overlay.page),
      !scene.still && pages.read(actor.pages[0]),
      loadHeads(),
    ]);
    signal.throwIfAborted();
    if (layer && 'error' in layer) throw layer.error;
    let start = 0;
    let elapsedUs = 0;
    let reactAt = scene.reactAt;
    let lastIndex = -1;
    let lastEar = 0;
    // 长阅读只向前看一格，随时可以接收收书请求，不展开数十分钟的时间线。
    const timeline = frames[Symbol.iterator]();
    let next = timeline.next();
    while (!next.done) {
      signal.throwIfAborted();
      const frame = next.value;
      next = timeline.next();
      const page = pageAt(frame);
      const spec = actor.pages[page];
      const sheet = await pages.read(spec);
      signal.throwIfAborted();
      if ('error' in sheet) throw sheet.error;
      if (!next.done && pageAt(next.value) !== page) {
        // 扫读和眨眼会往返同两页，真正需要第三页时再释放不再使用的那张。
        const upcoming = actor.pages[pageAt(next.value)];
        pages.releaseExcept(spec.file, upcoming.file);
        void pages.read(upcoming);
      }
      if (lastIndex === -1) {
        begin();
        canvas.width = Math.round(width * density);
        canvas.height = Math.round(height * density);
        canvas.dataset.pose = pose;
        canvas.hidden = false;
        ctx.imageSmoothingQuality = 'high';
        start = performance.now();
      }
      const ms = elapsedUs / 1000;
      elapsedUs += frame.durationUs;
      const now = performance.now();
      if (now >= start + elapsedUs / 1000) start = now - ms;
      if (frame.index === scene.reactFrame) reactAt = ms;
      const angles = scene.still
        ? { left: 0, right: 0 }
        : earAngles(ms, reactAt === undefined ? Infinity : ms - reactAt);
      // 保持同一格时只在换头或耳朵确实转动时重画，避免反复读回整张画布、发送相同的命中轮廓。
      if (!overlay && frame.index === lastIndex && head.style === canvas.dataset.head &&
          (head.style !== 'cat' || angles.left === lastEar)) {
        await waitUntil(start + elapsedUs / 1000, signal);
        continue;
      }
      lastIndex = frame.index;
      lastEar = angles.left;
      ctx.save();
      try {
        ctx.scale(density, density);
        ctx.clearRect(0, 0, width, height);
        ctx.save();
        try {
          ctx.translate(left, top);
          ctx.scale(scale, scale);
          sprite(ctx, sheet, actor, frame.index);
          if (head.style !== 'bare') {
            const [x, y, s, angle] = positions[frame.index];
            attachHead(ctx, head.style, [x, y, s, angle], angles);
            const mask = foreground.get(frame.index);
            if (head.style === 'hat' && mask) {
              ctx.clip(mask);
              sprite(ctx, sheet, actor, frame.index);
            }
          }
        } finally {
          ctx.restore();
        }
        if (layer) overlay?.draw(ctx, layer, ms);
      } finally {
        ctx.restore();
      }
      canvas.dataset.head = head.style;
      publish(ctx.getImageData(0, 0, canvas.width, canvas.height));
      scene.presented?.(frame.index);
      await waitUntil(start + elapsedUs / 1000, signal);
    }
  } finally {
    signal.removeEventListener('abort', release);
    release();
  }
}
