// 预设键与 Rust 登记簿约定一致。自定义图标只保留小尺寸 PNG，不保存源路径。
export const presets = [
  { key: 'wand', name: '魔杖', color: '#67499d' },
  { key: 'terminal', name: '终端', color: '#385873' },
  { key: 'folder', name: '文件夹', color: '#925a16' },
  { key: 'gamepad', name: '游戏手柄', color: '#216865' },
  { key: 'music', name: '音乐', color: '#9c4469' },
  { key: 'globe', name: '网络', color: '#245f9d' },
  { key: 'coffee', name: '咖啡', color: '#88523b' },
  { key: 'star', name: '星星', color: '#99601c' },
] as const;

const prefix = 'data:image/png;base64,';
const side = 64;

export function isThumbnail(icon?: string): icon is string {
  return (
    !!icon &&
    icon.startsWith(prefix) &&
    icon.length <= prefix.length + 32768 &&
    /^[A-Za-z0-9+/]+={0,2}$/.test(icon.slice(prefix.length))
  );
}

export function iconBounds(width: number, height: number) {
  if (![width, height].every((v) => Number.isInteger(v) && v > 0 && v <= 4096))
    throw Error('图标宽高不能超过 4096 像素');
  const fit = side / Math.max(width, height);
  const w = Math.max(1, Math.round(width * fit));
  const h = Math.max(1, Math.round(height * fit));
  return { x: Math.floor((side - w) / 2), y: Math.floor((side - h) / 2), w, h };
}

export async function makeThumbnail(file: File): Promise<string> {
  if (!file.size || file.size > 4 * 1024 * 1024) throw Error('请选择不超过 4 MiB 的图片');
  // 使用实际文件头识别格式，拒绝改了后缀的 SVG；不把原始输入用作页面资源。
  const bytes = new Uint8Array(await file.slice(0, 12).arrayBuffer());
  const head = String.fromCharCode(...bytes);
  if (!(
    head.startsWith('\x89PNG\r\n\x1a\n') ||
    head.startsWith('\xff\xd8\xff') ||
    (head.startsWith('RIFF') && head.slice(8, 12) === 'WEBP') ||
    head.startsWith('\0\0\x01\0')
  ))
    throw Error('图标支持 PNG、JPG、WebP 或 ICO 图片');
  const image = await createImageBitmap(file).catch(() => {
    throw Error('无法读取这张图标，请换一张图片或转换为 PNG');
  });
  try {
    const { x, y, w, h } = iconBounds(image.width, image.height);
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = side;
    const context = canvas.getContext('2d');
    if (!context) throw Error('无法生成图标，请稍后重试');
    context.imageSmoothingQuality = 'high';
    context.drawImage(image, x, y, w, h);
    const icon = canvas.toDataURL('image/png');
    if (!isThumbnail(icon)) throw Error('无法保存这张图标，请更换图片');
    return icon;
  } finally {
    image.close();
  }
}
