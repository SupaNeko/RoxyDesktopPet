# 日语语音引擎调研与显存预算

调研日期为 2026 年 12 月 27 日。目标是让洛琪希在聊天时尽快开口，在游戏或渲染需要显存时让出资源。当前默认语音引擎仍是可选的 GPT-SoVITS v2ProPlus，Irodori 尚未集成。

## 选型结论

优先管理现有推理进程的生命周期。在显存不足时退出桌宠自己启动的进程，保留中文回复和麦克风输入，稳定恢复后再加载。待机时语音进程几乎不做 GPU 计算，权重、缓存和 CUDA 上下文依然占用显存。整卡利用率无法单独说明语音进程占了多少显存。

若以首句延迟和情感控制为目标，下一轮对比优先选择 Irodori v5 Small MF。它使用蒸馏的四步采样，支持参考音色、风格描述和说话标签。普通 v5 Small RF 默认 40 步，直接把它改成四步有质量损失。[MF 模型卡](https://huggingface.co/Aratako/Irodori-TTS-v5-Small-MF) · [官方推理说明](https://github.com/Aratako/Irodori-TTS/blob/main/docs/inference.md)

## 性能数据及边界

| 引擎 | 加载后或近期空闲 | 测试峰值 | 预热后请求耗时中位数 |
| --- | --- | --- | --- |
| GPT-SoVITS v2ProPlus，CUDA FP16 | 刚启动 1,985 MiB，合成后空闲 1,719 MiB | 2,065 MiB | 收到前 300 ms 音频用 0.735 秒，收齐用 2.106 秒 |
| Irodori v5 Small MF，官方服务 BF16 | 加载后约增加 3.3–3.5 GB | 约增加 5.2 GB | 收齐用 0.37 秒 |
| Irodori v5 Small RF，官方服务 BF16 | 加载后约增加 3.3–3.5 GB | 约增加 5.6 GB | 收齐用 1.38 秒 |

**第一行是本机实测。** Windows x64、RTX 4070 Ti SUPER 16 GB、驱动 610.88。开发目录已有的离线语音服务使用临时回环端口、独立配置副本、固定平静参考、随机种子 167、`streaming_mode=2`、`cut5`、单条合成。启动到可用耗时 44.35 秒，首次请求等待 7.74 秒才达到播放缓冲量。之后用 15、24 和 32 个字符的三句日文各测四次，音频长 2.22、3.80 和 5.65 秒。12 次热请求的首段可播放时间为 445–1,405 ms。耗时不含对话模型、系统播放器和音频设备。按 Windows 进程专用显存约每 100 ms 采样，峰值含启动阶段，可能漏掉瞬时尖峰。末次合成约 3 秒后测到空闲数据，进程工作集约 2.90 GiB。

**后两行来自同型号显卡的公开测试。** 测试者在 Windows 11 用 13 秒参考录音，9 句各生成 3 次，音频长 2–17 秒。MF 首次启动约 45 秒，v5 后续启动约 21 秒。文中报告的是加载后增量，未单独公布合成后长期待机值。跨机器、文本、参考音频和显存统计口径不同，不能据此计算精确加速倍数。[原始测试第 3、4 节](https://note.com/yuu17343294600/n/n3eeba800d8f8)

TTS Studio 的 Q8_0 方案尚无同条件实测。按量化权重、编解码器和运行时开销预留约 2–3 GB 仅供规划，不能保证低于现有引擎。其他运行时的 [Q8 模型文件](https://huggingface.co/sakasegawa/Irodori-TTS-v5-Small-MF-GGUF)大小不代表进程常驻显存。[训练桌面版](https://github.com/normalllll/Irodori-TTS-Desktop/blob/main/README_zh.md)的约 8 GB 和 INT8 约 5 GB 也是整张显卡的容量建议。

## 音色和接入方式

- [官方训练工具](https://github.com/Aratako/Irodori-TTS/blob/main/docs/training.md)支持完整微调、LoRA 和说话人嵌入。现有 GPT-SoVITS 权重不能直接加载。既有素材有 239 条 32 kHz 单声道 WAV，约 19 分 57 秒，其中 235 条在 3–12 秒之间。只统计了文件头，训练前仍需确认使用授权、筛除噪声及串音、校对日文转写，并保留独立试听集。可先用固定说话人参考配合八种语气描述验证风格。
- [视频所示桌面包](https://www.bilibili.com/video/BV1ncCmzFEkC/)没有在本机安装，无法确认与公开工程版本相同。公开桌面版能离线转写、校对、训练和导出 LoRA，INT8 用于推理。核心与官方服务采用 MIT，训练桌面版标注 GPL-3.0，发布前应分别核对软件、模型及录音的许可。
- [官方服务](https://github.com/Aratako/Irodori-TTS-Server/blob/main/README.md#L312-L417)支持动态 LoRA 和风格控制。启用 SSE 与文本切分后，先合成完整的第一段，后续各段可在前段播放时生成。缩短[首句切分阈值](https://github.com/Aratako/Irodori-TTS-Server/blob/main/README.md#L590-L623)有助于长文本尽早出声。单个短句仍须完成本段计算。接入时仅监听回环地址，与现有服务使用不同端口。
- [TTS Studio 的原生引擎](https://github.com/normalllll/tts_studio/blob/main/docs/engines_zh.md)支持 Q8_0 与 v5 LoRA。[无窗口服务](https://github.com/normalllll/tts_studio/blob/main/docs/headless_zh.md)默认端口 9880 与现有服务冲突。[网关的合成接口](https://github.com/normalllll/tts_studio/blob/main/docs/agents_zh.md#L115-L135)返回完整 WAV，桌宠需要分句预取。[作者的 5080 测试](https://www.bilibili.com/video/BV1FfUnzPEug/)在预热后用 RF、LoRA、FP32 和 40 步生成 63.6 秒音频，中位耗时 3.92 秒，这组数据只说明吞吐量。
- [Irodori-Rust](https://github.com/HELPMEEADICE/Irodori-Rust)支持短语级流式和 WebSocket 输入。调研时的[服务实现](https://github.com/HELPMEEADICE/Irodori-Rust/blob/main/src/server.rs#L503-L505)拒绝动态 LoRA 请求。它的缓冲池数字也不能代替整进程显存。

## 显存管理实测

2026 年 12 月 27 日，在上述开发机上用调试版、离线语音包、临时端口和临时配置副本验收。两轮都从启动开始完整合成一句日语，注入一次模拟的 128 MiB 可用显存读数，确认受管进程退出且端口关闭。恢复阶段只接受真实驱动读数，按管理器给出的预热信号再次加载和合成。测试校验 WAV 响应，没有播放声音，也没有人为填满显存。

| 场景 | 首次就绪 | 首次合成后可用 | 满足恢复条件时可用 | 触发暂停至允许加载 | 再次就绪耗时 | 从开始重新加载到收齐 WAV |
| --- | --- | --- | --- | --- | --- | --- |
| 每次运行 CUDA 自检 | 64.68 秒 | 5,887 MiB | 7,786 MiB | 24.01 秒 | 29.36 秒 | 36.34 秒 |
| 复用本次运行的自检 | 28.14 秒 | 5,664 MiB | 7,403 MiB | 24.02 秒 | 25.58 秒 | 31.52 秒 |

第二轮从模拟暂停到服务再次就绪合计约 49.6 秒。20 秒从首个合格样本起算，表中还包含释放、确认端口关闭、采样对齐等耗时。等待期间仍可文字聊天。若游戏持续占用显存，等待会更长。生产环境恢复时只预先加载服务，收到新朗读请求后才合成。表中收齐 WAV 的时间包含测试立即发起的合成。

两次回收前后，整卡可用显存分别增加约 1.85 和 1.70 GiB，与进程测量的量级相符。这是整卡读数，可能包含其他应用的波动。磁盘缓存、并发编译及其他负载会影响冷启动，不应把两次耗时之差全部归因于自检优化。当前只在桌宠进程内记住通过检查的解释器路径，启动异常会清空记录。没有保留额外的 Python 进程、CUDA 上下文或模型权重。

单独用相同参数运行显存采样工具，启动 0.8 秒后观察 10 秒，取得 6 行驱动读数。五次测得的 Windows 进程工作集均为 31.32 MiB，这是系统内存。进程 CPU 时间增量在此次采样精度下为 0，不能据此断言完全没有 CPU 或驱动开销。关闭保护、关闭朗读或空闲休眠时不保留该进程。

在装有开发语音包且显存充足的机器上，从项目根目录运行以下可选测试。它会真正加载模型两次，默认测试集不会执行。

```powershell
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib voice_manager::tests::local_voice_release_and_recovery -- --ignored --nocapture
```

## 后续验证

同机轮流运行候选服务，固定参考、台词、系统负载和播放器。分别记录冷启动、首段可播、整句完成、待机显存、峰值、工作集和游戏帧时间。盲听八种情绪、长句衔接、尾音和专有名词，检查打断、取消及恢复后是否重读。保留中文气泡和日文朗读分离的行为。现行服务管理见[语音架构](PRODUCT_AND_VOICE_ARCHITECTURE.md)。
