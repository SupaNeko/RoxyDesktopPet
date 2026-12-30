import { clipPages, decodePage, waitUntil, type AtlasPage } from './petAtlas';
import { drawSeatedLids } from './petBlink';
import { loadHeads, type HeadPlayback, type HeadPosition } from './petHead';
import type { LidFrame } from './petMotion';
import type { Transition } from './petPosture';
import rules from '../assets/pet/posture.json';

type Segment = 'enter' | 'idle' | 'raise' | 'talk' | 'watch' | 'lower';
interface Clip {
  anchor: { x: number; y: number };
  rect: { x: number; y: number; width: number; height: number };
  pages: AtlasPage[];
  frames: {
    startUs: number;
    durationUs: number;
    sprite: { page: number; x: number; y: number };
  }[];
  segments?: Record<Segment, number[]>;
}

interface HeadTrack {
  positions: (HeadPosition | null)[];
  // 旧动作已经绘入帽子，另存无帽图集。新动作默认就是无帽底片，只需 positions。
  alternate?: string[];
  clipY?: number;
  bounds?: Clip['rect'];
}

const tracks = import.meta.glob<HeadTrack>('../assets/pet/*/heads.json', {
  eager: true,
  import: 'default',
});

const manifests = import.meta.glob<Clip>('../assets/pet/*/animation.json', {
  eager: true,
  import: 'default',
});
const folder = (name: string) => '../assets/pet/' + name + '/';
const lookup = (name: string) => manifests[folder(name) + 'animation.json'];

// 所有动作共用脚底坐标系。起身抬杖需要头顶留白，探头的指尖最多在锚点下方 9 像素。
const clips = Object.entries(manifests).map(([path, clip]) => ({
  anchor: clip.anchor,
  rect: tracks[path.replace('animation.json', 'heads.json')]?.bounds ?? clip.rect,
}));
const half = Math.max(
  ...clips.map(({ rect, anchor }) => Math.max(anchor.x - rect.x, rect.x + rect.width - anchor.x)),
);
const base = Math.max(...clips.map(({ rect, anchor }) => anchor.y - rect.y));
const overhang = Math.max(...clips.map(({ rect, anchor }) => rect.y + rect.height - anchor.y));
const width = half * 2;
const height = base + overhang;
const ratio = 198 / 511; // 站姿从法杖顶端到鞋底高 511 像素。
const peek = lookup(rules.transitions.peeking.clip);
const peekBounds =
  tracks[folder(rules.transitions.peeking.clip) + 'heads.json']?.bounds ?? peek.rect;
export const petStage = {
  anchorX: half,
  anchorY: base,
  ratio,
  width: width * ratio,
  height: height * ratio,
  standingHeight: 198,
  inset: overhang * ratio,
  peekHeight: (peek.anchor.y - peekBounds.y) * ratio,
};

export function clipOrigin({ rect, anchor }: Pick<Clip, 'rect' | 'anchor'>) {
  return { x: half + rect.x - anchor.x, y: base + rect.y - anchor.y };
}

function checkClip(clip: Clip, speed: number) {
  if (!clip?.frames.length || !clip.pages.length || !Number.isFinite(speed) || speed <= 0)
    throw Error('动作清单或速度无效');
  const origin = clipOrigin(clip);
  if (
    origin.x < 0 ||
    origin.y < 0 ||
    origin.x + clip.rect.width > width ||
    origin.y + clip.rect.height > height
  )
    throw Error('动作超出画布范围');
  let time = 0;
  for (const {
    sprite: { page, x, y },
    startUs,
    durationUs,
  } of clip.frames) {
    const sheet = clip.pages[page];
    if (
      !sheet ||
      x < 0 ||
      y < 0 ||
      x + clip.rect.width > sheet.width ||
      y + clip.rect.height > sheet.height
    )
      throw Error('动作图块超出图集范围');
    if (startUs !== time || !(durationUs > 0)) throw Error('动作帧时间不连续');
    time += durationUs;
  }
}

// 从坐稳的实际画面下沉。只把任务栏上方的行复制回原位画布，整段都不移动窗口和脚底。
export async function sinkSeated(
  ctx: CanvasRenderingContext2D,
  signal: AbortSignal,
  reduced: Pick<MediaQueryList, 'matches'>,
  publish: (pixels: ImageData) => void,
) {
  if (reduced.matches) return;
  const seated = ctx.getImageData(0, 0, width, height);
  const start = performance.now();
  for (;;) {
    signal.throwIfAborted();
    if (reduced.matches) return;
    const t = Math.min(1, (performance.now() - start) / rules.peek.sinkMs);
    const offset = Math.round(base * t * t);
    ctx.clearRect(0, 0, width, height);
    if (offset < base) ctx.putImageData(seated, 0, offset, 0, 0, width, base - offset);
    publish(ctx.getImageData(0, 0, width, height));
    if (t >= 1) return;
    const next = Math.floor(((performance.now() - start) * 60) / 1000) + 1;
    await waitUntil(start + (next * 1000) / 60, signal);
  }
}

// 每个播放器拥有自己的解码页，不能让旧动作释放新动作正在使用的资源。
export function clipPlayer(
  { clip: name, speed }: Transition,
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  reduced: Pick<MediaQueryList, 'matches'>,
  begin: (ctx: CanvasRenderingContext2D) => void | Promise<void>,
  publish: (pixels: ImageData) => void,
  head?: HeadPlayback,
) {
  const clip = lookup(name);
  checkClip(clip, speed);
  const track: HeadTrack | undefined = tracks[folder(name) + 'heads.json'];
  if (
    track &&
    (track.positions.length !== clip.frames.length ||
      (track.alternate && track.alternate.length !== clip.pages.length))
  ) {
    throw Error('头部标定与动作图集不匹配');
  }
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context) throw Error('无法绘制动作');
  const ctx = context;
  const { x: dx, y: dy } = clipOrigin(clip);
  const pages = clipPages(folder(name), signal);
  const usPerMs = 1000 * speed;
  let initialized = false;
  let playing = false;
  let revision = 0;
  let last: { pixels: ImageData; i: number; file: string } | undefined;
  let lid: LidFrame = 0;
  const edge = track?.clipY === undefined ? undefined : base + track.clipY - clip.anchor.y;
  function pageSpec(page: number, style = head?.style) {
    const original = clip.pages[page];
    if (style && style !== 'hat' && track?.alternate)
      return { ...original, file: track.alternate[page] };
    return original;
  }
  // 当前动作继续播，另一套图集准备好再切换。解码期间如果已翻页，就预读最新一页。
  async function prepareHead(style: HeadPlayback['style']) {
    while (playing && last && head?.prepare === prepareHead && !signal.aborted) {
      const { page } = clip.frames[last.i].sprite;
      const spec = pageSpec(page, style);
      if (spec.file === last.file) return;
      const result = await pages.read(spec);
      if ('error' in result || clip.frames[last.i].sprite.page === page) return;
    }
  }
  function present(restore = true) {
    if (!last) return;
    // 切换底片可能正好撞上眨眼。等新页解码完成再一起画，避免旧帽子上又长出耳朵。
    if (restore && last.file !== pageSpec(clip.frames[last.i].sprite.page).file) return;
    if (restore) ctx.putImageData(last.pixels, 0, 0);
    if (lid) {
      ctx.save();
      ctx.translate(half - clip.anchor.x, base - clip.anchor.y);
      drawSeatedLids(ctx, lid);
      ctx.restore();
    }
    if (!head || !track) {
      if (!restore) publish(last.pixels);
      return;
    }
    const raw = track.positions[last.i];
    const point: HeadPosition | null = raw && [
      raw[0] + half - clip.anchor.x,
      raw[1] + base - clip.anchor.y,
      raw[2],
      raw[3],
    ];
    // 摆耳时会还原整张底片，眨眼中也要记住这一帧眼睑。
    const pixels =
      lid && head.style === 'cat' ? ctx.getImageData(0, 0, width, height) : last.pixels;
    head.present(pixels, point, edge, !track.alternate);
  }
  function display(sheet: ImageBitmap, file: string, i: number) {
    const { x, y } = clip.frames[i].sprite;
    const { width: w, height: h } = clip.rect;
    ctx.clearRect(0, 0, width, height);
    ctx.drawImage(sheet, x, y, w, h, dx, dy, w, h);
    last = { pixels: ctx.getImageData(0, 0, width, height), i, file };
    canvas.hidden = false;
    present(false);
  }

  // 坐稳后已释放大图集。只在切换底片时短暂读取当前页，晚到的结果不得重画新姿势。
  async function refreshHead() {
    const shown = last;
    if (!shown || playing || signal.aborted) return;
    const { page } = clip.frames[shown.i].sprite;
    const spec = pageSpec(page);
    if (shown.file === spec.file) return present();
    const requested = revision;
    const sheet = await decodePage(folder(name), spec, signal);
    try {
      if (
        requested === revision &&
        !playing &&
        last === shown &&
        !signal.aborted &&
        spec.file === pageSpec(page).file
      )
        display(sheet, spec.file, shown.i);
    } finally {
      sheet.close();
    }
  }
  function dispose() {
    if (head?.prepare === prepareHead) head.prepare = undefined;
    signal.removeEventListener('abort', dispose);
    pages.releaseExcept();
  }
  signal.addEventListener('abort', dispose, { once: true });

  async function play(part?: Segment, stopEarly?: () => boolean) {
    playing = true;
    if (head && track && !track.alternate) await loadHeads();
    const range = part ? clip.segments?.[part] : [0, clip.frames.length];
    if (!range || !clip.frames[range[0]] || !clip.frames[range[1] - 1] || range[1] <= range[0])
      throw Error('动作片段缺失');
    const [first, end] = range;
    const offset = clip.frames[first].startUs;
    let start: number | undefined;
    let activePage = '';
    for (let i = first; ; i++) {
      signal.throwIfAborted();
      if (reduced.matches || stopEarly?.()) i = end - 1;
      const frame = clip.frames[i];
      const { page } = frame.sprite;
      let spec = pageSpec(page);
      if (activePage !== spec.file) pages.releaseExcept(spec.file);
      let sheet = await pages.read(spec);
      signal.throwIfAborted();
      if ('error' in sheet) throw sheet.error;
      if (!initialized) {
        await begin(ctx);
        signal.throwIfAborted();
        canvas.width = width;
        canvas.height = height;
        canvas.dataset.pose = name;
        if (head && track?.alternate) head.prepare = prepareHead;
        initialized = true;
      }
      // 解码或下沉期间也允许切换。换头后不显示任何一帧上一种底片。
      while (spec.file !== pageSpec(page).file) {
        spec = pageSpec(page);
        pages.releaseExcept(spec.file);
        sheet = await pages.read(spec);
        signal.throwIfAborted();
        if ('error' in sheet) throw sheet.error;
      }
      start ??= performance.now();
      const drawnStyle = head?.style;
      display(sheet, spec.file, i);
      const isLast = i === end - 1;
      if (!isLast && activePage !== spec.file) {
        activePage = spec.file;
        let next = i + 1;
        while (next < end && clip.frames[next].sprite.page === page) next++;
        if (next < end) void pages.read(pageSpec(clip.frames[next].sprite.page));
      }
      // 按片段内的绝对时间播放。长暂停时顺延，避免跳帧或连续快闪。
      const now = performance.now();
      const elapsed = (frame.startUs - offset) / usPerMs;
      const duration = frame.durationUs / usPerMs;
      if (now >= start + elapsed + duration) start = now - elapsed;
      if (!reduced.matches && !stopEarly?.()) await waitUntil(start + elapsed + duration, signal);
      if (isLast) {
        playing = false;
        if (drawnStyle !== head?.style) await refreshHead();
        return;
      }
    }
  }
  function blink(next: LidFrame) {
    lid = next;
    present();
  }
  // 进入长时间的 Q 版待机时只保留普通探头末帧。换头途中返回的旧页不能抢回画布。
  function park() {
    revision++;
    pages.releaseExcept();
  }
  return { play, blink, refreshHead, park, dispose };
}

// 坐稳后只保留末帧。眼睛始终在不透明的脸部，眨眼不会改变命中轮廓。
export async function playClip(...args: Parameters<typeof clipPlayer>) {
  const player = clipPlayer(...args);
  try {
    await player.play();
    return Object.assign(player.blink, { refreshHead: player.refreshHead, park: player.park });
  } finally {
    player.dispose();
  }
}
