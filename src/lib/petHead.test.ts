import { afterEach, describe, expect, it, vi } from 'vitest';
import { earAngles, earTimeline } from './earMotion';
import { headLayer, standingHead, type HeadPlayback } from './petHead';
import { playClip } from './petClip';
import posture from '../assets/pet/posture.json';
import sit from '../assets/pet/sit/animation.json';
import stand from '../assets/pet/stand/animation.json';
import peek from '../assets/pet/peek/animation.json';
import sitTrack from '../assets/pet/sit/heads.json';
import standTrack from '../assets/pet/stand/heads.json';
import peekTrack from '../assets/pet/peek/heads.json';
import type { PetHead } from './types';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('猫耳时钟', () => {
  it('双耳始终镜像开合，待机时有静止间隙，任意时刻的快摆都不超过原画安全角', () => {
    let still = 0;
    for (let ms = 0; ms < 7200; ms += 5) {
      const idle = earAngles(ms);
      if (!idle.left) still++;
      expect(idle.left + idle.right).toBe(0);
      expect(Math.abs(idle.right)).toBeLessThanOrEqual(4);
      for (const direction of ['out', 'in'] as const) {
        const fast = earAngles(ms, ms % 390, direction);
        expect(fast.left + fast.right).toBe(0);
        expect(Math.abs(fast.right)).toBeLessThanOrEqual(15);
      }
    }
    expect(still).toBeGreaterThan(720);
    expect(earAngles(1400)).toEqual({ left: -4, right: 4 });
    expect(earAngles(4500)).toEqual({ left: 3.5, right: -3.5 });
  });

  it('向外和向内都只转一次、停住再回位，不会越过目标来回弹', () => {
    for (const start of [0, 950, 1280, 1980, 4270, 5030, 7100]) {
      for (const direction of ['out', 'in'] as const) {
        const sign = direction === 'out' ? 1 : -1;
        const peak = direction === 'out' ? 15 : 12;
        let previous = earAngles(start).right * sign;
        for (let age = 0; age <= 360; age += 4) {
          const value = earAngles(start + age, age, direction).right * sign;
          if (age <= 96) expect(value).toBeGreaterThanOrEqual(previous);
          else if (age <= 180) expect(value).toBe(peak);
          else expect(value).toBeLessThanOrEqual(previous);
          previous = value;
        }
        expect(earAngles(start + 360, 360, direction)).toEqual(earAngles(start + 360));
      }
    }
  });

  it('朗读紧随文字到达时不重播，偶尔自发抖耳，慢摆不需要高频时钟', () => {
    const time = earTimeline(() => 0);
    time.twitch(0);
    time.twitch(100, 'in');
    expect(time.sample(127).left).toBe(-15);
    expect(time.sample(170).interval).toBeLessThan(20);
    expect(time.sample(614).interval).toBeGreaterThan(60);
    expect(time.sample(10_000).interval).toBeLessThan(20);
    expect(time.sample(10_127).left).toBe(-15);
    time.twitch(10_500, 'in');
    expect(time.sample(10_627)).toMatchObject({ left: 12, right: -12 });
  });

  it('站姿耳根与头部共用呼吸位移，坐稳和起身首帧对齐，探头裁到栏沿', () => {
    expect(standingHead(1070, 1470, 0)).toEqual([520, 624.5, 1, 0]);
    expect(standingHead(1070, 1470, 20)[1]).toBeCloseTo(609.5, 1);
    for (const [data, track] of [
      [sit, sitTrack],
      [stand, standTrack],
      [peek, peekTrack],
    ] as const) {
      expect(track.positions).toHaveLength(data.frames.length);
      expect(track.alternate).toHaveLength(data.pages.length);
      for (const point of track.positions) {
        if (point === null) continue;
        expect(point.every(Number.isFinite)).toBe(true);
        expect(point[2]).toBeGreaterThan(0);
      }
    }
    const [x, y, scale, angle] = sitTrack.positions.at(-1)!;
    expect(standTrack.positions[0]).toEqual([x, y + 40, scale, angle]);
    expect(peekTrack.clipY).toBe(peek.anchor.y);
  });
});

function mockCanvas() {
  vi.useFakeTimers();
  vi.stubGlobal('window', globalThis);
  vi.stubGlobal('document', { hidden: false });
  vi.stubGlobal(
    'Image',
    class {
      async decode() {}
    },
  );
  const ctx = {
    save() {},
    restore() {},
    scale() {},
    rotate() {},
    translate() {},
    beginPath() {},
    rect: vi.fn(),
    clip() {},
    clearRect() {},
    putImageData: vi.fn(),
    drawImage: vi.fn(),
    getImageData: () => ({}) as ImageData,
  };
  const canvas = { getContext: () => ctx, dataset: {}, width: 484, height: 581 };
  Object.assign(ctx, { canvas });
  return { canvas: canvas as unknown as HTMLCanvasElement, ctx };
}

describe('换头与动作合成', () => {
  it('摆耳从无耳底帧重画，裁剪线在舞台内，减少动态效果或换走后没有多余计时', async () => {
    const { canvas, ctx } = mockCanvas();
    const publish = vi.fn();
    const reduced = { matches: false };
    const layer = headLayer(canvas, reduced as MediaQueryList, publish);
    const pixels = {} as ImageData;
    const pos = standingHead(484, 581, 1);
    layer.present(pixels, pos);
    expect(vi.getTimerCount()).toBe(0);
    await layer.select('cat');
    layer.present(pixels, pos, 572);
    await vi.advanceTimersByTimeAsync(210);
    expect(ctx.rect).toHaveBeenCalledWith(0, 0, 484, 572);
    expect(ctx.putImageData.mock.calls.length).toBeGreaterThan(8);
    expect(ctx.putImageData.mock.calls.every(([p]) => p === pixels)).toBe(true);
    expect(vi.getTimerCount()).toBe(1);
    reduced.matches = true;
    layer.present(pixels, pos);
    expect(vi.getTimerCount()).toBe(0);
    reduced.matches = false;
    layer.present(pixels, pos);
    await layer.select('bare');
    expect(vi.getTimerCount()).toBe(0);
    layer.dispose();
  });

  it('新无帽片可以只给定位值，自动合成前后帽檐，预加载途中切回帽子不会闪回猫耳', async () => {
    const { canvas, ctx } = mockCanvas();
    const layer = headLayer(canvas, { matches: false } as MediaQueryList, vi.fn());
    const pending = layer.select('cat');
    await layer.select('hat');
    expect(await pending).toBe(false);
    layer.present({} as ImageData, [204, 308, 0.35, 0.12], undefined, true);
    expect(layer.style).toBe('hat');
    expect(ctx.drawImage).toHaveBeenCalledTimes(2);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('解码期间切换头型只显示最后一次选择，取消动作后晚到的图集会被关闭', async () => {
    const { canvas } = mockCanvas();
    const ready = { matches: true } as MediaQueryList;
    let style: PetHead = 'hat';
    const present = vi.fn();
    const head: HeadPlayback = {
      get style() {
        return style;
      },
      present,
    };
    const page = () => ({ ...sit.pages.at(-1)!, close: vi.fn() });
    const oldSheet = page(),
      newSheet = page(),
      cancelled = page();
    const read = vi.fn(async () => ({ ok: true, blob: async () => new Blob() }));
    vi.stubGlobal('fetch', read);
    const abort = new AbortController();
    const decode = vi
      .fn()
      .mockImplementationOnce(async () => {
        style = 'cat';
        return oldSheet;
      })
      .mockResolvedValueOnce(newSheet)
      .mockImplementationOnce(async () => {
        abort.abort();
        return cancelled;
      });
    vi.stubGlobal('createImageBitmap', decode);
    const play = () =>
      playClip(posture.transitions.seated, canvas, abort.signal, ready, vi.fn(), vi.fn(), head);
    await play();
    expect(present).toHaveBeenCalledTimes(1);
    expect(decode).toHaveBeenCalledTimes(2);
    expect(oldSheet.close).toHaveBeenCalledTimes(1);
    expect(newSheet.close).toHaveBeenCalledTimes(1);
    await expect(play()).rejects.toMatchObject({ name: 'AbortError' });
    expect(present).toHaveBeenCalledTimes(1);
    expect(cancelled.close).toHaveBeenCalledTimes(1);
  });

  it('切换大图集的解码时间内原动作继续逐帧播放，准备好后再换', async () => {
    const { canvas, ctx } = mockCanvas();
    const reduced = { matches: false } as MediaQueryList;
    const layer = headLayer(canvas, reduced, vi.fn());
    const abort = new AbortController();
    let finish!: () => void;
    const waiting = new Promise<void>((resolve) => {
      finish = resolve;
    });
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({ ok: true, blob: async () => new Blob() })),
    );
    const current = { ...sit.pages[0], close: vi.fn() };
    const next = { ...sit.pages[1], close: vi.fn() };
    const alternate = { ...sit.pages[0], close: vi.fn() };
    vi.stubGlobal(
      'createImageBitmap',
      vi
        .fn()
        .mockResolvedValueOnce(current)
        .mockResolvedValueOnce(next)
        .mockImplementationOnce(async () => {
          await waiting;
          return alternate;
        })
        .mockResolvedValueOnce({ ...sit.pages[1], close: vi.fn() }),
    );
    const playing = playClip(
      posture.transitions.seated,
      canvas,
      abort.signal,
      reduced,
      vi.fn(),
      vi.fn(),
      layer,
    );
    await vi.advanceTimersByTimeAsync(20);
    const changing = layer.select('bare');
    await vi.advanceTimersByTimeAsync(140);
    expect(layer.style).toBe('hat');
    expect(ctx.drawImage.mock.calls.filter(([sheet]) => sheet === current).length).toBeGreaterThan(
      3,
    );
    finish();
    expect(await changing).toBe(true);
    await vi.advanceTimersByTimeAsync(50);
    expect(ctx.drawImage.mock.calls.at(-1)?.[0]).toBe(alternate);
    expect(current.close).toHaveBeenCalledTimes(1);
    abort.abort();
    await expect(playing).rejects.toMatchObject({ name: 'AbortError' });
    expect(alternate.close).toHaveBeenCalledTimes(1);
    expect(layer.prepare).toBeUndefined();
  });

  it('坐稳后在无帽与猫耳之间不重新解码，换到底片另一面时临时位图及时释放', async () => {
    const { canvas, ctx } = mockCanvas();
    let style: PetHead = 'bare';
    const head: HeadPlayback = {
      get style() {
        return style;
      },
      present: vi.fn(),
    };
    const first = { ...sit.pages[2], close: vi.fn() };
    const second = { ...sit.pages[2], close: vi.fn() };
    const read = vi.fn(async () => ({ ok: true, blob: async () => new Blob() }));
    vi.stubGlobal('fetch', read);
    vi.stubGlobal(
      'createImageBitmap',
      vi.fn().mockResolvedValueOnce(first).mockResolvedValueOnce(second),
    );
    const abort = new AbortController();
    const seated = await playClip(
      posture.transitions.seated,
      canvas,
      abort.signal,
      { matches: true } as MediaQueryList,
      vi.fn(),
      vi.fn(),
      head,
    );
    expect(first.close).toHaveBeenCalledTimes(1);
    style = 'cat';
    await seated.refreshHead();
    expect(read).toHaveBeenCalledTimes(1);
    expect(ctx.putImageData).toHaveBeenCalledTimes(1);
    style = 'hat';
    const loading = seated.refreshHead();
    seated(4);
    seated(0);
    expect(ctx.putImageData).toHaveBeenCalledTimes(1);
    expect(head.present).toHaveBeenCalledTimes(2);
    await loading;
    expect(head.present).toHaveBeenCalledTimes(3);
    expect(read).toHaveBeenCalledTimes(2);
    expect(second.close).toHaveBeenCalledTimes(1);
    abort.abort();
    style = 'bare';
    await seated.refreshHead();
    expect(read).toHaveBeenCalledTimes(2);
  });
});
