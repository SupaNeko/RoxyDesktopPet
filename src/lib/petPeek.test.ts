import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import sit from '../assets/pet/sit/animation.json';
import stand from '../assets/pet/stand/animation.json';
import peek from '../assets/pet/peek/animation.json';
import heads from '../assets/pet/peek/heads.json';
import rules from '../assets/pet/posture.json';
import { clipOrigin, petStage, sinkSeated } from './petClip';
import { petSpeech, taskbarPeek } from './petPeek';
import { glidePet } from './api';

vi.mock('./petGlideArt', () => ({ loadGlideArt: async () => vi.fn() }));
vi.mock('./api', () => ({ glidePet: vi.fn(async () => 'moved') }));

const motion = { matches: false } as MediaQueryList;
beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  vi.stubGlobal('window', globalThis);
  vi.stubGlobal('document', { hidden: false });
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('跨动作坐标', () => {
  it('起身和坐下对齐同一脚底，所有杖尖、指尖均在画布内', () => {
    expect(stand.frames).toHaveLength(121);
    expect(stand.frames.map((f) => f.startUs)).toEqual(sit.frames.map((f) => f.startUs));
    expect(stand.frames.map((f) => f.sourceFrame)).toEqual(sit.frames.map((f) => f.sourceFrame));
    expect(stand.anchor.y - sit.anchor.y).toBe(40);
    for (const clip of [sit, stand, peek]) {
      const origin = clipOrigin(clip);
      expect(origin.x + clip.anchor.x - clip.rect.x).toBe(242);
      expect(origin.y + clip.anchor.y - clip.rect.y).toBe(572);
      expect(origin.x).toBeGreaterThanOrEqual(0);
      expect(origin.y).toBeGreaterThanOrEqual(0);
      expect(origin.x + clip.rect.width).toBeLessThanOrEqual(484);
      expect(origin.y + clip.rect.height).toBeLessThanOrEqual(581);
      for (const { sprite } of clip.frames) {
        const sheet = clip.pages[sprite.page];
        expect(sprite.x + clip.rect.width).toBeLessThanOrEqual(sheet.width);
        expect(sprite.y + clip.rect.height).toBeLessThanOrEqual(sheet.height);
      }
    }
    // 最高 150% 角色缩放并预留物理像素取整误差。
    expect(petStage.inset * 1.5 + 2).toBeLessThan(rules.taskbar.minDepthPx);
    const scale = petStage.height / 581;
    expect(petStage.peekHeight).toBeCloseTo((peek.anchor.y - peek.rect.y) * scale);
    expect(petStage.height - petStage.peekHeight - petStage.inset).toBeCloseTo(
      clipOrigin(peek).y * scale,
    );
  });

  it('下沉只复制锚点以上的行，最后全透明，不能从上屏掉到下屏', async () => {
    const draw = vi.fn();
    const publish = vi.fn();
    const ctx = {
      putImageData: draw,
      clearRect: vi.fn(),
      getImageData: () => ({}),
    } as unknown as CanvasRenderingContext2D;
    const work = sinkSeated(ctx, new AbortController().signal, motion, publish);
    await vi.runAllTimersAsync();
    await work;
    expect(draw.mock.calls.length).toBeGreaterThan(28);
    for (const [, x, y, sx, sy, w, h] of draw.mock.calls) {
      expect([x, sx, sy, w]).toEqual([0, 0, 0, 484]);
      expect(y + h).toBe(572);
    }
    expect(publish.mock.calls.length).toBe(draw.mock.calls.length + 1);
  });

  it('探头分段首尾相接，待机和说话各自只需一页', () => {
    let index = 0;
    for (const [name, [from, end]] of Object.entries(peek.segments)) {
      expect(from).toBe(index);
      expect(end).toBeGreaterThan(from);
      const frames = peek.frames.slice(from, end);
      expect(new Set(frames.map((f) => f.sprite.page)).size).toBe(1);
      if (name === 'idle' || name === 'talk' || name === 'watch')
        expect(frames[0].sprite).toEqual(frames.at(-1)!.sprite);
      index = end;
    }
    expect(index).toBe(peek.frames.length);
  });

  it('回话的往返共用原画，脸持续在栏沿上方，眼心无向下躲藏或瞬移', () => {
    const [from, end] = peek.segments.raise;
    const [back, stop] = peek.segments.lower;
    const up = peek.frames.slice(from, end);
    const down = peek.frames.slice(back, stop);
    expect(up.length).toBeGreaterThanOrEqual(5);
    expect(up.map((f) => f.sprite)).toEqual(down.map((f) => f.sprite).reverse());
    const points = heads.positions.slice(from, end);
    expect(points).toEqual(heads.positions.slice(back, stop).reverse());
    expect(points[0]).toEqual(heads.positions[peek.segments.idle[0]]);
    expect(points.at(-1)).toEqual(heads.positions[peek.segments.talk[0]]);
    for (const [i, point] of points.entries()) {
      expect(point![1]).toBeLessThan(peek.anchor.y - 18);
      if (i === 0) continue;
      const previous = points[i - 1]!;
      expect(point![1]).toBeLessThanOrEqual(previous[1]);
      expect(Math.hypot(point![0] - previous[0], point![1] - previous[1])).toBeLessThan(11);
    }
    for (const segment of [up, down])
      expect(segment.reduce((n, f) => n + f.durationUs, 0)).toBeLessThan(500000);
  });
});

function scene(reduced = false) {
  const controller = new AbortController();
  const drawn: number[] = [];
  const pages: { close: ReturnType<typeof vi.fn> }[] = [];
  vi.stubGlobal('fetch', async (url: string) => ({
    ok: true,
    blob: async () => Number(url.match(/atlas-(\d+)/)![1]),
  }));
  vi.stubGlobal('createImageBitmap', async (index: number) => {
    const sheet = { ...peek.pages[index], index, close: vi.fn() };
    pages.push(sheet);
    return sheet;
  });
  const ctx = {
    canvas: { width: 484, height: 581 },
    save() {},
    restore() {},
    rect() {},
    clip() {},
    beginPath() {},
    arc() {},
    fill() {},
    stroke() {},
    scale() {},
    ellipse() {},
    translate() {},
    rotate() {},
    moveTo() {},
    quadraticCurveTo() {},
    createRadialGradient: () => ({ addColorStop() {} }),
    clearRect() {},
    putImageData() {},
    getImageData: () => ({}),
    drawImage(sheet: { index: number }) {
      drawn.push(sheet.index);
    },
  };
  const canvas = { getContext: () => ctx, dataset: {} } as unknown as HTMLCanvasElement;
  const leave = vi.fn();
  const changed = vi.fn();
  const valid = vi.fn(async () => true);
  const player = taskbarPeek(
    rules.transitions.peeking,
    canvas,
    controller.signal,
    { matches: reduced } as MediaQueryList,
    vi.fn(),
    vi.fn(),
    valid,
    leave,
    undefined,
    changed,
  );
  return { controller, player, drawn, pages, leave, valid, canvas, changed };
}

describe('躲藏时的待机和说话', () => {
  it('入场尚未结束时的单击和短回复会保留，抬头只播一次', async () => {
    const { controller, player, drawn, canvas } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(900);
    player.tap();
    player.speak(true);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(2300);
    await ready;
    expect(canvas.dataset.pose).toBe('watching');
    const [first, end] = peek.segments.raise;
    expect(drawn.filter((i) => i === 2)).toHaveLength(end - first);
    expect(drawn).not.toContain(3);
    controller.abort();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('按需眨眼，抬头说话，结束后闭嘴停留，缩回后拖动释放解码页与时钟', async () => {
    const { controller, player, drawn, pages, canvas } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(2200);
    await ready;
    expect(canvas.dataset.pose).toBe('peeking');
    await vi.advanceTimersByTimeAsync(8200);
    expect(drawn).toContain(1);
    player.speak(true);
    await vi.advanceTimersByTimeAsync(2500);
    expect(canvas.dataset.pose).toBe('talking');
    expect(drawn).toContain(2);
    expect(drawn).toContain(3);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(9000);
    expect(canvas.dataset.pose).toBe('watching');
    expect(drawn).toContain(4);
    await vi.advanceTimersByTimeAsync(33000);
    expect(canvas.dataset.pose).toBe('peeking');
    controller.abort();
    await vi.advanceTimersByTimeAsync(0);
    pages.forEach((p) => expect(p.close).toHaveBeenCalledTimes(1));
    expect(vi.getTimerCount()).toBe(0);
  });

  it('短回复在抬头途中结束时仍然抬稳停留，不会立刻缩回', async () => {
    const { player, controller, drawn, canvas } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(2200);
    await ready;
    player.speak(true);
    await vi.advanceTimersByTimeAsync(320);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(2400);
    expect([...new Set(drawn)]).toEqual([0, 2]);
    expect(canvas.dataset.pose).toBe('watching');
    controller.abort();
  });

  it('连续短回复刷新抬头停留时间，眨眼或换头不重置计时', async () => {
    vi.spyOn(Math, 'random').mockReturnValue(0);
    const { player, controller, drawn, canvas } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(2200);
    await ready;
    player.speak(true);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(19000);
    expect(canvas.dataset.pose).toBe('watching');
    expect(drawn).toContain(4);
    expect(drawn).not.toContain(3);
    const raisedFrames = drawn.filter((page) => page === 2).length;
    player.speak(true);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(11000);
    player.refresh();
    await player.refreshHead();
    await vi.advanceTimersByTimeAsync(8900);
    expect(drawn.filter((page) => page === 2)).toHaveLength(raisedFrames);
    expect(canvas.dataset.pose).toBe('watching');
    await vi.advanceTimersByTimeAsync(1100);
    expect(canvas.dataset.pose).toBe('peeking');
    controller.abort();
  });

  it('朗读不受旧超时打断，从说完开始最长再待 40 秒，拖动会清空计时', async () => {
    vi.spyOn(Math, 'random').mockReturnValue(1);
    const { player, controller, canvas } = scene(true);
    await player.enter();
    player.speak(true);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(39000);
    expect(canvas.dataset.pose).toBe('watching');
    player.speak(true);
    await vi.advanceTimersByTimeAsync(65000);
    expect(canvas.dataset.pose).toBe('talking');
    player.speak(false);
    await vi.advanceTimersByTimeAsync(39999);
    expect(canvas.dataset.pose).toBe('watching');
    await vi.advanceTimersByTimeAsync(1);
    expect(canvas.dataset.pose).toBe('peeking');
    player.tap();
    await vi.advanceTimersByTimeAsync(10);
    controller.abort();
    player.tap();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('单击经同一段特效往返，关闭自动移动仍能变身和切换，回话会恢复正常探头', async () => {
    const { player, controller, canvas, changed, leave } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(2200);
    await ready;
    player.setActivity(false, false);
    player.tap();
    await vi.advanceTimersByTimeAsync(100);
    expect(canvas.dataset.pose).toBe('transforming');
    player.tap();
    await vi.advanceTimersByTimeAsync(3800);
    expect(canvas.dataset.pose).toBe('gliding');
    expect(canvas.dataset.direction).toMatch(/^(left|right)$/);
    expect(glidePet).not.toHaveBeenCalled();
    player.tap();
    await vi.advanceTimersByTimeAsync(200);
    expect(canvas.dataset.pose).toBe('transforming');
    await vi.advanceTimersByTimeAsync(450);
    expect(canvas.dataset.pose).toBe('peeking');
    expect(canvas.dataset.direction).toBeUndefined();
    player.selectForm(true);
    await vi.advanceTimersByTimeAsync(650);
    player.speak(true);
    await vi.advanceTimersByTimeAsync(2200);
    expect(canvas.dataset.pose).toBe('talking');
    expect(changed.mock.calls.flat()).toEqual(['gliding', 'peeking', 'gliding', 'peeking']);
    expect(leave).not.toHaveBeenCalled();
    controller.abort();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('悬停推迟自动变身，停步后继续眨眼，显示器失效时即使原地待机也会退出', async () => {
    vi.spyOn(Math, 'random').mockReturnValue(0);
    const { player, controller, canvas, valid, leave } = scene();
    const ready = player.enter();
    player.setActivity(true, true);
    await vi.advanceTimersByTimeAsync(181000);
    await ready;
    expect(canvas.dataset.pose).toBe('peeking');
    player.setActivity(true, false);
    await vi.advanceTimersByTimeAsync(89000);
    expect(canvas.dataset.pose).toBe('peeking');
    await vi.advanceTimersByTimeAsync(4300);
    expect(canvas.dataset.pose).toBe('gliding');
    expect(glidePet).toHaveBeenCalled();
    player.setActivity(true, true);
    vi.mocked(glidePet).mockClear();
    await vi.advanceTimersByTimeAsync(5000);
    expect(glidePet).not.toHaveBeenCalled();
    valid.mockResolvedValue(false);
    await vi.advanceTimersByTimeAsync(2100);
    expect(leave).toHaveBeenCalledOnce();
    controller.abort();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('减少动态效果时手动切换静帧，不启动移动和自动变身', async () => {
    const { player, controller, canvas } = scene(true);
    await player.enter();
    player.setActivity(true, false);
    await vi.advanceTimersByTimeAsync(185000);
    expect(canvas.dataset.pose).toBe('peeking');
    player.tap();
    await vi.advanceTimersByTimeAsync(1);
    expect(canvas.dataset.pose).toBe('gliding');
    await vi.advanceTimersByTimeAsync(10000);
    expect(glidePet).not.toHaveBeenCalled();
    player.selectForm(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(canvas.dataset.pose).toBe('peeking');
    controller.abort();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('Q 版原地待机也会在时间到达后自动变回，换头不会让计时推迟', async () => {
    vi.spyOn(Math, 'random').mockReturnValue(0);
    const { player, controller, canvas, changed, leave } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(2200);
    await ready;
    player.setActivity(false, false);
    player.selectForm(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(canvas.dataset.pose).toBe('gliding');
    const duration = rules.glide.minutes[0] * 60_000;
    await vi.advanceTimersByTimeAsync(duration - 2000);
    expect(canvas.dataset.pose).toBe('gliding');
    await player.refreshHead();
    await vi.advanceTimersByTimeAsync(2300);
    expect(canvas.dataset.pose).toBe('peeking');
    expect(changed.mock.calls.flat()).toEqual(['gliding', 'peeking']);
    expect(glidePet).not.toHaveBeenCalled();
    expect(leave).not.toHaveBeenCalled();
    controller.abort();
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each([100, 300, 3000])('拖动中断第 %i 毫秒的特效或移动，后续不会抢回画布', async (time) => {
    const { player, canvas, controller, leave, changed } = scene();
    const ready = player.enter();
    await vi.advanceTimersByTimeAsync(2200);
    await ready;
    player.setActivity(true, false);
    player.tap();
    await vi.advanceTimersByTimeAsync(time);
    controller.abort();
    canvas.dataset.pose = 'standing';
    vi.mocked(glidePet).mockClear();
    changed.mockClear();
    await vi.advanceTimersByTimeAsync(60000);
    expect(canvas.dataset.pose).toBe('standing');
    expect(canvas.dataset.direction).toBeUndefined();
    expect(glidePet).not.toHaveBeenCalled();
    expect(changed).not.toHaveBeenCalled();
    expect(leave).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('减少动态效果只切换静止帧，回落前任务栏失效则退出', async () => {
    const { player, controller, drawn, valid, leave } = scene(true);
    await player.enter();
    player.speak(true);
    await vi.advanceTimersByTimeAsync(20000);
    expect(drawn).toEqual([0, 2]);
    expect(vi.getTimerCount()).toBe(0);
    valid.mockResolvedValue(false);
    player.speak(false);
    await vi.advanceTimersByTimeAsync(40001);
    expect(leave).toHaveBeenCalledOnce();
    controller.abort();
  });

  it('真实语音可以延长文字动作，被打断的旧语音不能使新回复闭嘴', async () => {
    const change = vi.fn();
    const speech = petSpeech(change);
    speech.message('a', 5);
    speech.playback({ id: 'a', playing: true });
    await vi.advanceTimersByTimeAsync(13000);
    expect(change).toHaveBeenLastCalledWith(true);
    speech.playback({ id: 'b', playing: true });
    speech.playback({ id: 'a', playing: false });
    expect(change).toHaveBeenLastCalledWith(true);
    speech.playback({ id: 'b', playing: false });
    expect(change).toHaveBeenLastCalledWith(false);
    speech.message('text', 500);
    await vi.advanceTimersByTimeAsync(rules.peek.textMs[1]);
    expect(change).toHaveBeenLastCalledWith(false);
    speech.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });
});
