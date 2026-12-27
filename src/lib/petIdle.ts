import { petAtTaskbar } from './api';
import { playClip } from './petClip';
import { petFrames } from './petFrames';
import { barePortrait, headLayer, standingHead } from './petHead';
import { idleEmotion } from './petLayout';
import { ART_HEIGHT, ART_WIDTH, blinkTimeline, idleTimeline } from './petMotion';
import { postureCycle, type RestPose } from './petPosture';
import { petSpeech, taskbarPeek } from './petPeek';
import { playSpell, spellDuration } from './petSpell';
import type { PetHead } from './types';

// 站姿、过渡、坐姿和探头互斥使用同一块画布。资源加载期间保留上一帧。
export function playPetIdle(
  image: HTMLImageElement,
  canvas: HTMLCanvasElement,
  publish: (pixels?: ImageData) => void,
) {
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  const head = headLayer(canvas, reduced, publish);
  let mode: RestPose | 'moving' | 'casting' = 'standing';
  let timeline = idleTimeline();
  let start = performance.now();
  let timer = 0;
  let draw: ReturnType<typeof petFrames> | undefined;
  let seated: Awaited<ReturnType<typeof playClip>> | undefined;
  let peek: ReturnType<typeof taskbarPeek> | undefined;
  let speaking = false;
  let interacting = false;
  const speech = petSpeech((value) => {
    if (speaking === value) return;
    speaking = value;
    updateAvailability();
    if (value) head.twitch('in');
    peek?.speak(value);
  });
  let rendered = '';
  let closed = false;

  function stop() {
    clearTimeout(timer);
    head.clear();
    draw = undefined;
    seated = undefined;
    peek = undefined;
    rendered = '';
  }

  function fallback() {
    if (mode !== 'standing') return;
    stop();
    delete canvas.dataset.pose;
    canvas.hidden = true;
    publish();
  }

  function showFrame() {
    if (!draw) return;
    try {
      const { body, lid, due } = timeline(reduced.matches ? 0 : performance.now() - start);
      const pixels = draw(body, lid);
      canvas.hidden = false;
      const foreground =
        lid && head.style === 'cat'
          ? canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height)
          : pixels;
      head.present(foreground, standingHead(canvas.width, canvas.height, body));
      if (!reduced.matches)
        timer = window.setTimeout(
          showFrame,
          Math.max(1, Math.ceil(start + due - performance.now())),
        );
    } catch {
      fallback();
    }
  }

  function load() {
    if (closed || mode !== 'standing') return;
    if (
      document.hidden ||
      (reduced.matches && head.style === 'hat') ||
      !image.clientHeight ||
      !image.complete ||
      image.naturalWidth !== ART_WIDTH ||
      image.naturalHeight !== ART_HEIGHT
    )
      return fallback();
    const emotion = idleEmotion(image.getAttribute('src') ?? '');
    if (!emotion) return fallback();
    // 初次加载和尺寸通知可能在同一帧到达，切换显示器时也可能只变更 DPI。
    const key = [emotion, head.style, image.clientHeight, devicePixelRatio].join('/');
    if (key === rendered) return;
    stop();
    try {
      draw = petFrames(canvas, image, emotion, head.style === 'hat' ? image : barePortrait(image));
      rendered = key;
      showFrame();
    } catch {
      fallback();
    }
  }

  function restart() {
    if (closed || mode === 'moving' || mode === 'casting') return;
    if (mode === 'peeking') {
      const current = peek;
      void current?.refreshHead().catch(() => {
        if (!closed && peek === current) cycle.reset();
      });
      current?.refresh();
      return;
    }
    clearTimeout(timer);
    start = performance.now();
    if (mode === 'seated') {
      const eyes = blinkTimeline();
      function blink() {
        if (!seated) return;
        const { lid, due } = eyes(performance.now() - start);
        seated(lid);
        if (!document.hidden && !reduced.matches)
          timer = window.setTimeout(blink, Math.max(1, Math.ceil(start + due - performance.now())));
      }
      blink();
      return;
    }
    stop();
    timeline = idleTimeline();
    delete canvas.dataset.pose;
    load();
  }

  function updateAvailability() {
    cycle.setBusy(interacting || speaking || document.hidden || reduced.matches);
  }

  function refresh() {
    updateAvailability();
    restart();
  }

  async function cast(signal: AbortSignal) {
    if (closed || mode !== 'standing' || !draw) return;
    let ownsCanvas = false;
    function resume() {
      if (!ownsCanvas || closed) return;
      ownsCanvas = false;
      mode = 'standing';
      restart();
    }
    // 中断时同步归还画布，迟到的解码或计时器不能再盖住新动作。
    signal.addEventListener('abort', resume, { once: true });
    try {
      await playSpell(canvas, signal, head, () => {
        stop();
        ownsCanvas = true;
        mode = 'casting';
      }, publish);
    } finally {
      signal.removeEventListener('abort', resume);
      resume();
    }
  }

  const cycle = postureCycle(
    async (target, transition, signal): Promise<RestPose> => {
      try {
        if (transition && idleEmotion(image.getAttribute('src') ?? '')) {
          if (target === 'peeking') {
            const controller = taskbarPeek(
              transition,
              canvas,
              signal,
              reduced,
              publish,
              () => {
                seated?.(0);
                stop();
                mode = 'moving';
                // 入场时已经露出的头也可单击，先记下请求，抵达低位后再抬头。
                peek = controller;
                peek.speak(speaking);
              },
              petAtTaskbar,
              () => cycle.reset(),
              head,
            );
            await controller.enter();
            if (signal.aborted) return 'standing';
            mode = 'peeking';
            return mode;
          }
          const last = await playClip(
            transition,
            canvas,
            signal,
            reduced,
            () => {
              stop();
              mode = 'moving';
            },
            publish,
            head,
          );
          if (signal.aborted) return 'standing';
          if (target === 'seated') {
            mode = 'seated';
            canvas.dataset.pose = mode;
            seated = last;
            restart();
            return mode;
          }
        }
      } catch {
        if (signal.aborted) return 'standing';
        console.warn('动作加载失败，恢复站姿');
      }
      mode = 'standing';
      restart();
      return mode;
    },
    () => Math.random(),
    petAtTaskbar,
    { duration: spellDuration, play: cast },
  );
  updateAvailability();

  const sizes = new ResizeObserver(load);
  sizes.observe(image, { box: 'device-pixel-content-box' });
  image.addEventListener('load', load);
  image.addEventListener('error', fallback);
  document.addEventListener('visibilitychange', refresh);
  reduced.addEventListener('change', refresh);
  canvas.addEventListener('contextrestored', restart);
  load();
  return {
    speech,
    twitch: head.twitch,
    tap: () => peek?.tap(),
    setInteracting(value: boolean) {
      interacting = value;
      updateAvailability();
    },
    async selectHead(value: PetHead) {
      if (closed || !(await head.select(value)) || closed) return;
      try {
        if (mode === 'standing') load();
        else if (mode === 'seated') await seated?.refreshHead();
        else if (mode === 'peeking') await peek?.refreshHead();
        // 移动中直接从下一帧开始换头，不重置脚底、动作时间线或随机计时器。
      } catch (error) {
        if (closed || (error instanceof DOMException && error.name === 'AbortError')) return;
        cycle.reset();
        throw error;
      }
    },
    drag: cycle.drag,
    reset: cycle.reset,
    drop: cycle.drop,
    dispose() {
      closed = true;
      cycle.dispose();
      speech.dispose();
      head.dispose();
      stop();
      sizes.disconnect();
      image.removeEventListener('load', load);
      image.removeEventListener('error', fallback);
      document.removeEventListener('visibilitychange', refresh);
      reduced.removeEventListener('change', refresh);
      canvas.removeEventListener('contextrestored', restart);
    },
  };
}
