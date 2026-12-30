import { afterEach, describe, expect, it, vi } from 'vitest';
import book from '../assets/pet/reading/actor/animation.json';
import bookHeads from '../assets/pet/reading/actor/heads.json';
import reading from '../assets/pet/reading/scene.json';
import notice from '../assets/pet/reminder/actor/animation.json';
import noticeHeads from '../assets/pet/reminder/actor/heads.json';
import actor from '../assets/pet/spell/actor/animation.json';
import heads from '../assets/pet/spell/actor/heads.json';
import cloud from '../assets/pet/spell/cloud/animation.json';
import scene from '../assets/pet/spell/scene.json';
import { playSpell, spellCloud, spellDuration } from './petSpell';
import { readingPlayer, readingTimeline } from './petReading';
import { reminderPlayer, reminderProgress, reminderDuration, reminderStage } from './petReminder';
import cue from '../assets/pet/reminder/scene.json';
import viewport from '../assets/pet/standing-stage.json';
import { standingStage, type StandingPlayer } from './petStanding';
import type { PetHead } from './types';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

function stage(play: StandingPlayer = playSpell, person = actor) {
  vi.useFakeTimers();
  vi.stubGlobal('window', globalThis);
  vi.stubGlobal('Path2D', class {});
  vi.stubGlobal('Image', class { async decode() {} });
  const sheets: { file: string; close: ReturnType<typeof vi.fn> }[] = [];
  let peak = 0;
  vi.stubGlobal('fetch', async (url: string) => ({ ok: true, blob: async () => url }));
  vi.stubGlobal('createImageBitmap', async (url: string) => {
    const clip = url.includes('/cloud/') ? cloud : person;
    const page = clip.pages.find((p) => url.includes('/' + p.file))!;
    const sheet = { ...page, close: vi.fn(), person: clip === person };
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
  const start = () => play(canvas, controller.signal, head, begin, publish);
  return { start, controller, head, context, canvas, sheets, begin, publish, peak: () => peak };
}

describe('到期挥杖', () => {
  it('保留每格原片时序和脚底，三种头型与杖头都在专用画布内', () => {
    const { frames, rect, pages } = notice;
    expect(frames).toHaveLength(145);
    expect(noticeHeads.positions).toHaveLength(frames.length);
    expect(noticeHeads.positions[0]).toEqual(noticeHeads.positions.at(-1));
    let us = 0;
    for (const [i, frame] of frames.entries()) {
      const { page, x, y } = frame.sprite;
      expect(frame.sourceFrame).toBe(i);
      expect(frame.startUs).toBe(us);
      expect(x + rect.width).toBeLessThanOrEqual(pages[page].width);
      expect(y + rect.height).toBeLessThanOrEqual(pages[page].height);
      expect(noticeHeads.positions[i].every(Number.isFinite)).toBe(true);
      us += frame.durationUs;
    }
    expect(reminderDuration).toBe(us / 1000);
    const { x, y, width, height } = noticeHeads.bounds;
    const { anchor: [cx, cy], scale } = viewport;
    const foot = reminderStage.height - reminderStage.inset;
    expect(Math.max(cx - x, x + width - cx) * scale).toBeLessThan(reminderStage.width / 2);
    expect((cy - y) * scale).toBeLessThan(foot);
    expect((y + height - cy) * scale).toBeLessThan(reminderStage.inset);
    expect(reminderStage.width * 1.5).toBeLessThanOrEqual(480);
    expect(cue.foreground.flatMap((group) => group.frames)).toEqual(frames.map((f) => f.sourceFrame));
  });

  it('先把法杖移到左侧，再按实测位置从左往右展开，收杖时不倒卷', () => {
    const values = notice.frames.map((_, i) => reminderProgress(i));
    expect(values.slice(0, 34).every((v) => v === null)).toBe(true);
    expect(values[34]).toBe(0);
    expect(values[45]).toBe(0);
    expect(values[62]).toBeCloseTo((218 - 98) / (469 - 98));
    expect(values[71]).toBeCloseTo((293 - 98) / (469 - 98));
    expect(values[88]).toBeLessThan(1);
    expect(values.slice(89).every((v) => v === 1)).toBe(true);
    const travel = values.filter((v) => v !== null);
    expect(travel).toEqual([...travel].sort((a, b) => a - b));
  });

  it('按实际画出的帧同步，换头饰时不中断，结束后释放所有图集', async () => {
    const reveal = vi.fn();
    const { start, canvas, head, begin, peak, sheets, context, publish } =
      stage(reminderPlayer(reveal), notice);
    const work = start();
    await vi.advanceTimersByTimeAsync(1290);
    expect(canvas.dataset.pose).toBe('reminder');
    expect(canvas.width).toBe(reminderStage.width * 2);
    expect(canvas.height).toBe(reminderStage.height * 2);
    expect(reveal).not.toHaveBeenCalled();
    for (const style of ['cat', 'hat', 'bare'] as const) {
      head.style = style;
      await vi.advanceTimersByTimeAsync(460);
      expect(canvas.dataset.head).toBe(style);
      expect(reveal).toHaveBeenLastCalledWith(reminderProgress(publish.mock.calls.length - 1));
    }
    expect(context.clip).toHaveBeenCalled();
    await vi.runAllTimersAsync();
    await work;
    expect(reveal).toHaveBeenLastCalledWith(1);
    expect(begin).toHaveBeenCalledOnce();
    expect(publish).toHaveBeenCalledTimes(notice.frames.length);
    expect(peak()).toBeLessThanOrEqual(2);
    sheets.forEach((sheet) => expect(sheet.close).toHaveBeenCalledOnce());
  });

  it('拖动中断后不再驱动新卷轴', async () => {
    const reveal = vi.fn();
    const { start, controller } = stage(reminderPlayer(reveal), notice);
    const work = start();
    await vi.advanceTimersByTimeAsync(2500);
    expect(reveal).toHaveBeenCalled();
    const n = reveal.mock.calls.length;
    controller.abort();
    await expect(work).rejects.toMatchObject({ name: 'AbortError' });
    await vi.runAllTimersAsync();
    expect(reveal).toHaveBeenCalledTimes(n);
  });
});

describe('偷偷看书', () => {
  const [first, end] = reading.loop;

  it('每格有头部定位，循环首尾同一姿势，书页、眼睑和杖尖都在图集内', () => {
    expect(book.frames).toHaveLength(241);
    expect(bookHeads.positions).toHaveLength(book.frames.length);
    expect(bookHeads.positions[first]).toEqual(bookHeads.positions[end - 1]);
    expect(bookHeads.positions[0]).toEqual(bookHeads.positions.at(-1));
    expect(bookHeads.positions.every((p) => p.every(Number.isFinite) && p[2] > 0)).toBe(true);
    let us = 0;
    for (const [index, frame] of book.frames.entries()) {
      const { page, x, y } = frame.sprite;
      expect(frame.sourceFrame).toBe(index);
      expect(frame.startUs).toBe(us);
      expect(x + book.rect.width).toBeLessThanOrEqual(book.pages[page].width);
      expect(y + book.rect.height).toBeLessThanOrEqual(book.pages[page].height);
      us += frame.durationUs;
    }
    expect(us).toBe(book.durationUs);
    expect(reading.foreground.flatMap((group) => group.frames).every((i) => book.frames[i])).toBe(true);
    for (const [start, stop] of reading.rests) {
      expect(stop).toBeGreaterThan(start);
      expect(stop).toBeLessThanOrEqual(end);
    }
  });

  it('连续阅读四十分钟，保持正向翻页、眨眼，结束只拿回一次法杖', () => {
    const finish = new AbortController();
    const seen = new Set<number>();
    const tail: number[] = [];
    let time = 0, turns = 0, blinks = 0, opens = 0;
    for (const f of readingTimeline(finish.signal, () => 0.5)) {
      seen.add(f.index);
      if (f.index === 0) opens++;
      if (f.index === first) turns++;
      if (f.index === 120) blinks++;
      if (f.index >= end) {
        expect(finish.signal.aborted).toBe(true);
        tail.push(f.index);
      }
      time += f.durationUs;
      if (time >= 40 * 60_000_000) finish.abort();
      if (time > 40 * 60_000_000 + 4_000_000) throw Error('未在手指放稳后退出');
    }
    expect([...seen].sort((a, b) => a - b)).toEqual(book.frames.map((f) => f.sourceFrame));
    expect(opens).toBe(1);
    expect(turns).toBeGreaterThan(40);
    expect(blinks).toBeGreaterThan(turns * 2);
    expect(tail).toEqual(book.frames.slice(end).map((f) => f.sourceFrame));
  });

  it.each([0, 37, 81, 96, 121, 157, 191, 221])('第 %i 帧收到收书请求，不从翻页半途跳走', (at) => {
    const finish = new AbortController();
    const after: number[] = [];
    let elapsed = 0;
    for (const f of readingTimeline(finish.signal, () => 0)) {
      if (finish.signal.aborted && f.index >= end) after.push(f.index);
      if (f.index === at || (at >= end && f.index === 187)) finish.abort();
      if (finish.signal.aborted) elapsed += f.durationUs;
      if (elapsed > 4_000_000) throw Error('收书不应等完整一轮');
    }
    expect(finish.signal.aborted).toBe(true);
    expect(after).toEqual(at === 0 ? [] : book.frames.slice(end).map((f) => f.sourceFrame));
  });

  it('首张图集还在解码时取消，迟到的位图只能释放，不能接管画布', async () => {
    const { start, controller, begin, publish } = stage(readingPlayer(new AbortController().signal), book);
    const sheet = { ...book.pages[0], close: vi.fn() };
    vi.stubGlobal('createImageBitmap', () => new Promise((resolve) => {
      setTimeout(() => resolve(sheet), 100);
    }));
    const work = start();
    const rejection = expect(work).rejects.toMatchObject({ name: 'AbortError' });
    await vi.advanceTimersByTimeAsync(30);
    controller.abort();
    await vi.runAllTimersAsync();
    await rejection;
    expect(begin).not.toHaveBeenCalled();
    expect(publish).not.toHaveBeenCalled();
    expect(sheet.close).toHaveBeenCalledOnce();
  });

  it('收书前反复翻页，换头不重拨时间线，静读不重复发送同一张命中轮廓', async () => {
    const finish = new AbortController();
    const { start, canvas, head, sheets, begin, context, publish, peak } = stage(readingPlayer(finish.signal), book);
    vi.spyOn(Math, 'random').mockReturnValue(0);
    const work = start();
    await vi.advanceTimersByTimeAsync(4000);
    expect(canvas.dataset.pose).toBe('reading');
    const count = publish.mock.calls.length;
    await vi.advanceTimersByTimeAsync(1000);
    expect(publish).toHaveBeenCalledTimes(count);
    head.style = 'cat';
    await vi.advanceTimersByTimeAsync(200);
    expect(canvas.dataset.head).toBe('cat');
    head.style = 'hat';
    await vi.advanceTimersByTimeAsync(65_000);
    expect(canvas.dataset.head).toBe('hat');
    expect(sheets.filter((s) => s.file === book.pages[5].file).length).toBeGreaterThan(2);
    expect(sheets.some((s) => s.file === book.pages.at(-1)!.file)).toBe(false);
    finish.abort();
    const done = vi.fn();
    void work.then(done);
    await vi.advanceTimersByTimeAsync(4000);
    expect(done).toHaveBeenCalledOnce();
    await work;
    expect(begin).toHaveBeenCalledOnce();
    expect(sheets.at(-1)?.file).toBe(book.pages.at(-1)!.file);
    expect(peak()).toBeLessThanOrEqual(2);
    expect(context.clip).toHaveBeenCalled();
    sheets.forEach((s) => expect(s.close).toHaveBeenCalledOnce());
    expect(vi.getTimerCount()).toBe(0);
  });

  it('拖动时立即停止翻页，不在新姿势上继续收书', async () => {
    const { start, controller, sheets, publish } = stage(readingPlayer(new AbortController().signal), book);
    const work = start();
    await vi.advanceTimersByTimeAsync(14_000);
    const count = publish.mock.calls.length;
    controller.abort();
    await expect(work).rejects.toBe(controller.signal.reason);
    await vi.runAllTimersAsync();
    expect(publish).toHaveBeenCalledTimes(count);
    sheets.forEach((sheet) => expect(sheet.close).toHaveBeenCalledOnce());
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe('站立施法', () => {
  it('施法与躲藏使用独立画幅，原图没有抽帧，前景路径和眼睛按格对齐', () => {
    expect(standingStage).toEqual({ width: 320, height: 288, inset: 4 });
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
    const lastEdge = launch + ((standingStage.width - from.x - cloud.rect.x * from.ratio) * 1000) / speed;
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
