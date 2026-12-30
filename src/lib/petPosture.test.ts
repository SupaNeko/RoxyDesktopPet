import { afterEach, describe, expect, it, vi } from 'vitest';
import rules from '../assets/pet/posture.json';
import clip from '../assets/pet/sit/animation.json';
import { petStage, playClip } from './petClip';
import { blinkTimeline } from './petMotion';
import { postureCycle, restTime, type RestPose, type Transition } from './petPosture';

const dock = { atTaskbar: true };
const away = { atTaskbar: false };

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('动作切换', () => {
  const duration = (pose: 'standing' | 'seated') => restTime(pose, () => 0);
  const renderPose = async (pose: RestPose, _clip: Transition | null, _signal: AbortSignal) => pose;
  it('到期手势在朗读期间播放，关闭、换姿势和隐藏窗口能立即收回画布', async () => {
    vi.useFakeTimers();
    const cycle = postureCycle(renderPose, () => 0);
    const signals: AbortSignal[] = [];
    const gesture = {
      duration: 4000,
      play: (signal: AbortSignal) => new Promise<void>((resolve) => {
        signals.push(signal);
        signal.addEventListener('abort', () => resolve());
      }),
    };
    cycle.setBusy(true);
    const finish = cycle.remind(gesture);
    cycle.setBusy(true);
    expect(signals[0].aborted).toBe(false);
    expect(cycle.remind(gesture)).toBeUndefined();
    finish?.();
    expect(signals[0].aborted).toBe(true);
    cycle.remind(gesture);
    finish?.();
    expect(signals[1].aborted).toBe(false);
    cycle.setBusy(true, true);
    expect(signals[1].aborted).toBe(true);
    cycle.setBusy(false);
    cycle.setBusy(true);
    cycle.remind(gesture);
    cycle.drag();
    expect(signals[2].aborted).toBe(true);
    expect(cycle.remind(gesture)).toBeUndefined();
    cycle.drop(dock);
    expect(cycle.remind(gesture)).toBeUndefined();
    await vi.advanceTimersByTimeAsync(0);
    expect(cycle.remind(gesture)).toBeUndefined();
    expect(signals).toHaveLength(3);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('提醒不打断看书，不重排坐下倒计时，临近坐下时不再抢播手势', async () => {
    vi.useFakeTimers();
    const render = vi.fn(renderPose);
    const book = {
      reading: true as const,
      play: (_: AbortSignal, finish: AbortSignal) =>
        new Promise<void>((resolve) => finish.addEventListener('abort', () => resolve())),
    };
    const gesture = { duration: 4000, play: vi.fn(async () => {}) };
    const cycle = postureCycle(render, () => 0, undefined, [book]);
    cycle.select('reading');
    cycle.setBusy(true);
    expect(cycle.remind(gesture)).toBeUndefined();
    cycle.finishReading();
    await vi.advanceTimersByTimeAsync(1);
    cycle.remind(gesture);
    expect(gesture.play).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(duration('standing') - 2);
    expect(cycle.remind(gesture)).toBeUndefined();
    expect(render).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(render.mock.calls[0][0]).toBe('seated');
    cycle.dispose();
  });

  it('看书和施法共用空闲间隔，首次随机，连续待机优先换动作', async () => {
    vi.useFakeTimers();
    const order: string[] = [];
    const delay = rules.standingActionMinutes[0] * 60_000;
    const draws = [0, 0, 0.8];
    const action = (name: string) => ({
      duration: 25_000,
      async play() { order.push(name); },
    });
    const cycle = postureCycle(renderPose, () => draws.shift() ?? 0, undefined, [
      action('spell'), { reading: true, play: action('reading').play },
    ]);
    await vi.advanceTimersByTimeAsync(delay - 1);
    expect(order).toEqual([]);
    await vi.advanceTimersByTimeAsync(delay * 2 + 1);
    expect(order).toEqual(['reading', 'spell', 'reading']);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each([0, 0.5, 1])('阅读按自己的分钟数到期，原定坐下时间只在读书期间暂停，随机位置 %s', async (fraction) => {
    vi.useFakeTimers();
    const render = vi.fn(renderPose);
    const delay = rules.standingActionMinutes[0] * 60_000;
    const remaining = 10_000;
    const play = vi.fn((_signal: AbortSignal, finish: AbortSignal) =>
      new Promise<void>((resolve) => finish.addEventListener('abort', () => setTimeout(resolve, 2200))),
    );
    const draws = [0, 0, 0, fraction];
    const cycle = postureCycle(render, () => draws.shift() ?? 0, undefined, [{ reading: true, play }]);
    cycle.setBusy(true);
    await vi.advanceTimersByTimeAsync(duration('standing') - delay - remaining);
    cycle.setBusy(false);
    await vi.advanceTimersByTimeAsync(delay);
    expect(play).toHaveBeenCalledOnce();
    const [signal, finish] = play.mock.calls[0];
    const [lo, hi] = rules.reading.minutes;
    expect([lo, hi]).toEqual([20, 40]);
    const readMs = (lo + (hi - lo) * fraction) * 60_000;
    await vi.advanceTimersByTimeAsync(readMs - 1);
    expect(finish.aborted).toBe(false);
    expect(render).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(finish.aborted).toBe(true);
    expect(signal.aborted).toBe(false);
    await vi.advanceTimersByTimeAsync(2200 + remaining - 1);
    expect(render).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated']);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('被动通知不关书，单击与用户开口只发一次收书请求，交谈结束后再安排动作', async () => {
    vi.useFakeTimers();
    const close = vi.fn();
    const play = vi.fn((_signal: AbortSignal, finish: AbortSignal) => new Promise<void>((resolve) => {
      finish.addEventListener('abort', () => { close(); setTimeout(resolve, 2200); });
    }));
    const cast = vi.fn(async () => {});
    const delay = rules.standingActionMinutes[0] * 60_000;
    const cycle = postureCycle(renderPose, () => 0, undefined, [
      { reading: true, play }, { duration: 8042, play: cast },
    ]);
    await vi.advanceTimersByTimeAsync(delay);
    cycle.setBusy(true);
    await vi.advanceTimersByTimeAsync(12000);
    cycle.setBusy(false);
    expect(close).not.toHaveBeenCalled();
    cycle.finishReading();
    cycle.setBusy(true);
    cycle.finishReading();
    expect(close).toHaveBeenCalledOnce();
    expect(play.mock.calls[0][0].aborted).toBe(false);
    await vi.advanceTimersByTimeAsync(2200 + delay);
    expect(cast).not.toHaveBeenCalled();
    cycle.setBusy(false);
    await vi.advanceTimersByTimeAsync(delay);
    expect(cast).toHaveBeenCalledOnce();
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each(['drag', 'quiet', 'dispose'])('阅读中 %s 立即归还画布，过期的收书计时器不会复活', async (reason) => {
    vi.useFakeTimers();
    const play = vi.fn((signal: AbortSignal, _finish: AbortSignal) =>
      new Promise<void>((resolve) => signal.addEventListener('abort', () => resolve())),
    );
    const cycle = postureCycle(renderPose, () => 0, undefined, [{ reading: true, play }]);
    await vi.advanceTimersByTimeAsync(rules.standingActionMinutes[0] * 60_000);
    const [signal, finish] = play.mock.calls[0];
    cycle.setBusy(true);
    if (reason === 'drag') cycle.drag();
    else if (reason === 'quiet') cycle.setBusy(true, true);
    else cycle.dispose();
    expect(signal.aborted).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
    expect(finish.aborted).toBe(false);
  });

  it('施法不延后坐下，动作播不完时不抢在坐下前开播', async () => {
    vi.useFakeTimers();
    const render = vi.fn(renderPose);
    const delay = rules.standingActionMinutes[0] * 60_000;
    const durationMs = 8042;
    const play = vi.fn(() => new Promise<void>((resolve) => setTimeout(resolve, durationMs)));
    const cycle = postureCycle(render, () => 0, undefined, [{ duration: durationMs, play }]);
    await vi.advanceTimersByTimeAsync(delay - 1);
    expect(play).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(play).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(duration('standing') - delay - 1);
    expect(play).toHaveBeenCalledTimes(3);
    expect(render).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(render.mock.calls[0][0]).toBe('seated');
    await vi.advanceTimersByTimeAsync(duration('seated') - 1);
    expect(play).toHaveBeenCalledTimes(3);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('交互挂起空闲动作，拖动立即中断，迟到的结束回调不会在坐下后启动新动作', async () => {
    vi.useFakeTimers();
    const render = vi.fn(renderPose);
    const delay = rules.standingActionMinutes[0] * 60_000;
    const play = vi.fn((signal: AbortSignal) =>
      new Promise<void>((resolve) => signal.addEventListener('abort', () => resolve())),
    );
    const cycle = postureCycle(render, () => 0, undefined, [{ duration: 8042, play }]);
    cycle.setBusy(true);
    await vi.advanceTimersByTimeAsync(delay);
    expect(play).not.toHaveBeenCalled();
    cycle.setBusy(false);
    await vi.advanceTimersByTimeAsync(delay);
    expect(play.mock.calls[0][0].aborted).toBe(false);
    cycle.setBusy(true);
    expect(play.mock.calls[0][0].aborted).toBe(true);
    cycle.setBusy(false);
    await vi.advanceTimersByTimeAsync(delay);
    expect(play).toHaveBeenCalledTimes(2);
    cycle.drag();
    expect(play.mock.calls[1][0].aborted).toBe(true);
    cycle.drop(dock);
    await vi.advanceTimersByTimeAsync(delay);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated']);
    expect(play).toHaveBeenCalledTimes(2);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('空闲不足以完成施法时直接等待坐下，站立期间不重抽时长', async () => {
    vi.useFakeTimers();
    const render = vi.fn(renderPose);
    const play = vi.fn(async () => {});
    const cycle = postureCycle(render, () => 0, undefined, [{ duration: 8042, play }]);
    cycle.setBusy(true);
    const remaining = rules.standingActionMinutes[0] * 60_000 + 8000;
    await vi.advanceTimersByTimeAsync(duration('standing') - remaining);
    cycle.setBusy(false);
    await vi.advanceTimersByTimeAsync(remaining);
    expect(play).not.toHaveBeenCalled();
    expect(render.mock.calls[0][0]).toBe('seated');
    cycle.dispose();
  });
  it('只在站稳和坐稳时抽取时长，起身按正向原片播放', async () => {
    vi.useFakeTimers();
    const draws = [0.2, 0.8, 0.99, 0.5];
    const render = vi.fn(renderPose);
    const cycle = postureCycle(
      render,
      () => draws.shift()!,
      async () => true,
    );
    const [lo, hi] = rules.standingMinutes;
    const [min, max] = rules.seatedMinutes;
    expect(lo).toBeGreaterThan(0);
    expect(hi).toBeGreaterThan(lo);
    expect(min).toBeGreaterThan(0);
    expect(max).toBeGreaterThan(min);
    await vi.advanceTimersByTimeAsync(Math.round((lo + (hi - lo) * 0.2) * 60_000) - 1);
    expect(render).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(render).toHaveBeenCalledWith(
      'seated',
      rules.transitions.seated,
      expect.any(AbortSignal),
    );
    await vi.advanceTimersByTimeAsync(Math.round((min + (max - min) * 0.8) * 60_000));
    expect(render).toHaveBeenLastCalledWith(
      'standing',
      rules.transitions.standing,
      expect.any(AbortSignal),
    );
    expect(draws).toHaveLength(0);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('拖到任务栏坐下，确认贴合后才可随机躲藏，躲藏期间不会又触发坐下', async () => {
    vi.useFakeTimers();
    const render = vi.fn(renderPose);
    const check = vi.fn(async () => true);
    const cycle = postureCycle(render, () => 0, check);
    cycle.drop(dock);
    await vi.advanceTimersByTimeAsync(duration('seated') - 1);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated']);
    expect(check).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(render).toHaveBeenLastCalledWith(
      'peeking',
      rules.transitions.peeking,
      expect.any(AbortSignal),
    );
    expect(vi.getTimerCount()).toBe(0);
    const old = render.mock.calls.at(-1)![2];
    cycle.drag();
    expect(old.aborted).toBe(true);
    expect(render).toHaveBeenLastCalledWith('standing', null, expect.any(AbortSignal));
    cycle.drop(dock);
    await vi.advanceTimersByTimeAsync(0);
    expect(render).toHaveBeenCalledTimes(3);
    expect(vi.getTimerCount()).toBe(1);
    cycle.dispose();
  });

  it('普通桌面、任务栏消失或查询失败均自然起身', async () => {
    vi.useFakeTimers();
    for (const check of [
      async () => false,
      async () => {
        throw Error('屏幕已移除');
      },
    ]) {
      const render = vi.fn(renderPose);
      const cycle = postureCycle(render, () => 0, check);
      cycle.drop(dock);
      await vi.advanceTimersByTimeAsync(duration('seated'));
      expect(render).toHaveBeenLastCalledWith(
        'standing',
        rules.transitions.standing,
        expect.any(AbortSignal),
      );
      cycle.dispose();
    }
  });

  it('拖动中立即切站姿，无须等松手，沿栏移动不重复坐下', async () => {
    vi.useFakeTimers();
    let finish!: (pose: RestPose) => void;
    const render = vi.fn((pose: RestPose, _clip: Transition | null, _signal: AbortSignal) =>
      pose === 'seated'
        ? new Promise<RestPose>((resolve) => (finish = resolve))
        : Promise.resolve(pose),
    );
    const cycle = postureCycle(render, () => 0);
    cycle.drop(away);
    expect(render).not.toHaveBeenCalled();
    cycle.drop(dock);
    expect(vi.getTimerCount()).toBe(0);
    cycle.drag();
    cycle.drag();
    expect(render.mock.calls[0][2].aborted).toBe(true);
    expect(render).toHaveBeenLastCalledWith('standing', null, expect.any(AbortSignal));
    finish('seated');
    await vi.advanceTimersByTimeAsync(duration('standing'));
    expect(vi.getTimerCount()).toBe(0);
    cycle.drop(dock);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated', 'standing']);
    await vi.advanceTimersByTimeAsync(duration('standing'));
    expect(render).toHaveBeenCalledTimes(3);
    cycle.dispose();
    expect(render.mock.calls[2][2].aborted).toBe(true);
  });

  it('等待任务栏检测时拖离，迟到的检测结果不能把她拉回去', async () => {
    vi.useFakeTimers();
    let resolve!: (at: boolean) => void;
    const probe = new Promise<boolean>((done) => {
      resolve = done;
    });
    const render = vi.fn(renderPose);
    const cycle = postureCycle(
      render,
      () => 0,
      () => probe,
    );
    cycle.drop(dock);
    await vi.advanceTimersByTimeAsync(duration('seated'));
    cycle.drop(away);
    resolve(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(render.mock.calls.map(([pose, clip]) => [pose, clip?.clip])).toEqual([
      ['seated', 'sit'],
      ['standing', undefined],
    ]);
    cycle.dispose();
  });

  it('素材损坏回退站立，下一轮重试前仍完整待机', async () => {
    vi.useFakeTimers();
    const render = vi.fn(async (): Promise<RestPose> => 'standing');
    const cycle = postureCycle(render, () => 0);
    cycle.drop(dock);
    await vi.advanceTimersByTimeAsync(duration('standing') - 1);
    expect(render).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(render).toHaveBeenCalledTimes(2);
    cycle.dispose();
  });
});

describe('坐下帧和眨眼', () => {
  it('完整保留原片 121 帧，按原始时间连续排列，每个图块都落在对应的图集内', () => {
    expect(clip.sourceFrames).toBe(121);
    expect(clip.frames).toHaveLength(clip.sourceFrames);
    expect(clip.pages).toHaveLength(3);
    expect(rules.transitions.seated.speed).toBe(1.15);
    expect(clip.durationUs / 1_000_000 / rules.transitions.seated.speed).toBeCloseTo(4.384, 3);
    let start = 0;
    clip.frames.forEach(({ sprite, sourceFrame, startUs, durationUs }, i) => {
      const page = clip.pages[sprite.page];
      expect(sourceFrame).toBe(i);
      expect(startUs).toBe(start);
      expect(startUs).toBe(Math.round((sourceFrame * 1_000_000) / 24));
      expect(durationUs).toBeGreaterThan(0);
      expect(sprite.x + clip.rect.width).toBeLessThanOrEqual(page.width);
      expect(sprite.y + clip.rect.height).toBeLessThanOrEqual(page.height);
      start += durationUs;
    });
    expect(start).toBe(clip.durationUs);
    expect(petStage.width / petStage.height).toBeCloseTo(484 / 581);
    expect(petStage.height - petStage.inset).toBeGreaterThan(petStage.standingHeight);
  });

  it('加速只改变时间，切页不漏帧，动作完成后释放每张图集', async () => {
    vi.useFakeTimers();
    vi.stubGlobal('window', globalThis);
    const sheets = clip.pages.map((page) => ({ ...page, close: vi.fn() }));
    const calls: (typeof clip.frames)[number]['sprite'][] = [];
    const times: number[] = [];
    const pages = [...new Set(clip.frames.map((f) => f.sprite.page))];
    vi.stubGlobal('fetch', async () => ({ ok: true, blob: async () => new Blob() }));
    vi.stubGlobal('createImageBitmap', async () => sheets[pages.shift()!]);
    const ctx = {
      clearRect() {},
      drawImage(sheet: (typeof sheets)[number], x: number, y: number) {
        expect(sheet.close).not.toHaveBeenCalled();
        calls.push({ page: sheets.indexOf(sheet), x, y });
        times.push(performance.now());
      },
      getImageData: () => ({}),
    };
    const canvas = { getContext: () => ctx, dataset: {} } as unknown as HTMLCanvasElement;
    const transition = rules.transitions.seated;
    const playback = playClip(
      transition,
      canvas,
      new AbortController().signal,
      { matches: false } as MediaQueryList,
      vi.fn(),
      vi.fn(),
    );
    await vi.advanceTimersByTimeAsync(100);
    expect(calls.length).toBeGreaterThan(0);
    expect(pages).toEqual([2]);
    await vi.advanceTimersByTimeAsync(1600);
    expect(sheets[0].close).toHaveBeenCalledTimes(1);
    expect(sheets[1].close).not.toHaveBeenCalled();
    expect(pages).toHaveLength(0);
    await vi.runAllTimersAsync();
    await playback;
    expect(calls).toEqual(clip.frames.map((f) => f.sprite));
    expect(times[0]).toBe(0);
    clip.frames.forEach((f, i) => {
      expect(Math.abs(times[i] - f.startUs / 1000 / transition.speed)).toBeLessThan(1.01);
    });
    sheets.forEach((page) => expect(page.close).toHaveBeenCalledTimes(1));
  });

  it('预读下一页时拖离任务栏，迟到的位图也只释放一次且不再绘制', async () => {
    vi.useFakeTimers();
    vi.stubGlobal('window', globalThis);
    const sheets = clip.pages.map((page) => ({ ...page, close: vi.fn() }));
    const control = new AbortController();
    let finish!: (page: (typeof sheets)[number]) => void;
    const late = new Promise<(typeof sheets)[number]>((resolve) => {
      finish = resolve;
    });
    const decode = vi.fn().mockResolvedValueOnce(sheets[0]).mockReturnValueOnce(late);
    vi.stubGlobal('fetch', async () => ({ ok: true, blob: async () => new Blob() }));
    vi.stubGlobal('createImageBitmap', decode);
    const ctx = { clearRect() {}, drawImage: vi.fn(), getImageData: () => ({}) };
    const canvas = { getContext: () => ctx, dataset: {} } as unknown as HTMLCanvasElement;
    const playback = playClip(
      rules.transitions.seated,
      canvas,
      control.signal,
      { matches: false } as MediaQueryList,
      vi.fn(),
      vi.fn(),
    );
    await vi.advanceTimersByTimeAsync(10);
    expect(decode).toHaveBeenCalledTimes(2);
    expect(ctx.drawImage).toHaveBeenCalledTimes(1);
    control.abort();
    await expect(playback).rejects.toBe(control.signal.reason);
    expect(sheets[0].close).toHaveBeenCalledTimes(1);
    finish(sheets[1]);
    await vi.runAllTimersAsync();
    expect(sheets[1].close).toHaveBeenCalledTimes(1);
    expect(ctx.drawImage).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('减少动态效果时只解码末帧所在页，不读取其余图集', async () => {
    const final = clip.frames.at(-1)!.sprite;
    const sheet = { ...clip.pages[final.page], close: vi.fn() };
    const fetchPage = vi.fn(async () => ({ ok: true, blob: async () => new Blob() }));
    vi.stubGlobal('fetch', fetchPage);
    vi.stubGlobal('createImageBitmap', async () => sheet);
    const ctx = { clearRect() {}, drawImage: vi.fn(), getImageData: () => ({}) };
    const canvas = { getContext: () => ctx, dataset: {} } as unknown as HTMLCanvasElement;
    await playClip(
      rules.transitions.seated,
      canvas,
      new AbortController().signal,
      { matches: true } as MediaQueryList,
      vi.fn(),
      vi.fn(),
    );
    expect(fetchPage).toHaveBeenCalledTimes(1);
    expect(fetchPage).toHaveBeenCalledWith(expect.stringContaining(sheet.file), expect.anything());
    expect(ctx.drawImage).toHaveBeenCalledTimes(1);
    expect(ctx.drawImage.mock.calls[0].slice(0, 3)).toEqual([sheet, final.x, final.y]);
    expect(sheet.close).toHaveBeenCalledTimes(1);
  });

  it('坐稳后才单独启动眼睑时钟，睁眼等待期间没有逐帧唤醒', () => {
    const eyes = blinkTimeline(() => 0.5);
    expect(eyes(0)).toEqual({ lid: 0, due: 2200 });
    expect(eyes(2255)).toEqual({ lid: 4, due: 2310 });
    expect(eyes(2410).due).toBeGreaterThan(5000);
    expect(eyes(86_400_000).lid).toBe(0);
  });
});
