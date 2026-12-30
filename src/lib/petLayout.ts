import { inTauri, updatePetHitTestLayout } from './api';
import type { PetEmotion, PetHitTestAlphaRun, PetHitTestRect } from './types';

// 这里只登记静态立绘，缺失表情会回退到 calm。全动作换装还需要对应的图集和标定。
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

export function containImage(
  box: PetHitTestRect,
  width: number,
  height: number,
  top = 0,
  rows = height,
): PetHitTestRect {
  const ratio = Math.min(box.width / width, box.height / height);
  const w = width * ratio,
    h = height * ratio;
  // 先按完整画布等比居中，再换算局部命中区。不能把裁出的行重新居中或拉满画布。
  return {
    x: box.x + (box.width - w) / 2,
    y: box.y + (box.height - h) / 2 + top * ratio,
    width: w,
    height: rows * ratio,
  };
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
    top: 0,
    rows: alphaRuns(context.getImageData(0, 0, imageWidth, imageHeight)),
  };
}

// 静态图按资源缓存，呼吸帧按像素对象弱引用缓存。动作结束后不持有整套过渡帧。
export function observePetLayout(
  root: HTMLElement,
  img: HTMLImageElement,
  canvas: HTMLCanvasElement,
) {
  if (!inTauri()) return { publish: () => {}, dispose: () => {} };
  const cache = new Map<string, ReturnType<typeof readMask>>();
  const motions = new WeakMap<ImageData, ReturnType<typeof readMask>>();
  let visible: ReturnType<typeof readMask> | undefined;
  let previous = '';
  let previousMask: ReturnType<typeof readMask> | undefined;
  let sending = false;
  let pending = false;
  let closed = false;

  async function sync() {
    const source = img.currentSrc || img.src;
    let mask = visible ?? cache.get(source);
    if (!mask && img.complete && img.naturalWidth) {
      try {
        mask = readMask(img);
        cache.set(source, mask);
      } catch {
        /* 读取失败时保留按钮矩形，仍可操作。 */
      }
    }
    const { left, top } = root.getBoundingClientRect();
    const standing = img.getBoundingClientRect();
    // 立绘保持原位且只改变透明度。即使下沉到全透明的一帧，脚底参考线仍然存在。
    const anchorY = standing.bottom - top;
    const bounds = visible ? canvas.getBoundingClientRect() : standing;
    const box = {
      x: bounds.left - left,
      y: bounds.top - top,
      width: bounds.width,
      height: bounds.height,
    };
    const rect = mask
      ? containImage(
          box,
          mask.imageWidth,
          visible ? canvas.height : mask.imageHeight,
          mask.top,
          mask.imageHeight,
        )
      : box;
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
      anchorY,
      scaleFactor,
    });
    if (key === previous && previousMask === mask) return;
    await updatePetHitTestLayout({
      scaleFactor,
      anchorY,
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
  function publish(pixels?: ImageData, top = 0) {
    if (closed) return;
    let mask = pixels && motions.get(pixels);
    if (pixels && !mask) {
      mask = { imageWidth: pixels.width, imageHeight: pixels.height, top, rows: alphaRuns(pixels) };
      motions.set(pixels, mask);
    }
    if (visible !== mask || !mask) queue();
    visible = mask;
  }
  // 在本次绘制后立即发送。IPC 尚未返回时只保留最新轮廓，不排队重放过期帧。
  function queue() {
    if (closed || pending) return;
    pending = true;
    if (!sending) queueMicrotask(flush);
  }
  async function flush() {
    if (closed) return;
    sending = true;
    pending = false;
    try {
      await sync();
    } catch {
      previousMask = undefined;
      previous = '';
      console.warn('同步桌宠命中区域失败');
    } finally {
      sending = false;
      if (pending) queueMicrotask(flush);
    }
  }
  const sizes = new ResizeObserver(queue);
  function observeChildren() {
    sizes.disconnect();
    sizes.observe(root);
    for (const child of root.children) sizes.observe(child);
    queue();
  }
  const mutations = new MutationObserver(observeChildren);
  // 贴屏边时魔法书可能被菜单临时盖住。保留布局，但立即撤下它的原生点击区。
  mutations.observe(root, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ['data-pose', 'data-interactive'],
  });
  img.addEventListener('load', queue);
  window.addEventListener('resize', queue);
  observeChildren();
  return {
    publish,
    dispose() {
      closed = true;
      sizes.disconnect();
      mutations.disconnect();
      img.removeEventListener('load', queue);
      window.removeEventListener('resize', queue);
    },
  };
}
