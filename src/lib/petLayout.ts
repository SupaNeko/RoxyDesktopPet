import { inTauri, updatePetHitTestLayout } from './api';
import type { PetEmotion, PetHitTestAlphaRun, PetHitTestRect } from './types';

// 服装注册表：新增服装时在这里追加一项即可。images 按表情提供差分图片；
// 没有表情差分的服装只需提供 calm，其它表情会自动回退到 calm。
interface PetOutfit {
  id: string;
  name: string;
  images: Partial<Record<PetEmotion, string>>;
}
const petOutfits: PetOutfit[] = [
  {
    id: 'default',
    name: '默认服装',
    images: {
      shy: '/roxy-shy.png',
      affectionate: '/roxy-affectionate.png',
      sad: '/roxy-sad.png',
      happy: '/roxy-happy.png',
      calm: '/roxy-calm.png',
      angry: '/roxy-angry.png',
      battle: '/roxy-battle.png',
      self_deprecating: '/roxy-self_deprecating.png',
    },
  },
  // 后续新增服装时，把图片放入 public/ 后在此处追加一项即可，例如：
  // { id: 'dress', name: '连衣裙', images: { calm: '/roxy-dress.png' } }
];

export function petImage(outfitId: string, emotion: PetEmotion): string {
  const outfit = petOutfits.find((item) => item.id === outfitId) ?? petOutfits[0];
  return outfit.images[emotion] ?? outfit.images.calm ?? '/roxy-calm.png';
}

// 目前只有默认服装标定过关节和眼睛。其它服装继续显示原图。
export function idleEmotion(source: string): PetEmotion | undefined {
  const images = petOutfits[0].images;
  return (Object.keys(images) as PetEmotion[]).find((key) => images[key] === source);
}

export function alphaRuns({
  data,
  width,
  height,
}: Pick<ImageData, 'width' | 'height' | 'data'>): PetHitTestAlphaRun[][] {
  // 每行保存不透明区间，左闭右开，与原生像素命中测试一致。
  return Array.from({ length: height }, (_, y) => {
    const runs: PetHitTestAlphaRun[] = [];
    let start = -1;
    for (let x = 0; x < width; x++) {
      const opaque = data[(y * width + x) * 4 + 3] > 16;
      if (opaque && start < 0) start = x;
      if (!opaque && start >= 0) {
        runs.push({ start, end: x });
        start = -1;
      }
    }
    if (start >= 0) runs.push({ start, end: width });
    return runs;
  });
}

export function containImage(box: PetHitTestRect, width: number, height: number): PetHitTestRect {
  const ratio = Math.min(box.width / width, box.height / height);
  const w = width * ratio,
    h = height * ratio;
  return { x: box.x + (box.width - w) / 2, y: box.y + (box.height - h) / 2, width: w, height: h };
}

function readMask(img: HTMLImageElement) {
  const canvas = document.createElement('canvas');
  const imageWidth = (canvas.width = img.naturalWidth);
  const imageHeight = (canvas.height = img.naturalHeight);
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context || !imageWidth || !imageHeight) throw Error('立绘尚未加载');
  context.drawImage(img, 0, 0);
  return {
    imageWidth,
    imageHeight,
    rows: alphaRuns(context.getImageData(0, 0, imageWidth, imageHeight)),
  };
}

// 每张立绘只解析一次，缓存紧凑区间，不长期持有整张 RGBA 像素缓冲。
export function observePetLayout(root: HTMLElement, pet: HTMLButtonElement, img: HTMLImageElement) {
  if (!inTauri()) return () => {};
  const cache = new Map<string, ReturnType<typeof readMask>>();
  let previous = '';
  let previousMask: ReturnType<typeof readMask> | undefined;
  let frame = 0;
  let sending = false;
  let pending = false;
  let closed = false;

  async function sync() {
    const source = img.currentSrc || img.src;
    let mask = cache.get(source);
    if (!mask && img.complete && img.naturalWidth) {
      try {
        mask = readMask(img);
        cache.set(source, mask);
      } catch {
        /* 读取失败时保留按钮矩形，仍可操作。 */
      }
    }
    const box = {
      x: pet.offsetLeft,
      y: pet.offsetTop,
      width: pet.offsetWidth,
      height: pet.offsetHeight,
    };
    const rect = mask ? containImage(box, mask.imageWidth, mask.imageHeight) : box;
    const { left, top } = root.getBoundingClientRect();
    const interactive = Array.from(
      root.querySelectorAll<HTMLElement>('[data-interactive]'),
      (el) => {
        const b = el.getBoundingClientRect();
        return { x: b.left - left, y: b.top - top, width: b.width, height: b.height };
      },
    );
    const style = getComputedStyle(root);
    let height = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
    for (const child of Array.from(root.children)) {
      const item = getComputedStyle(child);
      if (item.position !== 'absolute' && item.display !== 'none')
        height +=
          child.getBoundingClientRect().height +
          parseFloat(item.marginTop) +
          parseFloat(item.marginBottom);
    }
    // 原生窗口保留历史最大高度，另外传递实际内容高度，供魔法书避让气泡。
    // 小号立绘输入时，魔法书可能高于立绘顶部，绝对定位的控件也需算入避让范围。
    for (const region of interactive) height = Math.max(height, root.clientHeight - region.y);
    const contentHeight = Math.ceil(height);
    const scaleFactor = window.devicePixelRatio || 1;
    const key = JSON.stringify({
      source,
      loaded: !!mask,
      interactive,
      rect,
      contentHeight,
      scaleFactor,
    });
    if (key === previous) return;
    await updatePetHitTestLayout({
      scaleFactor,
      contentHeight,
      interactive,
      pet: mask
        ? {
            rect,
            imageWidth: mask.imageWidth,
            imageHeight: mask.imageHeight,
            rows: previousMask === mask ? undefined : mask.rows,
          }
        : { rect, imageWidth: 1, imageHeight: 1, rows: [[{ start: 0, end: 1 }]] },
    });
    previousMask = mask;
    previous = key;
  }
  function queue() {
    if (closed || frame) return;
    if (sending) {
      pending = true;
      return;
    }
    frame = requestAnimationFrame(async () => {
      frame = 0;
      sending = true;
      try {
        await sync();
      } catch {
        previousMask = undefined;
        previous = '';
        console.warn('同步桌宠命中区域失败');
      } finally {
        sending = false;
        if (pending) {
          pending = false;
          queue();
        }
      }
    });
  }
  const sizes = new ResizeObserver(queue);
  function observeChildren() {
    sizes.disconnect();
    sizes.observe(root);
    for (const child of root.children) sizes.observe(child);
    queue();
  }
  const mutations = new MutationObserver(observeChildren);
  mutations.observe(root, { childList: true });
  img.addEventListener('load', queue);
  window.addEventListener('resize', queue);
  observeChildren();
  return () => {
    closed = true;
    cancelAnimationFrame(frame);
    sizes.disconnect();
    mutations.disconnect();
    img.removeEventListener('load', queue);
    window.removeEventListener('resize', queue);
  };
}
