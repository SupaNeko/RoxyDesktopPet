// 只读检查服装的复用边界，不生成或改写美术素材。尺寸与坐标以项目当前的默认立绘为准。
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { ff, probe } from '../motion/media.mjs';
import { root } from '../motion/browser.mjs';

const width = 1070,
  height = 1470;
const files = (folder) =>
  fs
    .readdirSync(folder, { withFileTypes: true })
    .filter((f) => f.isFile())
    .map((f) => f.name);
const size = (file) => fs.statSync(file).size;
function decode(file) {
  const [meta] = probe(file);
  assert.ok(meta.width === width && meta.height === height, '立绘尺寸已变化，请重新标定');
  const pixels = ff(['-i', file, '-frames:v', '1', '-pix_fmt', 'rgba', '-f', 'rawvideo', 'pipe:1']);
  assert.equal(pixels.length, width * height * 4, '立绘尺寸已变化，请重新标定');
  return pixels;
}
const images = path.join(root, 'public');
const base = decode(path.join(images, 'roxy-calm.png'));
const faces = files(images).filter((name) => /^roxy-[a-z_]+\.png$/.test(name));
const staticBytes = faces.reduce((n, file) => n + size(path.join(images, file)), 0);
let left = width,
  right = -1,
  top = height,
  bottom = -1;
const differences = [];
for (const name of faces) {
  if (name === 'roxy-calm.png') continue;
  const data = decode(path.join(images, name));
  let changed = 0,
    alpha = 0;
  for (let i = 0; i < base.length; i += 4) {
    if (data[i + 3] !== base[i + 3]) alpha++;
    if (data.readUInt32LE(i) === base.readUInt32LE(i) || (!data[i + 3] && !base[i + 3])) continue;
    const x = (i >> 2) % width,
      y = Math.floor((i >> 2) / width);
    left = Math.min(left, x);
    right = Math.max(right, x);
    top = Math.min(top, y);
    bottom = Math.max(bottom, y);
    changed++;
  }
  differences.push({ name, changed, alpha });
}
const faceBounds = { left, top, width: right - left + 1, height: bottom - top + 1 };
assert.ok(faceBounds.width > 0 && faceBounds.height > 0, '未发现可供比较的表情差异');
// 用内存往返验证共享底图。只保留矩形内的表情像素，按行替换，避免半透明边缘被混合两次。
let faceBytes = 0;
let exactFaces = 0;
for (const { name } of differences) {
  const file = path.join(images, name);
  const patch = ff([
    '-i', file, '-vf', `format=rgba,crop=${faceBounds.width}:${faceBounds.height}:${left}:${top}`,
    '-frames:v', '1', '-c:v', 'png', '-pred', 'mixed', '-f', 'image2pipe', 'pipe:1',
  ]);
  faceBytes += patch.length;
  const rgba = ff(
    ['-i', 'pipe:0', '-frames:v', '1', '-pix_fmt', 'rgba', '-f', 'rawvideo', 'pipe:1'],
    { input: patch },
  );
  const rebuilt = Buffer.from(base);
  const stride = faceBounds.width * 4;
  assert.equal(rgba.length, stride * faceBounds.height);
  for (let y = 0; y < faceBounds.height; y++) {
    rgba.copy(rebuilt, ((y + top) * width + left) * 4, y * stride, (y + 1) * stride);
  }
  const original = decode(file);
  for (let i = 0; i < rebuilt.length; i += 4) {
    if (original[i + 3] === 0 && rebuilt[i + 3] === 0) continue;
    if (rebuilt.readUInt32LE(i) !== original.readUInt32LE(i))
      throw Error(name + ' 使用共享底图后像素不同');
  }
  exactFaces++;
}
// 统计一个简单的蓝色筛选会选到哪些区域，说明为什么换色也需语义遮罩。
const blue = { all: 0, aboveCollar: 0, frontTrimBox: 0, gemBox: 0 };
for (let i = 0; i < base.length; i += 4) {
  const r = base[i],
    g = base[i + 1],
    b = base[i + 2],
    a = base[i + 3];
  if (a <= 16 || b < 100 || b <= r * 1.4 || g < r + 28 || b <= g + 20) continue;
  const x = (i >> 2) % width,
    y = Math.floor((i >> 2) / width);
  blue.all++;
  if (y < 740) blue.aboveCollar++;
  if (440 <= x && x < 652 && 842 <= y && y < 1143) blue.frontTrimBox++;
  if (844 <= x && x < 909 && 260 <= y && y < 376) blue.gemBox++;
}
const pet = path.join(root, 'src/assets/pet');
const clips = {};
// 复合动作可能将人物与云体分开存放，按清单递归统计，不能漏掉子目录。
for (const file of fs.readdirSync(pet, { recursive: true })) {
  if (path.basename(file) !== 'animation.json') continue;
  const key = path.dirname(file).split(path.sep).join('/');
  const dir = path.join(pet, key);
  const a = JSON.parse(fs.readFileSync(path.join(dir, 'animation.json'), 'utf8'));
  const bytes =
    size(path.join(dir, 'animation.json')) +
    a.pages.reduce((n, p) => n + size(path.join(dir, p.file)), 0);
  const sprites = new Set(a.frames.map((f) => JSON.stringify(f.sprite)));
  const track = path.join(dir, 'heads.json');
  let headBytes = 0;
  if (fs.existsSync(track)) {
    const { positions, alternate } = JSON.parse(fs.readFileSync(track, 'utf8'));
    assert.equal(positions.length, a.frames.length, key + ' 头部轨迹长度与动作不符');
    if (alternate) assert.equal(alternate.length, a.pages.length, key + ' 无帽图集页数与原片不符');
    headBytes = size(track) + (alternate ?? []).reduce((n, name) => n + size(path.join(dir, name)), 0);
  }
  clips[key] = {
    bytes,
    headBytes,
    pages: a.pages.length,
    timeline: a.frames.length,
    sprites: sprites.size,
    sourceFrames: a.sourceFrames,
  };
}
const sceneBytes = size(path.join(pet, 'spell/scene.json'));
const allMotions = Object.values(clips).reduce((n, c) => n + c.bytes, sceneBytes);
const kit = path.join(pet, 'heads');
const headKit = files(kit).reduce((sum, name) => sum + size(path.join(kit, name)), 0);
const allHeads = Object.values(clips).reduce((sum, c) => sum + c.headBytes, headKit);
const budget = {
  headKit,
  allHeads,
  sceneBytes,
  spell: clips['spell/actor'].bytes + clips['spell/actor'].headBytes +
    clips['spell/cloud'].bytes + sceneBytes,
  allAppearances: allHeads + allMotions + staticBytes,
  allMotions,
  staticBytes,
  wholeCopy: allMotions + staticBytes,
  bodyMotions: clips.sit.bytes + clips.stand.bytes + clips['spell/actor'].bytes,
  oneBasePng: size(path.join(images, 'roxy-calm.png')),
  faceBytes,
};
console.log(JSON.stringify({ faceBounds, exactFaces, differences, blue, clips, budget }, null, 2));
