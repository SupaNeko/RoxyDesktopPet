import { describe, expect, it } from 'vitest';
import { glide as rules } from '../assets/pet/posture.json';
import { glideMotion } from './petGlideMotion';

describe('任务栏大头的滑行节奏', () => {
  it('只在停稳闭眼时翻面，面向始终与物理位移一致，长时间内既有停留也有往返', () => {
    let seed = 9701;
    const clock = glideMotion(() => (seed = (seed * 16807) % 2147483647) / 2147483647);
    let { pose } = clock.advance(0, true, 1);
    let turns = 0,
      still = 0,
      longest = 0,
      left = 0,
      right = 0,
      directionErrors = 0;
    let maxStep = 0,
      maxNod = 0,
      maxSeconds = 0,
      distance = 0;
    for (let i = 0; i < 30 * 60 * 30; i++) {
      const frame = clock.advance(1000 / 30, true, 2);
      const { delta } = frame;
      if (pose.direction !== frame.pose.direction) {
        expect(delta).toBe(0);
        expect(still).toBeGreaterThan(30);
        expect(frame.pose.blink).toBe(1);
        expect(frame.pose.blinkR).toBe(1);
        turns++;
      }
      pose = frame.pose;
      if (delta && Math.sign(delta) !== pose.direction) directionErrors++;
      still = delta ? 0 : still + 1;
      left += Math.max(0, -delta);
      right += Math.max(0, delta);
      longest = Math.max(longest, still);
      maxStep = Math.max(maxStep, Math.abs(delta));
      maxNod = Math.max(maxNod, Math.abs(pose.y));
      distance += Math.abs(delta);
      if ((i + 1) % 30 === 0) {
        maxSeconds = Math.max(maxSeconds, distance / 2);
        distance = 0;
      }
    }
    expect(directionErrors).toBe(0);
    expect(turns).toBeGreaterThan(10);
    expect(left).toBeGreaterThan(1000);
    expect(right).toBeGreaterThan(1000);
    expect(maxStep).toBeLessThanOrEqual(1);
    expect(maxSeconds).toBeLessThanOrEqual(rules.speedPxPerSecond[1]);
    expect(longest).toBeGreaterThan(5 * 30);
    expect(maxNod).toBeLessThan(20);
  });

  it('关掉位移或暂停时继续眨眼和轻摆，恢复时不追赶挂起时间', () => {
    const clock = glideMotion(() => 0.75);
    const { pose: start } = clock.advance(40, true, 1.25);
    const frames = Array.from({ length: 300 }, () => clock.advance(40, false, 1.25));
    expect(frames.every((f) => !f.delta && f.pose.direction === start.direction)).toBe(true);
    expect(frames.some((f) => f.pose.blink === 1)).toBe(true);
    for (const select of [
      (p: typeof start) => p.tip,
      (p: typeof start) => p.stem,
      (p: typeof start) => p.left.ribbon,
      (p: typeof start) => p.right.end,
    ]) {
      const values = frames.map((frame) => select(frame.pose));
      expect(Math.max(...values) - Math.min(...values)).toBeGreaterThan(0.4);
    }
    expect(clock.advance(3600000, true, 1.25).delta).toBe(0);
    expect(
      Array.from({ length: 40 }, () => clock.advance(100, true, 4)).every(
        ({ delta }) => delta >= 0 && delta <= 3,
      ),
    ).toBe(true);
  });

  it('到屏幕边缘停下，停顿后只翻面一次，再沿相反方向离开', () => {
    for (const random of [0, 0.99]) {
      const clock = glideMotion(() => random);
      const { pose: start } = clock.advance(0, true, 1);
      clock.edge();
      const frames = Array.from({ length: 220 }, () => clock.advance(40, true, 1));
      expect(frames.slice(0, 35).every((f) => !f.delta)).toBe(true);
      const turned = frames.findIndex((f) => f.pose.direction !== start.direction);
      expect(turned).toBeGreaterThan(35);
      expect(frames.slice(turned).every((f) => f.pose.direction === -start.direction)).toBe(true);
      expect(frames.filter((f) => f.delta).length).toBeGreaterThan(5);
      expect(frames.every((f) => !f.delta || Math.sign(f.delta) === -start.direction)).toBe(true);
    }
  });
});
