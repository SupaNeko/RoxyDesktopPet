# 从短视频提取透明帧

将一个视频拖到 `extract.cmd`，或从项目根目录运行命令。需要 Node.js 22.15 以上、FFmpeg 和 FFprobe。程序先看 FFMPEG、FFPROBE 环境变量，再找项目 voice/runtime/Library/bin，最后查 PATH。全程在本机处理，不会发起生成。

```powershell
node scripts/frames/extract.mjs "D:\素材\坐下.mp4"
node scripts/frames/extract.mjs "D:\素材\挥手.mp4" --out "D:\素材\挥手导出" --merge careful
```

未指定输出目录时，在源视频旁创建带 -frames 后缀的目录，重名自动编号。显式指定的目录必须是新目录。默认最长边 1280、不放大，最多 1800 帧，解码后总像素不超过 8 亿。

- 默认识别纯绿、纯蓝和透明素材的两侧边缘。遇到复杂背景只能用 `--key none` 原样保留背景，不做智能分割。抠色时避开角色本身大量使用的颜色。
- 默认保留最大连通主体及附近发饰、宝石。多角色、较远的道具或飞散粒子需要 `--all-subjects`。如有误删，先用它复核。
- `--atlas-edge 2048` 把图集最长边从默认的 4096 降到 2048，减少同时解码两页时的内存占用。选定的边长需容纳一张裁好的图块和两侧各 2 像素的间隔。这个参数不改变原画大小和帧数。
- `--merge balanced` 合并近似静帧，按原始显示时间累计时长。小动作很多时试 `--merge careful`，逐帧保留用 `--merge none`。可用 `--max-edge 640` 缩小尺寸。过渡动作默认播完停在末帧，仅首尾可以无缝衔接时加 `--loop`。

打开 preview.html 检查深浅底、变速和倒放。animation.png 是透明 APNG，部分看图软件只显示首帧。frames 下是逐帧透明 PNG，poses 下是按原时间播放的精选 PNG，均从 0000 开始。analysis.json 记录抠像采样、逐帧边界及取舍。

接入时任选 PNG 序列或 atlas-*.png + animation.json。用 startUs 和 durationUs 选帧，单位微秒，sourceFrame 从零开始。图集索引 sprite.page 对应 pages 数组。从 sprite.x、sprite.y 读取 rect.width × rect.height 的区域，贴到原画布的 rect.x、rect.y。每帧先清空画布。使用同一 anchor 作为参考落点，避免按单帧外接框居中导致抖动。

桌宠播放素材可以直接从制作目录导出。以下示例用 `--merge none` 保留每一帧，再将图集逐页转成 WebP。导出需要本机已有 Playwright 和 Chrome 或 Edge，使用与 `scripts/motion/browser.mjs` 相同的查找方式。两个输出目录都需要使用新路径。

```powershell
node scripts/frames/extract.mjs artifacts/pose-motion/kling-sit-480p/kling-source.mp4 --merge none --out artifacts/pose-motion/sit-original
node scripts/frames/runtime.mjs artifacts/pose-motion/sit-original artifacts/pose-motion/sit-playback
```

普通导出目录只含 `atlas-*.webp` 和 `animation.json`。颜色使用 90% 质量编码，逐像素校验透明度。坐下动作共 121 帧，分 3 页，含清单约 4.31 MiB。核对后只把清单和清单列出的全部 WebP 放到 `src/assets/pet/<动作目录>/`，播放速度与切换规则见 [开发文档](../../docs/DEVELOPMENT.md)。

## 任务栏探头与换装测量

坐下与起身均保留原始 121 帧。探头从当前坐姿实时下沉，图集只保留完全遮住之后的部分。以下命令针对已确认的 60 Hz 探头制作目录，需要其中的 `animation.json`、`segments.json` 及其逐帧 PNG。两个输出目录都必须是新路径。

```powershell
node scripts/frames/pack-peek.mjs artifacts/pose-motion/roxy-peek-frames artifacts/pose-motion/peek-split
node scripts/frames/runtime.mjs artifacts/pose-motion/peek-split artifacts/pose-motion/peek-playback
node scripts/frames/outfit-audit.mjs
```

`pack-peek.mjs` 仅用于复建旧样片，从第 181 个采样点（从零计）开始，按出现、眨眼、抬头、说话、回落分为五页。新版使用独立中间原画，抬头和回落反向复用同一页，新增抬头后安静眨眼的 `watch` 片段。六段共 173 条时间记录，三种头型合计约 3.22 MiB。不要用旧片覆盖新版图集。

## 独立云层

站立施法使用两套图集。人物按 `--merge none --atlas-edge 2048` 保留原始时间戳。云层由本地绘图脚本生成，先聚拢再循环翻卷，飞行轨迹由播放器控制。以下命令只需本机的 Node.js、Playwright 和浏览器。

```powershell
node scripts/motion/scenes/export-raincloud.mjs artifacts/new-cloud
node scripts/frames/runtime.mjs artifacts/new-cloud artifacts/new-cloud-playback
node --test scripts/motion/scenes/raincloud.test.mjs
```

更新云层时核对 `src/assets/pet/spell/cloud` 中的图集、锚点和分段。人物与云的相对位置、遮挡区域和时间标定集中在 [scene.json](../../src/assets/pet/spell/scene.json)。

## 让新动作支持三种头型

从无帽、无猫耳的正面动作制作透明图集，用 `--hatless` 在导出时定位头部。发布时将 `heads.json` 与 WebP、`animation.json` 放在同一动作目录。帽子和活动的猫耳由播放器添加，三种头型共用同一套底片。

```powershell
node scripts/frames/runtime.mjs artifacts/wave-frames artifacts/wave-playback --hatless
```

遇到遮挡、侧脸或任务栏裁切，可以在参数末尾追加一个校准文件。示例、坐标和现有带帽素材的复建方法见[头型和动作](../../docs/PET_HEADS.md)。

## 服装体积测量

`outfit-audit.mjs` 可单独运行。它只读项目中的立绘和动作包，在内存中验证七种表情用平静底图重建后的可见像素，输出实测体积、表情差异范围和简单颜色筛选的命中统计。用途与限制见 [全动作换装方案](../../docs/OUTFIT_DESIGN.md)。
