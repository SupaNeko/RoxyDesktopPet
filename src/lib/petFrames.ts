import { drawLids } from './petBlink';
import {
  ART_HEIGHT,
  ART_WIDTH,
  HEAD_LIFT,
  breathPose,
  jointWeights,
  type LidFrame,
} from './petMotion';
import type { PetEmotion } from './types';

// 先在两倍密度下做一次 2×2 面积平均。每半个像素都有对应的颜色，
// 眼线、帽檐在两个整数像素之间移动时，也能保留和停住时相近的锐度。
function sampleGrid(image: CanvasImageSource, width: number, height: number) {
  const grid = document.createElement('canvas');
  // 左侧发梢贴着原图边缘，左右各留一像素透明余量。
  grid.width = 2 * width + 4;
  grid.height = 2 * height + 2;
  const ctx = grid.getContext('2d', { willReadFrequently: true })!;
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(image, 2, 0, width * 2, height * 2);
  const pixels = ctx.getImageData(0, 0, grid.width, grid.height).data;
  const stride = grid.width * 4;
  // 预乘后从左上往右下原地计算，每次只读当前及右下还没改过的像素。
  for (let i = 0; i < pixels.length; i += 4) {
    const alpha = pixels[i + 3] / 255;
    for (let k = i; k < i + 3; k++) pixels[k] *= alpha;
  }
  for (let i = 0; i < pixels.length - stride - 4; i++) {
    pixels[i] = (pixels[i] + pixels[i + 4] + pixels[i + stride] + pixels[i + stride + 4]) / 4;
  }
  return { pixels, stride };
}

// 只在第一轮逐帧生成当前尺寸的动作，后续循环直接贴帧。按显示尺寸限制缓存，
// 不保留八套全分辨率的副本，也不要求 WebView 支持 WebGL。
export function petFrames(
  canvas: HTMLCanvasElement,
  image: HTMLImageElement,
  emotion: PetEmotion,
  portrait: CanvasImageSource = image,
) {
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw Error('当前窗口无法绘制待机动画');
  const height = Math.min(480, Math.round(image.clientHeight * Math.max(1.5, devicePixelRatio)));
  const scale = height / ART_HEIGHT;
  const width = Math.round(ART_WIDTH * scale);
  const scaleX = width / ART_WIDTH;
  canvas.width = width;
  canvas.height = height;
  ctx.imageSmoothingQuality = 'high';
  const { pixels, stride } = sampleGrid(portrait, width, height);
  const frames = new Map<number, ImageData>();
  const weights = new Float32Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const w = jointWeights(x / scaleX, y / scale);
      const i = 4 * (y * width + x);
      weights[i] = w.head * HEAD_LIFT * scale;
      weights[i + 1] = w.chest * 19 * scale;
      weights[i + 2] = w.chest * w.spread * 5 * scaleX;
      weights[i + 3] = w.braid * scale;
    }
  }

  function bodyFrame(frame: number) {
    const cached = frames.get(frame);
    if (cached) return cached;
    const { head, chest, hair } = breathPose(frame);
    const result = new ImageData(width, height);
    const dst = result.data;
    for (let i = 0; i < dst.length; i += 4) {
      const braid = weights[i + 3] * hair;
      const x = (i / 4) % width;
      const y = Math.floor(i / (4 * width));
      const sx = 2 * (1 + x - weights[i + 2] * chest + braid * (x < width / 2 ? -6 : 6));
      const sy = 2 * (y + weights[i] * head + weights[i + 1] * chest + braid * 11);
      const ix = Math.floor(sx);
      const iy = Math.floor(sy);
      if (ix < 0 || ix >= width * 2 + 2 || iy >= height * 2) continue;
      const p = iy * stride + ix * 4;
      const u = sx - ix,
        v = sy - iy;
      const a = (1 - u) * (1 - v),
        b = u * (1 - v),
        c = (1 - u) * v,
        d = u * v;
      const alpha =
        pixels[p + 3] * a +
        pixels[p + 7] * b +
        pixels[p + stride + 3] * c +
        pixels[p + stride + 7] * d;
      dst[i + 3] = alpha;
      if (alpha > 0) {
        for (let k = 0; k < 3; k++) {
          dst[i + k] =
            ((pixels[p + k] * a +
              pixels[p + 4 + k] * b +
              pixels[p + stride + k] * c +
              pixels[p + stride + 4 + k] * d) *
              255) /
            alpha;
        }
      }
    }
    frames.set(frame, result);
    return result;
  }

  // 在已缓存的呼吸帧上直接绘制眼睑，头部与眼睑共用位移，不重复采样眼周的原画。
  return (body: number, lid: LidFrame) => {
    const pixels = bodyFrame(body);
    ctx.putImageData(pixels, 0, 0);
    if (!lid) return pixels;
    ctx.save();
    ctx.scale(scaleX, scale);
    ctx.translate(0, -breathPose(body).head * HEAD_LIFT);
    drawLids(ctx, emotion, lid);
    ctx.restore();
    return pixels;
  };
}
