import rules from '../assets/pet/posture.json';
import { clipPlayer, sinkSeated } from './petClip';
import { glidePlayer } from './petGlide';
import type { Transition } from './petPosture';
import type { HeadPlayback } from './petHead';

export function taskbarPeek(
  transition: Transition,
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  reduced: MediaQueryList,
  publish: (pixels: ImageData, top?: number) => void,
  begin: () => void,
  atTaskbar: () => Promise<boolean>,
  leave: () => void,
  head?: HeadPlayback,
  changed: (pose: 'peeking' | 'gliding') => void = () => {},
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
  let formTimer = 0;
  let checkTimer = 0;
  let gliding = false;
  let wantGlide = false;
  let transforming = false;
  let held = false;
  const glide = glidePlayer(canvas, signal, reduced, publish, leave, head);
  const quiet = () => document.hidden || reduced.matches;
  const delay = ([min, max]: number[]) => Math.round((min + (max - min) * Math.random()) * 1000);

  function cancelReturn() {
    clearTimeout(returnTimer);
    returnTimer = 0;
  }
  function cancelForm() {
    clearTimeout(formTimer);
    formTimer = 0;
  }
  function armForm() {
    if (
      signal.aborted ||
      held ||
      speaking ||
      quiet() ||
      busy ||
      formTimer ||
      gliding !== wantGlide ||
      (!gliding && (raised || attentive))
    )
      return;
    const current = gliding;
    formTimer = window.setTimeout(
      () => {
        formTimer = 0;
        if (!held && !speaking && !quiet() && gliding === current) selectForm(!current);
      },
      current ? delay(rules.glide.minutes) * 60 : delay(rules.glide.afterSeconds),
    );
  }
  // 移动被关闭时仍需检查任务栏，移除屏幕或更改任务栏布局后不能在半空停留。
  function checkLane() {
    clearTimeout(checkTimer);
    if (!gliding || signal.aborted || document.hidden) return;
    checkTimer = window.setTimeout(async () => {
      const safe = await atTaskbar().catch(() => false);
      if (!gliding || signal.aborted || transforming) return;
      if (!safe) leave();
      else checkLane();
    }, rules.glide.checkSeconds * 1000);
  }
  signal.addEventListener(
    'abort',
    () => {
      clearTimeout(blinkTimer);
      clearTimeout(checkTimer);
      cancelForm();
      cancelReturn();
    },
    { once: true },
  );

  // 探出身子和张口独立。只从抬稳且说完的那一刻计时，眨眼、换头和可见性变化不续期。
  function schedule() {
    clearTimeout(blinkTimer);
    if (busy || signal.aborted) return;
    if (gliding !== wantGlide) {
      void play('transform');
      return;
    }
    armForm();
    if (gliding) return;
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
  async function play(action: 'blink' | 'talk' | 'move' | 'transform') {
    busy = true;
    try {
      if (action !== 'talk') {
        const valid = await atTaskbar();
        if (signal.aborted) return;
        if (!valid) return leave();
      }
      if (gliding !== wantGlide) {
        transforming = true;
        clearTimeout(checkTimer);
        const next = wantGlide;
        if (next) player.park();
        await glide.transform(next, player.refreshHead);
        if (signal.aborted) return;
        gliding = next;
        transforming = false;
        changed(next ? 'gliding' : 'peeking');
        checkLane();
      } else if (raised !== attentive) {
        const next = attentive;
        await player.play(next ? 'raise' : 'lower');
        raised = next;
      } else if ((action === 'talk' || action === 'blink') && !quiet() && !gliding) {
        const talking = action === 'talk';
        const part = talking ? 'talk' : raised ? 'watch' : 'idle';
        await player.play(
          part,
          () => wantGlide || raised !== attentive || talking !== speaking || quiet(),
        );
      }
      if (signal.aborted) return;
      busy = false;
      schedule();
    } catch {
      if (!signal.aborted) leave();
    }
  }

  function selectForm(value: boolean) {
    if (signal.aborted) return;
    wantGlide = value;
    attentive = speaking && !value;
    cancelForm();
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
    tap() {
      if (!transforming) selectForm(!wantGlide);
    },
    selectForm,
    speak(value: boolean) {
      if (signal.aborted || value === speaking) return;
      speaking = value;
      if (value) selectForm(false);
      else schedule();
    },
    setActivity(autoMove: boolean, busy: boolean) {
      glide.setActivity(autoMove, busy);
      if (held === busy) return;
      held = busy;
      if (held) cancelForm();
      else armForm();
    },
    refresh() {
      if (quiet()) cancelForm();
      glide.refresh();
      checkLane();
      schedule();
    },
    async refreshHead() {
      if (transforming || signal.aborted) return;
      if (gliding) glide.refresh();
      else await player.refreshHead();
    },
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
