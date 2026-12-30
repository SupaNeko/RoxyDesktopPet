import { dockPetForPeek, petAtTaskbar } from './api';
import rules from '../assets/pet/posture.json';
import { playClip } from './petClip';
import { petFrames } from './petFrames';
import { barePortrait, headLayer, standingHead } from './petHead';
import { idleEmotion } from './petLayout';
import { ART_HEIGHT, ART_WIDTH, blinkTimeline, idleTimeline } from './petMotion';
import { postureCycle, type RestPose, type SeatedPlayer } from './petPosture';
import type { ControlPose } from './petControls';
import { petSpeech, taskbarPeek } from './petPeek';
import { readingPlayer } from './petReading';
import { reminderDuration, reminderPlayer, type Reveal } from './petReminder';
import { playSeated, seatedCanvas, seatedDuration } from './petSeated';
import { playSpell, spellDuration } from './petSpell';
import type { StandingPlayer } from './petStanding';
import type { PetHead } from './types';

// 站姿、过渡、坐姿和探头互斥使用同一块画布。资源加载期间保留上一帧。
export function playPetIdle(
  image: HTMLImageElement,
  canvas: HTMLCanvasElement,
  publish: (pixels?: ImageData, top?: number) => void,
  changed: (pose: ControlPose) => void,
  fail: (error: unknown) => void,
) {
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  const head = headLayer(canvas, reduced, publish);
  let mode: RestPose | 'moving' | 'action' = 'standing';
  let timeline = idleTimeline();
  let start = performance.now();
  let timer = 0;
  let draw: ReturnType<typeof petFrames> | undefined;
  let seated: Awaited<ReturnType<typeof playClip>> | undefined;
  let peek: ReturnType<typeof taskbarPeek> | undefined;
  let speaking = false;
  let interacting = false;
  let autoMove = false;
  let held = false;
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
    delete canvas.dataset.phase;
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
    if (closed || mode === 'moving' || mode === 'action') return;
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
    const quiet = document.hidden || reduced.matches;
    cycle.setBusy(interacting || speaking || quiet, quiet);
    peek?.setActivity(autoMove, held || interacting || speaking || quiet);
  }

  function refresh() {
    updateAvailability();
    restart();
  }

  async function perform(play: StandingPlayer, signal: AbortSignal) {
    if (closed || mode !== 'standing' || document.hidden || (!draw && !reduced.matches)) return;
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
      await play(canvas, signal, head, () => {
        stop();
        ownsCanvas = true;
        mode = 'action';
      }, publish);
    } finally {
      signal.removeEventListener('abort', resume);
      resume();
    }
  }

  // 保留已经坐稳的底帧。动作期间暂停旧眨眼和换页，结束时按最新选择的头型恢复。
  const performSeated: SeatedPlayer['play'] = async (action, signal, wake) => {
    const rest = seated;
    if (!rest || closed || mode !== 'seated' || document.hidden) return;
    let ownsCanvas = false;
    const paint = seatedCanvas(canvas, head, () => {
      clearTimeout(timer);
      rest.park();
      head.clear();
      mode = 'action';
      ownsCanvas = true;
    }, publish);
    try {
      await playSeated(action, signal, wake, reduced.matches, paint);
    } finally {
      // 拖动已经换掉原坐姿时不能再恢复。隐藏中断也要按动作里的最后一次换头刷新底片。
      if (ownsCanvas && !closed && seated === rest) {
        mode = 'seated';
        canvas.dataset.pose = 'seated';
        delete canvas.dataset.phase;
        restart();
        await rest.refreshHead();
      }
    }
  };

  const cycle = postureCycle(
    async (target, transition, signal): Promise<RestPose> => {
      try {
        if ((transition || target === 'seated') && idleEmotion(image.getAttribute('src') ?? '')) {
          if (target === 'peeking' && transition) {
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
                // 入场时已经露出的头也可单击，抵达栏沿后才变身。
                peek = controller;
                updateAvailability();
                peek.speak(speaking);
              },
              petAtTaskbar,
              () => cycle.reset(),
              head,
              changed,
            );
            await controller.enter();
            if (signal.aborted) return 'standing';
            mode = 'peeking';
            return mode;
          }
          const last = await playClip(
            transition ?? rules.transitions.seated,
            canvas,
            signal,
            // 从栏后直接回到坐姿，取坐稳的末帧，不能从站姿重新坐一次。
            transition ? reduced : { matches: true },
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
    [
      { duration: spellDuration, play: (signal) => perform(playSpell, signal) },
      { reading: true, play: (signal, finish) => perform(readingPlayer(finish, reduced.matches), signal) },
    ],
    {
      changed(choice) {
        // 用户选择躲藏后还可能要合书、坐下和吸附。等真正到达栏沿，才开放变身。
        if (choice !== 'peeking' || mode === 'peeking') changed(choice);
      },
      async dock() {
        try {
          await dockPetForPeek();
          return true;
        } catch (error) {
          fail(error);
          return false;
        }
      },
    },
    { duration: seatedDuration, play: performSeated },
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
    remind(reveal: Reveal) {
      if (closed || document.hidden || reduced.matches) return;
      return cycle.remind({
        duration: reminderDuration,
        // 换姿势、拖动或读图失败只结束人物动作，不得让正文卡在半张纸里。
        play: (signal) => perform(reminderPlayer(reveal), signal).finally(() => reveal(1)),
      });
    },
    twitch: head.twitch,
    tap() {
      cycle.finishReading();
      cycle.wake();
      peek?.tap();
    },
    setInteracting(value: boolean, userActive: boolean) {
      interacting = value;
      if (userActive) cycle.finishReading();
      updateAvailability();
    },
    setMovement(enabled: boolean, paused: boolean) {
      autoMove = enabled;
      held = paused;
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
    selectPose(choice: ControlPose) {
      if (choice === 'gliding') peek?.selectForm(true);
      else if (choice === 'peeking' && peek) peek.selectForm(false);
      else cycle.select(choice);
    },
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
