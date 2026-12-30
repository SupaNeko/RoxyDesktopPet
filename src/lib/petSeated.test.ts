import { afterEach, describe, expect, it, vi } from 'vitest';
import rules from '../assets/pet/posture.json';
import { postureCycle, type PetPose, type RestPose, type SeatedAction } from './petPosture';

const idle = rules.seatedActions.intervalMinutes[0] * 60_000;
const sleep = rules.seatedActions.napMinutes[0] * 60_000;
const seatedTime = rules.seatedMinutes[0] * 60_000;

function setup(atTaskbar?: () => Promise<boolean>) {
  vi.useFakeTimers();
  const states: PetPose[] = [];
  const render = vi.fn(async (pose: RestPose) => pose);
  const play = vi.fn(
    (kind: SeatedAction, signal: AbortSignal, wake: AbortSignal) =>
      new Promise<void>((resolve) => {
        const finish = () => setTimeout(resolve, 800);
        if (kind === 'stretching') finish();
        else wake.addEventListener('abort', finish, { once: true });
        signal.addEventListener('abort', () => resolve(), { once: true });
      }),
  );
  const cycle = postureCycle(
    render,
    () => 0,
    atTaskbar,
    [],
    {
      changed: (pose) => states.push(pose),
      dock: async () => true,
    },
    { play, duration: 12_000 },
  );
  cycle.select('seated');
  return { cycle, play, states, render };
}

afterEach(() => vi.useRealTimers());

describe('坐姿小动作', () => {
  it('空闲后打瞌睡，按时睡醒后换成伸懒腰，坐姿本身的截止时间不变', async () => {
    const { cycle, play, states, render } = setup();
    await vi.advanceTimersByTimeAsync(idle - 1);
    expect(play).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(states.at(-1)).toBe('dozing');
    const [, signal, wake] = play.mock.calls[0];
    await vi.advanceTimersByTimeAsync(sleep - 1);
    expect(wake.aborted).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(wake.reason).toBe('natural');
    expect(signal.aborted).toBe(false);
    await vi.advanceTimersByTimeAsync(800);
    expect(states.at(-1)).toBe('seated');
    await vi.advanceTimersByTimeAsync(idle);
    expect(states.at(-1)).toBe('stretching');
    await vi.advanceTimersByTimeAsync(seatedTime - idle * 2 - sleep - 800);
    expect(render.mock.calls.map(([name]) => name)).toEqual(['seated', 'standing']);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('点醒不会重入或顺带伸懒腰，下一次照常能手选', async () => {
    const { cycle, play, states } = setup();
    await vi.advanceTimersByTimeAsync(0);
    cycle.select('dozing');
    cycle.wake();
    cycle.wake();
    expect(play.mock.calls[0][2].reason).toBe('tap');
    await vi.advanceTimersByTimeAsync(801);
    expect(play).toHaveBeenCalledTimes(1);
    expect(states.at(-1)).toBe('seated');
    cycle.select('stretching');
    cycle.wake();
    expect(play.mock.calls[1][2].aborted).toBe(false);
    await vi.advanceTimersByTimeAsync(805);
    expect(states.at(-1)).toBe('seated');
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('伸懒腰或睡醒后才换姿势，快速改选时只执行最后一项', async () => {
    const { cycle, play, render } = setup();
    await vi.advanceTimersByTimeAsync(idle);
    cycle.select('stretching');
    expect(play.mock.calls[0][2].reason).toBe('change');
    await vi.advanceTimersByTimeAsync(799);
    expect(play).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(1);
    expect(play.mock.calls[1][0]).toBe('stretching');
    cycle.select('dozing');
    cycle.select('standing');
    await vi.advanceTimersByTimeAsync(800);
    expect(play).toHaveBeenCalledTimes(2);
    expect(render.mock.calls.map(([name]) => name)).toEqual(['seated', 'standing']);
    cycle.dispose();
  });

  it('开始对话会唤醒，交互中不再自动打瞌睡', async () => {
    const { cycle, play } = setup();
    await vi.advanceTimersByTimeAsync(idle);
    cycle.setBusy(true);
    expect(play.mock.calls[0][2].reason).toBe('attention');
    await vi.advanceTimersByTimeAsync(idle * 2);
    expect(play).toHaveBeenCalledOnce();
    cycle.setBusy(false);
    await vi.advanceTimersByTimeAsync(idle);
    expect(play.mock.calls[1][0]).toBe('stretching');
    cycle.dispose();
  });

  it('临近起身手选瞌睡，截止时先回到座位，不从低头帧直接跳到站姿', async () => {
    const { cycle, play, render } = setup();
    cycle.setBusy(true);
    await vi.advanceTimersByTimeAsync(seatedTime - 300);
    cycle.setBusy(false);
    cycle.select('dozing');
    await vi.advanceTimersByTimeAsync(300);
    const [, signal, wake] = play.mock.calls[0];
    expect(wake.reason).toBe('change');
    expect(signal.aborted).toBe(false);
    expect(render).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(800);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated', 'standing']);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('点选坐下休息仅结束瞌睡，不把离座倒计时调回起点', async () => {
    const { cycle, render } = setup();
    await vi.advanceTimersByTimeAsync(idle + 10);
    cycle.select('seated');
    await vi.advanceTimersByTimeAsync(seatedTime - idle - 10);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated', 'standing']);
    cycle.dispose();
  });

  it.each(['stretching', 'seated'] as const)(
    '临近离座时从瞌睡切换到 %s，最后仍能起身',
    async (choice) => {
      const { cycle, render, play } = setup();
      cycle.setBusy(true);
      await vi.advanceTimersByTimeAsync(seatedTime - 500);
      cycle.setBusy(false);
      cycle.select('dozing');
      cycle.select(choice);
      await vi.advanceTimersByTimeAsync(500);
      expect(render).toHaveBeenCalledOnce();
      await vi.advanceTimersByTimeAsync(1200);
      expect(play.mock.calls.map(([action]) => action)).toEqual(
        choice === 'stretching' ? ['dozing', 'stretching'] : ['dozing'],
      );
      expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated', 'standing']);
      cycle.dispose();
      expect(vi.getTimerCount()).toBe(0);
    },
  );

  it('检查任务栏时又手选伸腰，会收手后再检查一次，旧位置不能触发躲藏', async () => {
    let delayed!: (atTaskbar: boolean) => void;
    const atTaskbar = vi
      .fn(async () => false)
      .mockImplementationOnce(
        () =>
          new Promise<boolean>((resolve) => {
            delayed = resolve;
          }),
      );
    const { cycle, render } = setup(atTaskbar);
    cycle.setBusy(true);
    await vi.advanceTimersByTimeAsync(seatedTime);
    expect(atTaskbar).toHaveBeenCalledOnce();
    cycle.setBusy(false);
    cycle.select('stretching');
    delayed(true);
    await vi.advanceTimersByTimeAsync(700);
    expect(render).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(200);
    expect(atTaskbar).toHaveBeenCalledTimes(2);
    expect(render.mock.calls.map(([pose]) => pose)).toEqual(['seated', 'standing']);
    cycle.dispose();
  });

  it.each(['hidden', 'drag', 'dispose'])('%s 时立刻释放动作并取消原定闹钟', async (event) => {
    const { cycle, play } = setup();
    await vi.advanceTimersByTimeAsync(idle);
    const [, signal, wake] = play.mock.calls[0];
    if (event === 'hidden') cycle.setBusy(true, true);
    if (event === 'drag') cycle.drag();
    if (event === 'dispose') cycle.dispose();
    expect(signal.aborted).toBe(true);
    await vi.advanceTimersByTimeAsync(sleep + 100);
    expect(wake.aborted).toBe(false);
    cycle.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });
});
