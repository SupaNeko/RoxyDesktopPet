import { afterEach, describe, expect, it, vi } from 'vitest';
import actor from '../assets/pet/spell/actor/animation.json';
import heads from '../assets/pet/spell/actor/heads.json';
import cloud from '../assets/pet/spell/cloud/animation.json';
import scene from '../assets/pet/spell/scene.json';
import { playSpell, spellCloud, spellDuration, spellStage } from './petSpell';
import type { PetHead } from './types';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

function stage() {
  vi.useFakeTimers();
  vi.stubGlobal('window', globalThis);
  vi.stubGlobal('Path2D', class {});
  vi.stubGlobal('Image', class { async decode() {} });
  const sheets: { file: string; close: ReturnType<typeof vi.fn> }[] = [];
  let peak = 0;
  vi.stubGlobal('fetch', async (url: string) => ({ ok: true, blob: async () => url }));
  vi.stubGlobal('createImageBitmap', async (url: string) => {
    const clip = url.includes('/cloud/') ? cloud : actor;
    const page = clip.pages.find((p) => url.includes('/' + p.file))!;
    const sheet = { ...page, close: vi.fn(), person: clip === actor };
    sheets.push(sheet);
    peak = Math.max(peak, sheets.filter((s) => !s.close.mock.calls.length).length);
    return sheet;
  });
  const context = {
    clearRect() {},
    translate() {},
    save() {},
    restore() {},
    scale() {},
    rotate() {},
    clip: vi.fn(),
    drawImage: vi.fn(),
    getImageData: () => ({} as ImageData),
  };
  const canvas = { dataset: {}, getContext: () => context } as unknown as HTMLCanvasElement;
  const controller = new AbortController();
  const begin = vi.fn();
  const publish = vi.fn();
  const head = { style: 'bare' as PetHead };
  const start = () => playSpell(canvas, controller.signal, head, begin, publish);
  return { start, controller, head, context, sheets, begin, publish, peak: () => peak };
}

describe('站立施法', () => {
  it('施法与躲藏使用独立画幅，原图没有抽帧，前景路径和眼睛按格对齐', () => {
    expect(spellStage).toEqual({ width: 320, height: 288, inset: 4 });
    expect(actor.frames).toHaveLength(193);
    expect(heads.positions).toHaveLength(actor.frames.length);
    expect(cloud.pages).toHaveLength(1);
    expect(cloud.segments.gather).toEqual([0, 72]);
    expect(cloud.segments.rolling).toEqual([72, cloud.frames.length]);
    for (const clip of [actor, cloud]) {
      let us = 0;
      for (const [i, frame] of clip.frames.entries()) {
        const { x, y, page } = frame.sprite;
        expect(frame.sourceFrame).toBe(i);
        expect(frame.startUs).toBe(us);
        expect(x + clip.rect.width).toBeLessThanOrEqual(clip.pages[page].width);
        expect(y + clip.rect.height).toBeLessThanOrEqual(clip.pages[page].height);
        us += frame.durationUs;
      }
      expect(us).toBe(clip.durationUs);
    }
    expect(heads.positions.every((p) => p.every(Number.isFinite) && p[2] > 0)).toBe(true);
    const overlap = scene.foreground.flatMap((f) => f.frames);
    expect(new Set(overlap).size).toBe(overlap.length);
    expect(overlap.every((i) => actor.frames[i])).toBe(true);
    expect(overlap).toContain(124);
    const pixels = actor.pages[0].width * actor.pages[0].height * 2 +
      cloud.pages[0].width * cloud.pages[0].height;
    expect(pixels * 4).toBeLessThan(55 * 1024 ** 2);
  });

  it('先聚拢再翻滚，横挥时开始匀速飞离，到边缘只裁掉越界部分', () => {
    const { gather, formed, launch, speed } = scene.timing;
    expect(spellCloud(gather - 1)).toBeNull();
    expect(spellCloud(gather)?.i).toBe(0);
    expect(spellCloud(formed)?.i).toBe(cloud.segments.rolling[0]);
    const from = spellCloud(launch)!;
    expect(spellCloud(launch - 1)?.x).toBe(from.x);
    for (const dt of [5, 107, 706, 1111, 1230]) {
      const at = spellCloud(launch + dt)!;
      expect(at.x - from.x).toBeCloseTo((speed * dt) / 1000);
      expect(at.y).toBe(from.y);
    }
    const lastEdge = launch + ((spellStage.width - from.x - cloud.rect.x * from.ratio) * 1000) / speed;
    expect(spellCloud(lastEdge - 1)).not.toBeNull();
    expect(spellCloud(lastEdge + 1)).toBeNull();
    expect(spellCloud(spellDuration)).toBeNull();
  });

  it('按原始时间播放并保留每格，换头不用重读底片，结束释放全部位图', async () => {
    const { head, start, sheets, context, begin, publish, peak } = stage();
    const work = start();
    await vi.advanceTimersByTimeAsync(2000);
    head.style = 'cat';
    await vi.advanceTimersByTimeAsync(2100);
    head.style = 'hat';
    await vi.runAllTimersAsync();
    await work;
    expect(performance.now()).toBeCloseTo(Math.ceil(spellDuration), 0);
    expect(begin).toHaveBeenCalledOnce();
    expect(context.clip).toHaveBeenCalled();
    expect(publish.mock.calls.length).toBeGreaterThan(193);
    const seen = new Set<string>();
    for (const [image, x, y] of context.drawImage.mock.calls)
      if (image.person) seen.add([image.file, x, y].join());
    expect([...seen]).toEqual(actor.frames.map(({ sprite: { page, x, y } }) =>
      [actor.pages[page].file, x, y].join(),
    ));
    expect(sheets).toHaveLength(actor.pages.length + 1);
    expect(peak()).toBeLessThanOrEqual(3);
    sheets.forEach((s) => expect(s.close).toHaveBeenCalledOnce());
    expect(vi.getTimerCount()).toBe(0);
  });

  it('挥杖中断后停止绘制并释放预读页，取消不能污染下一姿势', async () => {
    const { start, controller, sheets, publish } = stage();
    const work = start();
    await vi.advanceTimersByTimeAsync(5650);
    const count = publish.mock.calls.length;
    controller.abort();
    await expect(work).rejects.toBe(controller.signal.reason);
    await vi.runAllTimersAsync();
    expect(publish).toHaveBeenCalledTimes(count);
    sheets.forEach((s) => expect(s.close).toHaveBeenCalledOnce());
    expect(vi.getTimerCount()).toBe(0);
  });

  it('乌云读取失败不接管呼吸画布，并回收已就绪的人物图集', async () => {
    const { start, sheets, begin } = stage();
    vi.stubGlobal('fetch', async (url: string) => ({
      ok: !url.includes('/cloud/'),
      blob: async () => url,
    }));
    await expect(start()).rejects.toThrow('读取动作图集失败');
    expect(begin).not.toHaveBeenCalled();
    expect(sheets).toHaveLength(1);
    expect(sheets[0].close).toHaveBeenCalledOnce();
  });
});
