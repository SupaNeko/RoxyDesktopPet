import rules from '../assets/pet/posture.json';
import { glidePet } from './api';
import { waitUntil } from './petAtlas';
import { petStage } from './petClip';
import { loadGlideArt } from './petGlideArt';
import { glideMotion } from './petGlideMotion';
import type { HeadPlayback } from './petHead';

const { glide } = rules;
const { anchorX, anchorY, ratio } = petStage;
const scale = glide.width / 1115 / ratio;
export const glideHeight = Math.ceil(glide.width * 0.86);
const visibleRows = Math.ceil(glideHeight / ratio);
export const transformHeight = 136;

// 光团在最亮的一拍遮住替换点，随后向两边散开。装饰用的星屑不参与鼠标命中。
export function magicPuff(ctx: CanvasRenderingContext2D, t: number) {
  const tau = Math.PI * 2;
  const burst = Math.max(0, Math.min(1, (t - 0.3) / 0.7));
  const spread = 1 - (1 - burst) ** 3;
  const bloom = 1 - (1 - Math.min(1, t / 0.3)) ** 2;
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, 0, ctx.canvas.width, anchorY);
  ctx.clip();
  ctx.translate(anchorX, anchorY);
  ctx.scale(1 / ratio, 1 / ratio);
  ctx.translate(0, -46);
  ctx.globalAlpha = Math.min(1, t * 6) * (1 - burst) ** 0.7;
  const light = ctx.createRadialGradient(0, 0, 0, 0, 0, 90);
  light.addColorStop(0, '#fffdef');
  light.addColorStop(0.61, '#fffbd6');
  light.addColorStop(1, 'rgba(159,216,255,0)');
  ctx.fillStyle = light;
  ctx.beginPath();
  ctx.arc(0, 0, 89 * bloom, 0, tau);
  ctx.fill();
  ctx.lineWidth = 1.6;
  ctx.strokeStyle = '#ffe49d';
  ctx.beginPath();
  ctx.ellipse(0, 0, 24 + 65 * spread, 20 + 57 * spread, 0, 0, tau);
  ctx.stroke();
  for (let i = 0; i < 10; i++) {
    const a = (i * tau) / 10 + 0.19 * spread;
    const size = (25 + 3 * (i % 3)) * bloom * (1 - burst) ** 1.4;
    const x = Math.cos(a) * (47 + 35 * spread) * bloom;
    const y = Math.sin(a) * (32 + 27 * spread) * bloom - 7 * spread;
    ctx.fillStyle = i % 2 ? '#fffdf2' : '#e6f5ff';
    ctx.beginPath();
    ctx.arc(x, y, size, 0, tau);
    ctx.fill();
  }
  ctx.fillStyle = '#fffdf5';
  ctx.beginPath();
  ctx.ellipse(0, 0, 63 * bloom * (1 - burst) ** 3, 51 * bloom * (1 - burst) ** 3, 0, 0, tau);
  ctx.fill();
  for (let i = 0; i < 9; i++) {
    const a = (i - 4) * 0.5;
    const radius = (i % 2 ? 6 : 10) * Math.sin(Math.PI * t);
    ctx.save();
    ctx.translate(Math.sin(a) * (27 + 54 * spread), -Math.cos(a) * (30 + 42 * spread));
    ctx.rotate(0.8 * spread + a);
    ctx.scale(radius * 0.76, radius);
    ctx.fillStyle = i % 2 ? '#d9faff' : '#ffda77';
    ctx.strokeStyle = '#fffdf3';
    ctx.lineWidth = 0.2;
    ctx.beginPath();
    ctx.moveTo(0, -1);
    for (let j = 0; j < 4; j++) {
      ctx.quadraticCurveTo(0.1, -0.1, 1, 0);
      ctx.rotate(Math.PI / 2);
    }
    ctx.fill();
    ctx.stroke();
    ctx.restore();
  }
  ctx.restore();
}

export function glidePlayer(
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  reduced: MediaQueryList,
  publish: (pixels: ImageData, top?: number) => void,
  leave: () => void,
  head?: HeadPlayback,
) {
  const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
  const clock = glideMotion();
  let draw: Awaited<ReturnType<typeof loadGlideArt>> | undefined;
  let pose = clock.advance(0, false, 1).pose;
  let active = false;
  let enabled = false;
  let held = false;
  let pending = false;
  let blockedUntil = 0;
  let timer = 0;
  let last = 0;
  const quiet = () => document.hidden || reduced.matches;

  function paint() {
    if (!draw || signal.aborted) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    draw(ctx, pose, anchorX, anchorY, scale, head);
    canvas.dataset.direction = pose.direction < 0 ? 'left' : 'right';
    canvas.dataset.head = head?.style === 'cat' ? 'cat' : 'bare';
    // 持续数十分钟的动作只读回实际高度，跳过头顶上方和任务栏下方的透明行。
    const top = anchorY - visibleRows;
    publish(ctx.getImageData(0, top, canvas.width, visibleRows), top);
  }

  // 原生步进不排队。鼠标按下、弹出控件、离屏或 IPC 阻塞时不补走丢失的步幅。
  async function step(delta: number) {
    pending = true;
    try {
      const result = await glidePet(delta);
      if (!active || signal.aborted) return;
      if (result === 'detached') leave();
      if (result === 'edge') clock.edge();
      if (result === 'paused') blockedUntil = performance.now() + 350;
    } catch {
      if (active && !signal.aborted) leave();
    } finally {
      pending = false;
    }
  }

  function tick() {
    if (!active || signal.aborted || quiet()) return;
    const now = performance.now();
    const ready = enabled && !held && now >= blockedUntil;
    const frame = clock.advance(now - last, ready, window.devicePixelRatio || 1);
    last = now;
    pose = frame.pose;
    paint();
    if (frame.delta && !pending && ready) void step(frame.delta);
    timer = window.setTimeout(tick, Math.max(1, now + 1000 / glide.frameRate - performance.now()));
  }

  function refresh() {
    clearTimeout(timer);
    if (!active || signal.aborted) return;
    last = performance.now();
    if (quiet()) paint();
    else tick();
  }

  function stop() {
    active = false;
    clearTimeout(timer);
    delete canvas.dataset.direction;
  }
  signal.addEventListener('abort', stop, { once: true });

  async function transform(toGlide: boolean, restore: () => Promise<void>) {
    if (toGlide) draw ??= await loadGlideArt();
    signal.throwIfAborted();
    stop();
    head?.clear?.();
    canvas.dataset.pose = 'transforming';
    const swap = async () => {
      if (toGlide) paint();
      else await restore();
      signal.throwIfAborted();
      head?.clear?.();
    };
    let swapped = false;
    if (!quiet()) {
      const start = performance.now();
      let pixels = ctx.getImageData(0, 0, canvas.width, canvas.height);
      for (;;) {
        signal.throwIfAborted();
        const elapsed = performance.now() - start;
        if (elapsed >= glide.transformMs || quiet()) break;
        const t = elapsed / glide.transformMs;
        if (t >= 0.3 && !swapped) {
          await swap();
          swapped = true;
          pixels = ctx.getImageData(0, 0, canvas.width, canvas.height);
        }
        ctx.putImageData(pixels, 0, 0);
        magicPuff(ctx, t);
        await waitUntil(start + ((Math.floor((elapsed * 60) / 1000) + 1) * 1000) / 60, signal);
      }
    }
    if (!swapped) await swap();
    signal.throwIfAborted();
    if (toGlide) {
      active = true;
      canvas.dataset.pose = 'gliding';
      refresh();
    } else {
      await restore();
    }
  }
  return {
    refresh,
    transform,
    setActivity(auto: boolean, busy: boolean) {
      enabled = auto;
      held = busy;
    },
  };
}
