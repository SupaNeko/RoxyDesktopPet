# 洛琪希的头型和动作

在桌宠右键菜单顶部或「设置 → 常规 → 桌宠头型」选择帽子、无帽、猫耳。切换即时保存，保留当前姿势、脚底位置和下一次姿势切换的计时。新安装和从未设置过头型的旧库都默认戴帽子。

两只猫耳随呼吸一起移动，耳根固定，始终同步向外张或向内收。待机时小幅开合，动作间有停顿。选中猫耳或单击桌宠时双耳向外张，开始回复时双耳向内收。快摆共 360 毫秒，转动 96 毫秒，停住 84 毫秒，再用 180 毫秒复位。中途重复触发不会打断本次动作。每隔 10～22 秒也会自发快速开合一次。启用 Windows 减少动态效果时保留静态外观。

## 播放方式

- `app_settings.pet_head` 独立保存 `hat`、`bare` 或 `cat`。唯一写入口 `set_pet_head` 同步通知桌宠、菜单和设置窗口。保存其他设置时沿用数据库中的头型，避免旧表单覆盖新选择。
- [petHead.ts](../src/lib/petHead.ts) 在站姿原尺寸立绘上清除旧帽檐并补发顶、呆毛和鬓发。八种心情仍由各自的立绘和眼睑控制。头发、左右耳及前后帽檐的原点和耳根见 [kit.json](../src/assets/pet/heads/kit.json)。
- [earMotion.ts](../src/lib/earMotion.ts) 给出左右耳相对于各自耳根的角度。待机摆幅小于 5°，快速动作在 ±15° 内。耳朵在头发后面绘制，摆耳时只还原当前底帧并重画，保留眨眼和嘴型。没有选猫耳时不启动摆耳定时器。
- [petClip.ts](../src/lib/petClip.ts) 按同一份时间线、脚底锚点和图块索引播放所有头型。按需解码当前页和下一页。动作中切换头型时，先让当前动作继续播，等新图页读完再换。稳定坐姿只保存末帧，帽子和无帽互切时临时解码对应页。换头期间暂停使用旧底片补画眨眼，避免头型混叠。
- [petSpell.ts](../src/lib/petSpell.ts) 直接使用无帽底片。每帧按双眼位置、比例和角度贴上头饰，挥杖经过帽檐时在指定区域补绘前景。云层与人物共用时钟，换头时不会重新施法。
- [petLayout.ts](../src/lib/petLayout.ts) 对合成后的最终透明度按行取 `alpha > 16` 的像素区间，同步至原生命中测试。下沉从当前坐姿连同耳朵一起裁到栏沿。探头时先在固定画布设置裁剪线，再旋转头饰，手指仍可沿用原动作。窗口本身不下移。

## 新动作只制作一套无帽底片

1. 准备无帽、无耳、带完整呆毛的正面角色视频。让发型、脸型、大小与当前立绘一致，画面包含完整角色。按[透明帧工具](../scripts/frames/README.md)制作透明图集，确认脚底锚点与起止姿势。
2. 在项目根目录导出到新目录。需要现有 Node、FFmpeg 和本机浏览器工具。

```powershell
node scripts/frames/runtime.mjs artifacts/wave-frames artifacts/wave-playback --hatless
```

3. 将导出的 `animation.json`、所有 `atlas-*.webp` 和 `heads.json` 一起放入 `src/assets/pet/wave/`。动作播放器会自动读取轨迹。无帽直接使用底片，猫耳跟随头部，帽子由后檐和前檐合成。新增动作本身的触发时机和状态转换仍要在动作逻辑中接入，现有三条转换的速度和片名由 [posture.json](../src/assets/pet/posture.json) 管理。
4. 检查站坐衔接、快速低头、手和道具经过帽檐、眨眼、耳尖是否裁切和任务栏边缘。正常正面动作无需逐帧画头饰。大幅转向侧面、手穿过前檐和长时间遮脸可能需要校准或单独处理遮挡。

### 遮挡和校准

导出工具定位双眼后用刘海和脸部特征对齐到固定参考，避免逐帧累计偏差。短暂失去定位时只在前后都有定位值的情况下插值，并输出需复核的帧号。连续缺失超过 3 帧、开头或结尾缺定位、出现异常跳变都会停止导出，防止把漂浮的耳朵带进发布包。

可以提供一个可选校准文件。以下数值仅示范坐下动作的原画坐标。任务栏动作可另加整数 `clipY`，单位是未裁切画布内的像素。

```json
{
  "keys": {
    "71": [276, 343.7, 0.342, 0.104],
    "92": [266.2, 335, 0.34, -0.117]
  }
}
```

```powershell
node scripts/frames/runtime.mjs artifacts/wave-frames artifacts/wave-calibrated --hatless artifacts/wave-heads.json
```

- `keys` 用从零开始的 `animation.json` 播放帧序号，合并停帧后与原视频的 `sourceFrame` 可能不同。每项依次为双眼中点横坐标、纵坐标、相对 1070 × 1470 立绘的缩放倍率、顺时针转角（弧度）。原立绘的值为 `[520, 624.5, 1, 0]`。设为 `null` 表示该帧头饰完全不可见。
- 导出的 `positions` 与播放帧逐项对应，`bounds` 按帽檐和耳尖在摆动范围内的外轮廓预留位置。原图集的 `rect` 和 `anchor` 保持不变。只有探头等有固定遮挡线的动作才需要 `clipY`。
- 画面本身没有带帽时，无需填写 `alternate`。未提供任何 `heads.json` 的旧动作仍可按原样播放。

## 验证

```powershell
node --test scripts/frames/heads/track.test.mjs scripts/motion/scenes/raincloud.test.mjs
pnpm check
pnpm test
pnpm build
cargo test --locked --manifest-path src-tauri/Cargo.toml --features desktop-smoke --lib --release desktop_smoke -- --nocapture
```

定位测试覆盖细微移动、短暂缺帧、完全遮挡、错误参数和人工校准。前端测试覆盖抖耳时钟、眨眼与换页并发、取消和图集释放。Windows 验收在临时目录检查耳朵命中、切回无帽时穿透、计时不重置、不同缩放下的启动定位和上下屏边界。

## 旧素材的一次性转换

坐下和起身各有 121 帧，默认帽子沿用原片。任务栏探头有 173 条时间记录，初次露头、低位待机和说话沿用原图集。抬头和缩回复用第 2 页的十张图，抬头后的眨眼使用第 4 页，页号从 0 开始。无帽和猫耳共用 `bare-*.webp`，由 `heads.json` 的 `alternate` 逐页对应原图集。三种头型的探头素材合计约 3.22 MiB。原片、制作目录和预览不进入安装包。

[build-legacy.mjs](../scripts/frames/heads/build-legacy.mjs) 仅用于从本机保留的制作资料复建这批旧动作。它依赖 `artifacts/pose-concepts/hatless-standing/` 中确认过的立绘和分耳图、`artifacts/pose-motion/` 中的坐下与起身原始透明帧和探头无损图集。这些制作资料没有入库。使用项目内的成品资源进行正常开发或打包不依赖它们。

```powershell
node scripts/frames/heads/build-legacy.mjs artifacts/heads/new-export
```

核对输出目录中的 `assets` 后再合入 `src/assets/pet`，保留原有 `atlas-*.webp`。有 `watch` 片段的新版探头已经包含无帽底片和独立标定，转换时原样保留，旧试片的时间标定只适用于旧图集。新动作走上面的 `--hatless` 导出流程即可。
