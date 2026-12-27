import { describe, expect, it } from 'vitest';
import { iconBounds, isThumbnail, makeThumbnail, presets } from './actionIcons';
import { actionDraft, sameCommand, validateAction } from './localActions';
import type { LocalAction } from './types';

const base: LocalAction = {
  id: 'one',
  name: '本机动作',
  program: 'D:/示例/程序.exe',
  args: [],
  enabled: true,
  pinned: true,
  timeoutSec: 180,
  lastRun: null,
};

describe('魔法书动作图标', () => {
  it('无图标的旧登记使用默认图案，改图标保留信任且不把授权状态带入表单', () => {
    expect(actionDraft(base).icon).toBeUndefined();
    for (const { key } of presets) {
      const draft = validateAction(actionDraft({ ...base, icon: key }));
      expect(sameCommand(base, draft)).toBe(true);
      expect(draft.icon).toBe(key);
      expect(draft).not.toHaveProperty('enabled');
    }
  });

  it('横图、竖图和细长图等比缩放，在正方形内居中', () => {
    expect(iconBounds(144, 72)).toEqual({ x: 0, y: 16, w: 64, h: 32 });
    expect(iconBounds(90, 120)).toEqual({ x: 8, y: 0, w: 48, h: 64 });
    expect(iconBounds(4096, 1).h).toBe(1);
    for (const n of [0, -1, Infinity, NaN, 4097]) {
      expect(() => iconBounds(n, 1)).toThrow();
      expect(() => iconBounds(1, n)).toThrow();
    }
  });

  it('图标不能是任意路径、网页、SVG、未知预设或超长数据', () => {
    for (const value of [
      'D:/icon.png',
      'file:///D:/icon.ico',
      'https://example.org/photo.png',
      'data:image/svg+xml,<svg/>',
      'data:image/png;base64,<>',
      'data:image/png;base64,' + 'A'.repeat(32769),
      '__proto__',
    ]) {
      expect(isThumbnail(value)).toBe(false);
      expect(() => validateAction({ ...base, icon: value })).toThrow('图标');
    }
  });

  it('文件头不符、图片为空或过大时不进入解码器', async () => {
    await expect(
      makeThumbnail(new File(['<svg></svg>'], '图标.png', { type: 'image/png' })),
    ).rejects.toThrow('图标支持');
    await expect(makeThumbnail(new File([], '空.ico'))).rejects.toThrow('4 MiB');
    await expect(
      makeThumbnail(new File([new Uint8Array(4 * 1024 * 1024 + 1)], '大图.jpg')),
    ).rejects.toThrow('4 MiB');
  });
});
