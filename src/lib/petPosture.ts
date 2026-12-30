import rules from '../assets/pet/posture.json';

export type RestPose = keyof typeof rules.transitions;
export type SeatedAction = 'dozing' | 'stretching';
export type PetPose = RestPose | 'reading' | SeatedAction;
export const isSeatedAction = (pose: string): pose is SeatedAction =>
  pose === 'dozing' || pose === 'stretching';
export interface SeatedPlayer {
  duration: number;
  play(action: SeatedAction, signal: AbortSignal, wake: AbortSignal): Promise<void>;
}
export type Transition = { clip: string; speed: number };
export interface PetDrop {
  atTaskbar: boolean;
}

// 施法占用原定的站立时间。看书有自己的倒计时，收书请求和立即中止分开传递。
interface StandingGesture {
  reading?: false;
  duration: number;
  play(signal: AbortSignal): Promise<void>;
}
type StandingAction =
  | StandingGesture
  | { reading: true; play(signal: AbortSignal, finish: AbortSignal): Promise<void> };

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
  actions: readonly StandingAction[] = [],
  controls?: {
    changed: (pose: PetPose) => void;
    dock: () => Promise<boolean>;
  },
  seat?: SeatedPlayer,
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
  let reading: AbortController | undefined;
  let readingTimer: ReturnType<typeof setTimeout>;
  let previous: StandingAction | undefined;
  let changeAt = 0;
  let seated: { kind: SeatedAction; wake: AbortController } | undefined;
  let previousSeat: SeatedAction | undefined;
  let departureDue = false;
  let requested: PetPose | undefined;
  let docking = false;
  const book = actions.find((action) => action.reading);

  function report() {
    controls?.changed(requested ?? seated?.kind ?? (reading ? 'reading' : target));
  }

  function stopAction() {
    clearTimeout(idleTimer);
    clearTimeout(readingTimer);
    reading = undefined;
    seated = undefined;
    playing?.abort();
    playing = undefined;
  }

  function finishReading() {
    if (requested === 'reading') {
      requested = undefined;
      report();
    }
    clearTimeout(readingTimer);
    reading?.abort();
  }

  // 手选和自动触发共用同一个播放器、收书信号和时钟。
  async function playAction(action: StandingAction, controller = new AbortController()) {
    clearTimeout(idleTimer);
    if (actions.includes(action)) previous = action;
    playing = controller;
    let remaining: number | undefined;
    try {
      if (action.reading) {
        remaining = Math.max(0, changeAt - performance.now());
        clearTimeout(timer);
        reading = new AbortController();
        readingTimer = setTimeout(finishReading, minutes(rules.reading.minutes, random));
        report();
        await action.play(controller.signal, reading.signal);
      } else {
        await action.play(controller.signal);
      }
    } catch {
      if (!controller.signal.aborted) console.warn('站立动作不可用，保持普通待机');
    } finally {
      if (playing === controller) {
        playing = undefined;
        if (remaining === undefined) scheduleAction();
        else schedule(remaining);
      }
    }
  }

  // 坐姿小动作占用原本的休息时间。仅点醒播放吃惊反应，自然到点和换姿势走平缓抬头。
  async function playSeated(kind: SeatedAction, napMs?: number) {
    if (!seat) return;
    clearTimeout(idleTimer);
    const controller = new AbortController();
    const wake = new AbortController();
    playing = controller;
    seated = { kind, wake };
    previousSeat = kind;
    report();
    const alarm = kind === 'dozing'
      ? setTimeout(() => wake.abort('natural'), napMs ?? minutes(rules.seatedActions.napMinutes, random))
      : undefined;
    controller.signal.addEventListener('abort', () => clearTimeout(alarm), { once: true });
    try {
      await seat.play(kind, controller.signal, wake.signal);
    } catch {
      if (!controller.signal.aborted) console.warn('坐姿动作不可用，恢复抱膝待机');
    } finally {
      clearTimeout(alarm);
      if (playing === controller) {
        playing = undefined;
        seated = undefined;
        if (requested === target) requested = undefined;
        report();
        if (requested) advance();
        else if (departureDue) void leaveSeat();
        else scheduleAction();
      }
    }
  }

  // 离座截止和手选动作分别记录。用户在抬头途中点了伸腰，就先完成伸腰再检查任务栏。
  async function leaveSeat() {
    departureDue = true;
    if (seated) {
      seated.wake.abort('change');
      return;
    }
    const { signal } = active;
    const peek = random() < rules.peek.chance && (await atTaskbar().catch(() => false));
    // 查询显示器期间新选的坐姿动作完成后会重新检查，不能用旧结果打断它。
    if (signal.aborted || dragging || requested || seated) return;
    await change(peek ? 'peeking' : 'standing');
  }

  function scheduleSeated() {
    if (!seat) return;
    const plan = rules.seatedActions;
    const delay = minutes(plan.intervalMinutes, random);
    if (performance.now() + delay + seat.duration >= changeAt) return;
    idleTimer = setTimeout(() => {
      const left = changeAt - performance.now() - seat.duration;
      if (left <= 0) return;
      const nap = previousSeat ? previousSeat === 'stretching' : random() < plan.napChance;
      if (nap && left >= plan.napMinutes[0] * 60_000)
        void playSeated('dozing', Math.min(left, minutes(plan.napMinutes, random)));
      else if (previousSeat !== 'stretching') void playSeated('stretching');
    }, delay);
  }

  // 站立和坐姿小动作共用一个空闲时钟。阅读合书后继续剩余站立时间。
  function scheduleAction() {
    clearTimeout(idleTimer);
    if (busy || playing || dragging || transitioning || requested || active.signal.aborted) return;
    if (target === 'seated') return scheduleSeated();
    if (target !== 'standing' || !actions.length) return;
    const delay = minutes(rules.standingActionMinutes, random);
    // 只用一只计时器。优先换个动作，窗口很短时仍可选播得完的那个。
    const fits = (action: StandingAction, wait: number) =>
      performance.now() + wait + (action.reading ? 0 : action.duration) < changeAt;
    if (!actions.some((action) => fits(action, delay))) return;
    idleTimer = setTimeout(() => {
      const ready = actions.filter((action) => fits(action, 0));
      if (!ready.length) return;
      const choices = ready.filter((action) => action !== previous);
      const action = choices.length > 1
        ? choices[Math.floor(random() * choices.length)]
        : choices[0] ?? ready[0];
      void playAction(action);
    }, delay);
  }

  function schedule(remaining?: number): void {
    clearTimeout(timer);
    stopAction();
    departureDue = false;
    if (dragging || transitioning || active.signal.aborted) return;
    if (requested === target) requested = undefined;
    report();
    if (requested && (requested !== 'reading' || target !== 'standing')) return advance();
    if (target === 'peeking') return;
    const { signal } = active;
    const delay = remaining ?? restTime(target, random);
    changeAt = performance.now() + delay;
    timer = setTimeout(
      () => {
        if (signal.aborted || dragging) return;
        if (target === 'standing') void change('seated');
        else void leaveSeat();
      },
      delay,
    );
    if (requested) advance();
    else scheduleAction();
  }

  async function change(next: RestPose, instant = false) {
    if (active.signal.aborted) return;
    clearTimeout(timer);
    stopAction();
    active.abort();
    active = new AbortController();
    const { signal } = active;
    target = next;
    previousSeat = undefined;
    transitioning = true;
    report();
    const actual = await render(next, instant ? null : rules.transitions[next], signal);
    if (signal.aborted) return;
    transitioning = false;
    target = actual;
    if (actual !== next) requested = undefined;
    schedule();
  }

  // 过渡播到端点后才接下一段。连续选择只保留最后一个目的地，避免重复拿书或突然跳帧。
  function advance(): void {
    if (!requested || transitioning || docking || dragging || active.signal.aborted) return;
    if (seated) {
      if (requested !== seated.kind) seated.wake.abort('change');
      else if (!seated.wake.signal.aborted) requested = undefined;
      return;
    }
    if (reading) {
      if (requested !== 'reading') finishReading();
      else if (!reading.signal.aborted) requested = undefined;
      return;
    }
    if (playing) stopAction();
    if (isSeatedAction(requested)) {
      if (target !== 'seated') return void change('seated', target === 'peeking');
      const action = requested;
      requested = undefined;
      void playSeated(action);
      return;
    }
    if (requested === target) {
      requested = undefined;
      return schedule();
    }
    if (requested === 'reading') {
      if (target !== 'standing') return void change('standing', target === 'peeking');
      requested = undefined;
      if (book) void playAction(book);
      return;
    }
    if (requested === 'peeking') {
      if (target === 'standing') return void change('seated');
      const { signal } = active;
      docking = true;
      clearTimeout(timer);
      void (controls?.dock() ?? atTaskbar()).catch(() => false).then((safe) => {
        if (signal.aborted || dragging) return;
        docking = false;
        if (requested !== 'peeking') return advance();
        requested = undefined;
        if (safe) void change('peeking');
        else schedule();
      });
      return;
    }
    void change(requested, target === 'peeking');
  }

  function select(pose: PetPose) {
    if (dragging || active.signal.aborted || (pose === 'reading' && !book)) return;
    if (isSeatedAction(pose) && !seat) return;
    if (requested === pose || (!requested && !playing && target === pose)) return;
    requested = pose;
    report();
    advance();
  }

  function drag() {
    if (dragging || active.signal.aborted) return;
    dragging = true;
    requested = undefined;
    docking = false;
    interrupted = transitioning || target !== 'standing';
    clearTimeout(timer);
    stopAction();
    if (interrupted) void change('standing', true);
  }

  schedule();
  return {
    drag,
    select,
    finishReading,
    // 到期提醒只在站稳时配手势。它不参与随机轮换，也不占用看书、变身或换姿势的画布。
    remind(action: StandingGesture) {
      if (
        target !== 'standing' || playing || dragging || transitioning || requested ||
        active.signal.aborted || performance.now() + action.duration > changeAt
      ) return;
      const controller = new AbortController();
      void playAction(action, controller);
      return () => {
        if (playing !== controller) return;
        stopAction();
        scheduleAction();
      };
    },
    wake() {
      if (seated?.kind === 'dozing') seated.wake.abort('tap');
    },
    setBusy(value: boolean, quiet = false) {
      if (busy === value && !quiet) return;
      busy = value;
      if (seated) {
        if (quiet) playing?.abort();
        else if (busy) seated.wake.abort('attention');
      } else if (reading) {
        // 被动气泡和桌宠自己的朗读不打断阅读。页面隐藏或禁用动画时要同步交还画布。
        if (quiet) playing?.abort();
      } else if (busy) stopAction();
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
      docking = false;
      requested = undefined;
      void change('standing', true);
    },
    dispose() {
      clearTimeout(timer);
      stopAction();
      active.abort();
    },
  };
}
