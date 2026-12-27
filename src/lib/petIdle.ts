import { idleEmotion } from './petLayout';
import { petFrames } from './petFrames';
import { ART_HEIGHT, ART_WIDTH, idleTimeline } from './petMotion';

// 原图始终负责加载、布局与原生命中测试。画布只负责显示，绘制失败时直接回到原图。
export function playPetIdle(image: HTMLImageElement, canvas: HTMLCanvasElement) {
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  let timeline = idleTimeline();
  let start = performance.now();
  let timer = 0;
  let draw: ReturnType<typeof petFrames> | undefined;
  let rendered = '';
  let closed = false;

  function stop() {
    clearTimeout(timer);
    draw = undefined;
    rendered = '';
    canvas.hidden = true;
  }

  function showFrame() {
    if (!draw) return;
    try {
      const { body, lid, due } = timeline(performance.now() - start);
      draw(body, lid);
      canvas.hidden = false;
      timer = window.setTimeout(showFrame, Math.max(1, Math.ceil(start + due - performance.now())));
    } catch {
      stop();
    }
  }

  function load() {
    if (
      closed ||
      document.hidden ||
      reduced.matches ||
      !image.clientHeight ||
      !image.complete ||
      image.naturalWidth !== ART_WIDTH ||
      image.naturalHeight !== ART_HEIGHT
    )
      return stop();
    const emotion = idleEmotion(image.getAttribute('src') ?? '');
    if (!emotion) return stop();
    // 初次加载和尺寸通知可能在同一帧到达，切换显示器时也可能只变更 DPI。
    const key = [emotion, image.clientHeight, devicePixelRatio].join('/');
    if (key === rendered) return;
    stop();
    try {
      draw = petFrames(canvas, image, emotion);
      rendered = key;
      showFrame();
    } catch {
      stop();
    }
  }

  function restart() {
    stop();
    timeline = idleTimeline();
    start = performance.now();
    load();
  }

  const sizes = new ResizeObserver(load);
  sizes.observe(image, { box: 'device-pixel-content-box' });
  image.addEventListener('load', load);
  image.addEventListener('error', stop);
  document.addEventListener('visibilitychange', restart);
  reduced.addEventListener('change', restart);
  canvas.addEventListener('contextlost', stop);
  canvas.addEventListener('contextrestored', load);
  return () => {
    closed = true;
    stop();
    sizes.disconnect();
    image.removeEventListener('load', load);
    image.removeEventListener('error', stop);
    document.removeEventListener('visibilitychange', restart);
    reduced.removeEventListener('change', restart);
    canvas.removeEventListener('contextlost', stop);
    canvas.removeEventListener('contextrestored', load);
  };
}
