import rules from '../assets/pet/posture.json';
import { clipPlayer, sinkSeated } from './petClip';
import type { Transition } from './petPosture';
import type { HeadPlayback } from './petHead';

export function taskbarPeek(
  transition: Transition,
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  reduced: MediaQueryList,
  publish: (pixels: ImageData) => void,
  begin: () => void,
  atTaskbar: () => Promise<boolean>,
  leave: () => void,
  head?: HeadPlayback,
) {
  const player = clipPlayer(
    transition,
    canvas,
    signal,
    reduced,
    async (ctx) => {
      // 解码完成才开始下沉。即使这时显示器发生了变化，也不会在半空中探头。
      if (!(await atTaskbar())) throw Error('任务栏位置已变化');
      signal.throwIfAborted();
      begin();
      canvas.dataset.pose = 'sink';
      await sinkSeated(ctx, signal, reduced, publish);
    },
    publish,
    head,
  );

  let raised = false;
  let attentive = false;
  let speaking = false;
  let busy = true;
  let blinkTimer = 0;
  let returnTimer = 0;
  const quiet = () => document.hidden || reduced.matches;
  const delay = ([min, max]: number[]) => Math.round((min + (max - min) * Math.random()) * 1000);

  function cancelReturn() {
    clearTimeout(returnTimer);
    returnTimer = 0;
  }
  signal.addEventListener('abort', () => {
    clearTimeout(blinkTimer);
    cancelReturn();
  }, { once: true });

  // 探出身子和张口独立。只从抬稳且说完的那一刻计时，眨眼、换头和可见性变化不续期。
  function schedule() {
    clearTimeout(blinkTimer);
    if (busy || signal.aborted) return;
    if (raised !== attentive) {
      void play('move');
      return;
    }
    canvas.dataset.pose = !raised ? 'peeking' : speaking ? 'talking' : 'watching';
    if (raised && !speaking && !returnTimer) {
      returnTimer = window.setTimeout(() => {
        returnTimer = 0;
        attentive = false;
        schedule();
      }, delay(rules.peek.raisedSeconds));
    }
    if (quiet()) return;
    if (speaking) void play('talk');
    else blinkTimer = window.setTimeout(() => void play('blink'), delay(rules.peek.blinkSeconds));
  }

  // 同一时刻仅有一个播放循环。抬头和缩回始终播到相接的端点，眼睑与口型可提前回到静止帧。
  async function play(action: 'blink' | 'talk' | 'move') {
    busy = true;
    try {
      if (action !== 'talk') {
        const valid = await atTaskbar();
        if (signal.aborted) return;
        if (!valid) return leave();
      }
      if (raised !== attentive) {
        const next = attentive;
        await player.play(next ? 'raise' : 'lower');
        raised = next;
      } else if (action !== 'move' && !quiet()) {
        const talking = action === 'talk';
        const part = talking ? 'talk' : raised ? 'watch' : 'idle';
        await player.play(part, () => raised !== attentive || talking !== speaking || quiet());
      }
      if (signal.aborted) return;
      busy = false;
      schedule();
    } catch {
      if (!signal.aborted) leave();
    }
  }

  function attend() {
    if (signal.aborted) return;
    attentive = true;
    cancelReturn();
    schedule();
  }

  return {
    async enter() {
      try {
        await player.play('enter');
        signal.throwIfAborted();
      } catch (error) {
        player.dispose();
        throw error;
      }
      busy = false;
      schedule();
    },
    tap: attend,
    speak(value: boolean) {
      if (signal.aborted || value === speaking) return;
      speaking = value;
      if (value) attend();
      else schedule();
    },
    refresh: schedule,
    refreshHead: player.refreshHead,
  };
}

// 文字回复按字数给出有限的说话时间。收到真实朗读事件后以播放器为准，忽略被打断的旧语音。
export function petSpeech(change: (speaking: boolean) => void) {
  let text = '';
  let voice = '';
  let timer: ReturnType<typeof setTimeout>;
  function update() {
    change(Boolean(text || voice));
  }
  function clearText() {
    clearTimeout(timer);
    text = '';
  }
  return {
    message(id: string, length: number) {
      clearText();
      if (id && length && id !== voice) {
        text = id;
        const [min, max] = rules.peek.textMs;
        const duration = Math.min(max, Math.max(min, length * rules.peek.textMsPerChar));
        timer = setTimeout(() => {
          text = '';
          update();
        }, duration);
      }
      update();
    },
    playback({ id, playing }: { id: string; playing: boolean }) {
      if (playing) {
        voice = id;
        if (text === id) clearText();
      } else if (voice === id) {
        voice = '';
      }
      update();
    },
    dispose: clearText,
  };
}
