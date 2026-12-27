import { describe, expect, it } from 'vitest';
import { idleEmotion, petImage } from './petLayout';
import { BREATH_FRAMES, breathPose, idleTimeline, jointWeights } from './petMotion';

describe('待机动作', () => {
  it('内置八种表情都有标定，未知立绘不套用默认眼睛', () => {
    for (const mood of [
      'shy',
      'affectionate',
      'sad',
      'happy',
      'calm',
      'angry',
      'battle',
      'self_deprecating',
    ] as const) {
      expect(idleEmotion(petImage('default', mood))).toBe(mood);
    }
    expect(idleEmotion('/other.png')).toBeUndefined();
  });

  it('肩、头、发梢依次起伏，循环衔接处平稳', () => {
    const poses = Array.from({ length: BREATH_FRAMES + 1 }, (_, i) => breathPose(i));
    expect(poses[0]).toEqual({ chest: 0, head: 0, hair: 0 });
    expect(poses[BREATH_FRAMES]).toEqual(poses[0]);
    expect(poses[9].chest).toBeGreaterThan(poses[9].head);
    expect(poses[9].head).toBeGreaterThan(poses[9].hair);
    expect(poses[32].hair).toBeGreaterThan(poses[32].head);
    for (const key of ['chest', 'head', 'hair'] as const) {
      expect(Math.max(...poses.map((p) => p[key]))).toBeGreaterThan(0.99);
      for (let i = 1; i < poses.length; i++) {
        expect(Math.abs(poses[i][key] - poses[i - 1][key])).toBeLessThan(0.09);
      }
    }
  });

  it('眼睛跟随头部，脚、握杖的手和法杖固定', () => {
    for (const x of [365, 425, 602, 670]) {
      const { head, chest, braid } = jointWeights(x, 615);
      expect([head, chest, braid]).toEqual([1, 0, 0]);
    }
    for (const [x, y] of [
      [410, 1425],
      [575, 1450],
      [813, 863],
      [880, 315],
      [790, 971],
      [702, 1415],
    ]) {
      const { head, chest, braid } = jointWeights(x, y);
      expect([head, chest, braid]).toEqual([0, 0, 0]);
    }
  });

  it('合眼时完整停留，睁眼经过更多中间帧，不打断同一口呼吸', () => {
    const at = idleTimeline(() => 0.5);
    const times = [2199, 2200, 2225, 2255, 2309, 2310, 2342, 2377, 2410];
    const samples = times.map(at);
    expect(samples.map((f) => f.lid)).toEqual([0, 1, 3, 4, 4, 3, 2, 1, 0]);
    samples.forEach(({ body, due }, i) => {
      expect(body).toBe(Math.floor((times[i] / 4200) * BREATH_FRAMES));
      expect(due).toBeGreaterThan(times[i]);
    });
    expect(at(4200).body).toBe(0);
  });

  it('连眨最多两次，长时间停顿后不会追赶旧帧', () => {
    const at = idleTimeline(() => 0);
    expect(at(1460).lid).toBe(4);
    expect(at(1610).lid).toBe(0);
    expect(at(1815).lid).toBe(4);
    expect(at(1965).lid).toBe(0);
    expect(at(2170).lid).toBe(0);
    const resumed = at(600_000);
    expect(resumed.lid).toBe(0);
    expect(resumed.due).toBeGreaterThan(600_000);
    expect(resumed.body).toBeLessThan(BREATH_FRAMES);
  });
});
