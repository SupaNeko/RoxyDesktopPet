export interface AtlasPage {
  file: string;
  width: number;
  height: number;
}

export interface Film {
  pages: AtlasPage[];
  rect: { x: number; y: number; width: number; height: number };
  frames: { sprite: { x: number; y: number; page: number } }[];
}

// 图集只存有效矩形。恢复到原片坐标再叠头饰和前景，避免每一帧按外轮廓居中。
export function sprite(ctx: CanvasRenderingContext2D, sheet: ImageBitmap, clip: Film, index: number) {
  const { x, y } = clip.frames[index].sprite;
  const rect = clip.rect;
  ctx.drawImage(sheet, x, y, rect.width, rect.height, rect.x, rect.y, rect.width, rect.height);
}

const atlases = import.meta.glob<string>('../assets/pet/**/*.webp', {
  eager: true,
  query: '?url',
  import: 'default',
});

export async function decodePage(dir: string, spec: AtlasPage, signal: AbortSignal) {
  const url = atlases[dir + spec.file];
  if (!url) throw Error('找不到动作图集');
  const response = await fetch(url, { signal });
  if (!response.ok) throw Error('读取动作图集失败');
  const sheet = await createImageBitmap(await response.blob());
  if (sheet.width !== spec.width || sheet.height !== spec.height) {
    sheet.close();
    throw Error('动作图集尺寸不符');
  }
  return sheet;
}

// 预读失败留到真正换页时处理。即使中途拖走、解码完成得很晚，也要关闭返回的位图。
export function clipPages(dir: string, signal: AbortSignal) {
  const pages = new Map<string, Promise<ImageBitmap | { error: unknown }>>();
  function read(spec: AtlasPage) {
    let task = pages.get(spec.file);
    if (!task) {
      task = decodePage(dir, spec, signal).catch((error) => ({ error }));
      pages.set(spec.file, task);
    }
    return task;
  }
  function releaseExcept(...keep: string[]) {
    for (const [page, task] of pages) {
      if (keep.includes(page)) continue;
      pages.delete(page);
      void task.then((result) => {
        if (!('error' in result)) result.close();
      });
    }
  }
  return { read, releaseExcept };
}

export function waitUntil(due: number, signal: AbortSignal) {
  signal.throwIfAborted();
  return new Promise<void>((resolve, reject) => {
    const timer = window.setTimeout(
      () => {
        signal.removeEventListener('abort', abort);
        resolve();
      },
      Math.max(1, Math.ceil(due - performance.now())),
    );
    function abort() {
      clearTimeout(timer);
      reject(signal.reason);
    }
    signal.addEventListener('abort', abort, { once: true });
  });
}
