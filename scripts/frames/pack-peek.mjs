// 从确认过的探头样片提取任务栏后的部分。桌宠从坐姿开始，收杖和下蹲不重复打包。
// 每段在独立页内复用相同的图块，停在眨眼或说话循环时只需要保留一张小图集。
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { writeAtlases } from './png.mjs';

const [input, output] = process.argv.slice(2);
if (!input || !output || fs.existsSync(output))
  throw Error('用法：node scripts/frames/pack-peek.mjs 探头制作目录 新图集目录');
const read = (file) => JSON.parse(fs.readFileSync(path.join(input, file), 'utf8'));
const source = read('animation.json');
const { frameRate, edgeY, sampleRanges } = read('segments.json');
assert.equal(source.anchor.y, edgeY);
assert.equal(frameRate, 60);
const first = 181; // 试片中第一次完全隐入栏后的采样点
const rect = { x: 72, y: 339, width: 389, height: 214 };
const time = (i) => Math.round((i * 1e6) / frameRate);
const frames = [],
  pages = [],
  segments = {};
fs.mkdirSync(output, { recursive: true });
for (const name of ['enter', 'idle', 'raise', 'talk', 'lower']) {
  const [a, b] = sampleRanges[name];
  const start = Math.max(first, a);
  const sprites = new Map();
  const rows = [];
  for (const f of source.frames) {
    const beginUs = Math.max(f.startUs, time(start));
    const endUs = Math.min(f.startUs + f.durationUs, time(b));
    if (beginUs >= endUs) continue;
    if (!sprites.has(f.file))
      sprites.set(f.file, { file: path.relative(output, path.join(input, f.file)) });
    rows.push({
      sourceFrame: Math.round((beginUs * frameRate) / 1e6) - first,
      startUs: beginUs - time(first),
      durationUs: endUs - beginUs,
      image: sprites.get(f.file),
    });
  }
  const sheets = writeAtlases(output, [...sprites.values()], source.width, rect);
  assert.equal(sheets.length, 1, '探头的单段应能装进一页图集');
  const [sheet] = sheets;
  const page = pages.length;
  const file = 'part-' + page + '.png';
  fs.renameSync(path.join(output, sheet.file), path.join(output, file));
  pages.push({ ...sheet, file });
  const from = frames.length;
  for (const { image, ...row } of rows) frames.push({ ...row, sprite: { ...image.sprite, page } });
  segments[name] = [from, frames.length];
}
for (const [i, sheet] of pages.entries()) {
  const name = 'atlas-' + i + '.png';
  fs.renameSync(path.join(output, sheet.file), path.join(output, name));
  sheet.file = name;
}
const end = sampleRanges.lower[1];
const data = {
  version: 1,
  width: source.width,
  height: source.height,
  anchor: source.anchor,
  rect,
  sourceFrames: end - first,
  durationUs: time(end) - time(first),
  loop: false,
  pages,
  segments,
  frames,
};
fs.writeFileSync(path.join(output, 'animation.json'), JSON.stringify(data, null, 2) + '\n');
console.log({ pages, segments, frames: frames.length });
