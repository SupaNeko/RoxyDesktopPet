import { describe, expect, it } from 'vitest';
import actor from '../assets/pet/siesta/actor/animation.json';
import heads from '../assets/pet/siesta/actor/heads.json';
import scene from '../assets/pet/siesta/scene.json';
import { seatedTimeline, type SeatedFrame } from './petSeatedMotion';

function take(movie: Generator<SeatedFrame>, count: number) {
  return Array.from({ length: count }, () => {
    const next = movie.next();
    if (next.done) throw Error('动作提前结束');
    return next.value;
  });
}

const duration = (frames: SeatedFrame[]) => frames.reduce((us, f) => us + f.durationUs, 0);
const [first, end] = scene.sleep;

describe('抱膝小憩的原片时间线', () => {
  it('三个片段共享透明底片，所有帧都有头部轨迹、有效的图集位置和原时长', () => {
    expect(heads.positions).toHaveLength(actor.frames.length);
    let elapsed = 0;
    for (const [i, { startUs, durationUs, sprite }] of actor.frames.entries()) {
      const page = actor.pages[sprite.page];
      expect(startUs).toBe(elapsed);
      expect(durationUs).toBeGreaterThan(0);
      expect(sprite.x).toBeGreaterThanOrEqual(0);
      expect(sprite.y).toBeGreaterThanOrEqual(0);
      expect(sprite.x + actor.rect.width).toBeLessThanOrEqual(page.width);
      expect(sprite.y + actor.rect.height).toBeLessThanOrEqual(page.height);
      const point = heads.positions[i];
      expect(point).toHaveLength(4);
      expect(point.every(Number.isFinite)).toBe(true);
      expect(point[2]).toBeGreaterThan(0);
      elapsed += durationUs;
    }
    expect(elapsed).toBe(actor.durationUs);
    expect(scene.asleep).toBeLessThanOrEqual(first);
    expect(end).toBeLessThanOrEqual(scene.startle[0]);
    expect(scene.startle[1]).toBeLessThanOrEqual(scene.stretch[0]);
    expect(scene.stretch[1]).toBe(actor.frames.length);
    const intervals = scene.foreground.map(({ frames }) => frames);
    for (const [i, [a, b]] of intervals.entries()) {
      expect(a).toBeGreaterThanOrEqual(scene.stretch[0]);
      expect(b).toBeGreaterThan(a);
      expect(b).toBeLessThanOrEqual(scene.stretch[1]);
      if (i > 0) expect(a).toBe(intervals[i - 1][1]);
    }
  });

  it('只循环闭眼停格，呼吸首尾同姿且点醒不用新解码一页', () => {
    const wake = new AbortController();
    const movie = seatedTimeline('dozing', wake.signal);
    const entry = take(movie, first);
    expect(entry.every((f, i) => f.phase === 'settle' && f.index === i)).toBe(true);
    const loop = take(movie, end - first);
    expect(loop.every((f, i) => f.phase === 'sleep' && f.index === i + first)).toBe(true);
    expect(take(movie, end - first)).toEqual(loop);
    expect(duration(loop)).toBeGreaterThan(3_000_000);
    for (const { index } of loop) {
      expect(actor.frames[index].sprite).toEqual(actor.frames[first].sprite);
      expect(heads.positions[index]).toEqual(heads.positions[first]);
    }
    expect(actor.frames[first].sprite.page).toBe(actor.frames[scene.startle[0]].sprite.page);
    wake.abort('tap');
    const surprise = [...movie];
    expect(surprise.length).toBe(scene.startle[1] - scene.startle[0]);
    expect(
      surprise.every((f, i) => f.phase === 'startle' && f.index === scene.startle[0] + i),
    ).toBe(true);
  });

  it.each(['natural', 'attention', 'change'])('%s 时安静抬头，停回抱膝原帧', (reason) => {
    const wake = new AbortController();
    const movie = seatedTimeline('dozing', wake.signal);
    take(movie, end + 9);
    wake.abort(reason);
    const exit = [...movie];
    expect(exit.every((f) => f.phase === 'rise')).toBe(true);
    expect(exit.at(-1)?.index).toBe(0);
    expect(exit[0].index).toBeLessThan(first);
    expect(duration(exit)).toBeLessThan(3_500_000);
  });

  it('还没合眼时单击就原路回坐，合眼后单击才惊醒', () => {
    for (const count of [1, 18, scene.asleep - 1, scene.asleep, first, end + 2]) {
      const wake = new AbortController();
      const movie = seatedTimeline('dozing', wake.signal);
      take(movie, count);
      wake.abort('tap');
      const exit = [...movie];
      if (count < scene.asleep) {
        expect(exit).toHaveLength(Math.max(count - 1, 0));
        expect(exit.every((f, i) => f.phase === 'rise' && f.index === count - 2 - i)).toBe(true);
      } else expect(exit[0].phase).toBe('startle');
    }
  });

  it('单独伸腰从抱膝起步，保留收手过程及原始结束帧', () => {
    const wake = new AbortController();
    const movie = seatedTimeline('stretching', wake.signal);
    const frames = take(movie, 4);
    wake.abort('change');
    frames.push(...movie);
    expect(frames.every((f, i) => f.phase === 'stretch' && f.index === scene.stretch[0] + i)).toBe(
      true,
    );
    expect(frames.at(-1)?.index).toBe(actor.frames.length - 1);
    expect(duration(frames)).toBe(actor.durationUs - actor.frames[scene.stretch[0]].startUs);
  });

  it('系统减少动态效果时，手选只显示静帧，点醒不闪过惊醒画面', () => {
    const wake = new AbortController();
    const nap = seatedTimeline('dozing', wake.signal, true);
    expect(take(nap, 6).every((f) => f.index === first)).toBe(true);
    const stretch = [...seatedTimeline('stretching', wake.signal, true)];
    expect(stretch.every((f) => f.index === scene.stretchHold)).toBe(true);
    expect(duration(stretch)).toBeGreaterThan(0);
    wake.abort('tap');
    expect(nap.next().done).toBe(true);
  });
});
