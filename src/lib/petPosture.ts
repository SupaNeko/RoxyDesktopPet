import rules from '../assets/pet/posture.json';

export type RestPose = keyof typeof rules.transitions;
export type Transition = { clip: string; speed: number };
export interface PetDrop {
  atTaskbar: boolean;
}

interface StandingAction {
  duration: number;
  play(signal: AbortSignal): Promise<void>;
}

function minutes([min, max]: number[], random: () => number) {
  return Math.round((min + (max - min) * random()) * 60_000);
}

export function restTime(pose: 'standing' | 'seated', random = Math.random) {
  return minutes(pose === 'standing' ? rules.standingMinutes : rules.seatedMinutes, random);
}

// 计时只从坐稳、站稳后开始。随机抽中躲藏时再确认一次当前显示器，不能沿用半小时前的任务栏位置。
export function postureCycle(
  render: (pose: RestPose, transition: Transition | null, signal: AbortSignal) => Promise<RestPose>,
  random = Math.random,
  atTaskbar: () => Promise<boolean> = async () => false,
  action?: StandingAction,
) {
  let target: RestPose = 'standing';
  let timer: ReturnType<typeof setTimeout>;
  let active = new AbortController();
  let transitioning = false;
  let dragging = false;
  let interrupted = false;
  let busy = false;
  let idleTimer: ReturnType<typeof setTimeout>;
  let playing: AbortController | undefined;
  let sitAt = 0;

  function stopAction() {
    clearTimeout(idleTimer);
    playing?.abort();
    playing = undefined;
  }

  // 站立小动作有独立时钟。交谈后重新抽空闲时间，原本要坐下的时刻始终不变。
  function scheduleAction() {
    clearTimeout(idleTimer);
    if (
      !action || busy || playing || dragging || transitioning ||
      target !== 'standing' || active.signal.aborted
    ) return;
    const delay = minutes(rules.spellMinutes, random);
    const fits = () => performance.now() + action.duration < sitAt;
    if (performance.now() + delay + action.duration >= sitAt) return;
    idleTimer = setTimeout(async () => {
      if (!fits()) return;
      const controller = new AbortController();
      playing = controller;
      try {
        await action.play(controller.signal);
      } catch {
        if (!controller.signal.aborted) console.warn('站立动作不可用，保持普通待机');
      } finally {
        if (playing === controller) {
          playing = undefined;
          scheduleAction();
        }
      }
    }, delay);
  }

  function schedule() {
    clearTimeout(timer);
    stopAction();
    if (dragging || transitioning || active.signal.aborted || target === 'peeking') return;
    const { signal } = active;
    const delay = restTime(target, random);
    sitAt = target === 'standing' ? performance.now() + delay : 0;
    timer = setTimeout(
      async () => {
        if (signal.aborted || dragging) return;
        if (target === 'standing') return change('seated');
        const peek = random() < rules.peek.chance && (await atTaskbar().catch(() => false));
        if (!signal.aborted && !dragging) await change(peek ? 'peeking' : 'standing');
      },
      delay,
    );
    scheduleAction();
  }

  async function change(next: RestPose, instant = false) {
    if (active.signal.aborted) return;
    clearTimeout(timer);
    stopAction();
    active.abort();
    active = new AbortController();
    const { signal } = active;
    target = next;
    transitioning = true;
    const actual = await render(next, instant ? null : rules.transitions[next], signal);
    if (signal.aborted) return;
    transitioning = false;
    target = actual;
    schedule();
  }

  function drag() {
    if (dragging || active.signal.aborted) return;
    dragging = true;
    interrupted = transitioning || target !== 'standing';
    clearTimeout(timer);
    stopAction();
    if (interrupted) void change('standing', true);
  }

  schedule();
  return {
    drag,
    setBusy(value: boolean) {
      if (busy === value) return;
      busy = value;
      if (busy) stopAction();
      else scheduleAction();
    },
    drop({ atTaskbar }: PetDrop) {
      if (active.signal.aborted) return;
      // 极短的拖动可能只收到松手。用同一条规则中断，沿栏移动也不在松手时又坐回去。
      if (!dragging) drag();
      dragging = false;
      if (!interrupted && atTaskbar) void change('seated');
      else schedule();
    },
    reset() {
      dragging = false;
      void change('standing', true);
    },
    dispose() {
      clearTimeout(timer);
      stopAction();
      active.abort();
    },
  };
}
