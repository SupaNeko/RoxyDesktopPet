import { afterEach, describe, expect, it, vi } from 'vitest';
import { controlsHover } from './petControls';
import { nextHead } from './petHead';
import { postureCycle, type PetPose, type RestPose, type Transition } from './petPosture';
import rules from '../assets/pet/posture.json';

afterEach(() => vi.useRealTimers());

describe('身旁的独立按钮', () => {
  it('只有碰到人物才能展开，跨窗短暂离开不会闪烁，收起后不能从透明处激活', () => {
    vi.useFakeTimers();
    const show = vi.fn();
    const hover = controlsHover(show);
    hover.panel(true);
    expect(show).not.toHaveBeenCalled();
    hover.pet(true);
    hover.pet(false);
    vi.advanceTimersByTime(190);
    hover.panel(true);
    vi.advanceTimersByTime(10_000);
    hover.panel(false);
    hover.pet(true);
    expect(show.mock.calls).toEqual([[true]]);
    hover.pet(false);
    vi.advanceTimersByTime(500);
    hover.panel(true);
    expect(show.mock.calls).toEqual([[true], [false]]);
    hover.pet(true);
    hover.dismiss();
    expect(show.mock.calls).toEqual([[true], [false], [true], [false]]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('头饰每点一次换一档', () => {
    expect(nextHead('hat')).toBe('cat');
    expect(nextHead('cat')).toBe('bare');
    expect(nextHead('bare')).toBe('hat');
  });
});

function setup(safe = true) {
  vi.useFakeTimers();
  const steps: string[] = [];
  const selected: PetPose[] = [];
  const render = vi.fn(async (pose: RestPose, clip: Transition | null) => {
    steps.push(clip?.clip ?? '直接' + pose);
    if (clip) await new Promise<void>((resolve) => setTimeout(resolve, 100));
    return pose;
  });
  const dock = vi.fn(async () => {
    steps.push('吸附');
    await new Promise<void>((resolve) => setTimeout(resolve, 10));
    return safe;
  });
  const play = vi.fn((signal: AbortSignal, finish: AbortSignal) => new Promise<void>((resolve) => {
    steps.push('拿书');
    finish.addEventListener('abort', () => {
      steps.push('收书');
      setTimeout(resolve, 200);
    });
    signal.addEventListener('abort', () => resolve());
  }));
  const cycle = postureCycle(render, () => 0, undefined, [{ reading: true, play }], {
    changed: (pose) => selected.push(pose), dock,
  });
  return { cycle, play, steps, selected, dock };
}

describe('手选姿势', () => {
  it('坐下后看书要先起身，看书时切到坐下要先合书，不等待下一轮自动播放', async () => {
    const { cycle, steps, selected, play } = setup();
    cycle.select('seated');
    await vi.advanceTimersByTimeAsync(100);
    cycle.select('reading');
    await vi.advanceTimersByTimeAsync(100);
    expect(steps).toEqual(['sit', 'stand', '拿书']);
    cycle.select('reading');
    expect(play).toHaveBeenCalledOnce();
    cycle.select('seated');
    await vi.advanceTimersByTimeAsync(199);
    expect(steps.at(-1)).toBe('收书');
    await vi.advanceTimersByTimeAsync(101);
    expect(steps).toEqual(['sit', 'stand', '拿书', '收书', 'sit']);
    expect(selected.at(-1)).toBe('seated');
    expect(vi.getTimerCount()).toBe(1);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('手选阅读沿用二十到四十分钟的退出规则，提前收书不丢失坐下计时', async () => {
    const { cycle, steps, selected } = setup();
    cycle.select('reading');
    await vi.advanceTimersByTimeAsync(rules.reading.minutes[0] * 60_000 - 1);
    expect(steps).toEqual(['拿书']);
    await vi.advanceTimersByTimeAsync(201);
    expect(steps).toEqual(['拿书', '收书']);
    expect(selected.at(-1)).toBe('standing');
    cycle.select('reading');
    cycle.select('standing');
    cycle.select('standing');
    await vi.advanceTimersByTimeAsync(200);
    expect(steps).toEqual(['拿书', '收书', '拿书', '收书']);
    expect(selected.at(-1)).toBe('standing');
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('手动躲藏先坐稳、吸附、再下沉，栏后直接回到坐姿', async () => {
    const { cycle, steps, selected } = setup();
    cycle.select('peeking');
    await vi.advanceTimersByTimeAsync(210);
    expect(steps).toEqual(['sit', '吸附', 'peek']);
    expect(vi.getTimerCount()).toBe(0);
    cycle.select('seated');
    await vi.advanceTimersByTimeAsync(0);
    expect(steps.at(-1)).toBe('直接seated');
    expect(selected.at(-1)).toBe('seated');
    expect(vi.getTimerCount()).toBe(1);
    cycle.dispose();
  });

  it('任务栏失效时保留坐姿，吸附期间拖走不会在空中下沉', async () => {
    const { cycle, steps, selected } = setup(false);
    cycle.select('peeking');
    await vi.advanceTimersByTimeAsync(110);
    expect(steps).toEqual(['sit', '吸附']);
    expect(selected.at(-1)).toBe('seated');
    cycle.dispose();
    const next = setup();
    next.cycle.select('peeking');
    await vi.advanceTimersByTimeAsync(101);
    next.cycle.drag();
    next.cycle.drop({ atTaskbar: false });
    await vi.advanceTimersByTimeAsync(200);
    expect(next.steps).toEqual(['sit', '吸附', '直接standing']);
    next.cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('连续点选只在过渡终点取最后一次选择，开口会取消还没拿出的书', async () => {
    const { cycle, selected, steps } = setup();
    cycle.select('seated');
    cycle.select('peeking');
    cycle.select('reading');
    await vi.advanceTimersByTimeAsync(120);
    cycle.finishReading();
    await vi.advanceTimersByTimeAsync(100);
    expect(steps).toEqual(['sit', 'stand']);
    expect(selected.at(-1)).toBe('standing');
    cycle.select('reading');
    cycle.select('peeking');
    cycle.select('seated');
    await vi.advanceTimersByTimeAsync(300);
    expect(steps.slice(-3)).toEqual(['拿书', '收书', 'sit']);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });
});
