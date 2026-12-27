# RoxyDesktopPet

洛琪希是常驻 Windows x64 桌面的中文陪伴应用。双击桌宠打开输入框，右键可进入设置、切换语音和学习模式、查看待办、会话历史与 API 消耗。数据保存在本机，对话模型和语音听写按需使用外部服务。

## 对话与陪伴

| 场景 | 桌宠会怎么做 |
| --- | --- |
| 日常闲聊 | 文字和语音共用主会话。通常只发一次模型请求，同时得到中文回复和表情。 |
| 追问记忆、查询或设置提醒 | 只提供本轮可能用到的工具。写入由本地校验，提醒到期时即使模型繁忙也能使用本地文案。 |
| 查资料、使用 MCP | 已配置相关能力时，耗时任务可在后台执行，完成后单独回复。 |
| 主动陪伴 | 默认关闭。开启后从最近交流、兴趣、共同经历或洛琪希自己的想法里挑一个话题，没有合适内容就跳过。不会读取电脑状态来找话题。 |
| 心情 | 互动影响语气、空闲表情和搭话间隔。说“晚安”暂停主动搭话 8 小时，说“别打扰我”暂停 2 小时，再次主动聊天即可恢复。定时提醒独立运行。 |
| 待机动作 | 默认服装的八种表情都能轻轻呼吸、自然眨眼。隐藏桌宠时暂停，关闭 Windows 的“动画效果”后显示静态立绘。 |
| 日语学习 | 内置 40 个日常词和双语例句，也可导入 Excel。后台 Agent 整理词本、更新学习偏好并根据作答安排下一步。 |

系统感知的任务栏应用、硬件占用和当前播放分别授权，初始均关闭。授权后，只在用户明确询问相应信息且模型选择调用时读取该项，或由用户在设置中手动预览。系统信息和工具结果可能交给当前模型处理。

## 日语学习和后台任务

打开“设置 → 日语学习”，启用并保存。可以说“每天学三个新词，重点练读音”，再说“考考我”。日常出题、判分、查看进度和自评都可在本机完成。说“帮我制定日语学习计划”时，洛琪希根据实际进度给出短期建议。建议可撤回，偏好可以直接编辑。

学习模式下自动整理默认开启，按相关交流和答题量触发。自动整理会将学习偏好、近期日语片段、作答情况和部分词条发给配置的模型，可在“偏好”中关闭。新增、修订和移除会留记录，移除的词可在回收站找回。[查看学习指令、排课和恢复方法](docs/JAPANESE_LEARNING.md)。

需要更长的分析时，可以说“在后台帮我整理这周的读书计划”。桌宠先确认接单，再独立起草和复核。进入“历史会话 → 后台任务”可查看结果或取消。后台任务不会阻塞普通聊天。已经提交给外部服务的操作无法通过取消撤回。

## 本地插件

1. 先在自己的终端中验证脚本或独立程序。打开“设置 → 本地插件”，可以复制一段不含个人信息的编写说明交给 AI。
2. 点“添加动作”，选择实际运行的 `.exe`。使用 Python、Node.js 或 PowerShell 时，选择对应解释器。每格传递一个固定参数，路径有空格也不必加引号。工作目录默认使用程序所在目录。
3. 保存后核对程序、全部参数和目录，确认信任并启用，再打开总开关。总开关和新动作初始均关闭。
4. 点桌宠旁的魔法书，点击面板中的动作即可启动。再次点书或按 Esc 合上面板，运行中的动作会继续。也可以在右键菜单的“快捷动作”中启动，或在设置里试运行、取消。

**魔法书与图标**  面板默认在桌宠上方，拖动标题栏可固定位置，重启后恢复。点右上角“回到桌宠上方”恢复跟随。添加或编辑动作时可选内置图标或本机 PNG、JPG、WebP、ICO 图片，保存时只保留缩略图。没有已启用动作或开启鼠标穿透时隐藏魔法书。
4. 运行中可在设置中取消，也能查看最近结果。普通脚本按退出码判断成败，需要进度时参阅[本地脚本插件约定](docs/LOCAL_SCRIPT_PLUGINS.md)。移除登记会保留脚本文件。

**只信任自己核对过的路径及后续内容。** 脚本拥有当前用户权限，可以读写文件和访问网络，桌宠不提供沙箱。运行时、依赖和辅助进程由脚本作者管理。取消只停止直接启动的进程，已经产生的操作无法撤销。动作只响应你在魔法书、菜单和设置页的手动点击，聊天、模型和后台任务都无法启动它们。

登记信息以明文保存在 `data/local-actions.json`，请勿在参数中填写凭据。最近结果只在本次运行期间可见，输出不进入历史、记忆、语音或模型。重启不会重放动作。

## 从旧版本升级

退出桌宠后先备份整个 `data/` 和 `.env`，再启动新版。旧版 `chatpet.db` 会尝试迁到 `roxydesktoppet.db`。首次升级会在 SQLite 事务中导入有效记忆和偏好总结，保留已有会话、待办、学习记录与旧记忆表。新版会删除旧检索服务的配置列，回退旧版时请使用升级前的备份。

**记忆只需要本地文档。** 打开“设置 → 记忆”，可逐篇查看、编辑和清空。每行记录一件事，点“保存此文档”写入。文档仍在 `data/roxydesktoppet.db` 中，无需单独部署记忆服务。原有检索服务的环境变量会被忽略。

聊天时会把有限的相关片段发给对话模型。自动整理默认开启，每累计 30 条主会话的输入与回复，后台使用用户发言和已有文档片段整理事实。关闭后仍可手动维护文档，已存内容继续参与聊天。[查看记忆迁移、隐私边界和冲突处理](docs/local-memory-design.md)。

## 配置对话与语音

凭据以明文保存在本机的配置文件或 SQLite 数据库中。不绑定 Windows 账户，界面掩码只用于避免意外展示。请妥善保管应用目录和备份。

首次开发时可用 `Copy-Item .env.example .env` 创建配置。已有 `.env` 时直接编辑，避免覆盖。开发版读取项目根目录，发布版读取 `RoxyDesktopPet.exe` 同目录。保存后重启生效。

```dotenv
DEEPSEEK_API_KEY=
DEEPSEEK_BASE_URL=https://api.deepseek.com
DEEPSEEK_MODEL=deepseek-v4-flash

XFYUN_ASR_APP_ID=
XFYUN_ASR_API_KEY=
XFYUN_ASR_API_SECRET=
```

- **对话**支持兼容 Chat Completions 的服务。填写模型密钥，自定义地址填到基础路径，程序会追加 `/chat/completions`。模型应支持函数调用和 JSON 输出。未配置模型时，本地文档编辑、已设的提醒、词表复习和设置仍可用。
- **语音输入**可在“设置 → 语音”填写讯飞凭据，也可以在 `.env` 配置。持续监听在本地分句，按住说话默认用 F8。识别时会将语音片段发送给讯飞。文字输入无需麦克风和讯飞凭据。
- **语音输出**默认关闭。需要兼容的 NVIDIA 显卡和单独分发的 GPT-SoVITS v2ProPlus 语音扩展。将扩展解压到程序目录，确认 `voice/manifest.json` 存在，然后在“设置 → 语音”选择 GPT-SoVITS 并保存。日常气泡只显示中文正文，不附带发送时间或朗读译文。日语朗读在本机流式合成，扩展缺失或推理失败时保留中文文字。
- **外部能力**可在“常规”配置博查或 Tavily，在“MCP”添加服务，在“编程联动”配置任务结束通知。更换外部服务地址时请重新填写凭据。仅接入信任的服务，本地 MCP 会运行你配置的命令。

### 比较八种语气

打开“设置 → 语音”，启用 GPT-SoVITS。在“试听语气”中选择平静、欣慰、害羞、撒娇、委屈、责备、战斗或自嘲，点击“保存并试听”。这会保存设置并在本机朗读同一句日语，便于逐项比较。试听选择只对这次测试生效，不会写入心情、聊天历史或语音缓存。

0.1.4 安装包更新了七种情绪的录音，沿用原平静参考。已有 v2ProPlus 扩展可继续使用。安装目录下的 `resources/voice/roxy/references/manifest.json` 把每种情绪对应到固定音频和日文转写，旧扩展中的多余录音不会再被随机选中。

### 语音服务无法启动

本地推理使用 `127.0.0.1:9880`，健康检查和合成请求绕过系统代理。先确认扩展解压位置、驱动和模型版本，然后检查端口是否被其他程序占用，或位于 Windows 的预留范围内。

```powershell
Get-NetTCPConnection -LocalPort 9880 -ErrorAction SilentlyContinue
netsh interface ipv4 show excludedportrange protocol=tcp
```

退出时应用只关闭自己启动的推理进程。更多信息见[语音架构](docs/PRODUCT_AND_VOICE_ARCHITECTURE.md)。

## 开发与打包

准备 Node.js、pnpm、Rust stable、Windows C++ 构建工具和 Microsoft Edge WebView2 Runtime。发布程序使用系统 DirectML、DirectX 和 Microsoft Visual C++ x64 运行库。在干净的系统上请先确认这些运行组件可用。

```powershell
pnpm install
pnpm check
pnpm test
pnpm build
cargo test --locked --manifest-path src-tauri/Cargo.toml
pnpm tauri dev
```

`pnpm dev` 可单独预览前端，在 `http://127.0.0.1:1421/?view=settings` 查看设置。浏览器预览使用演示数据，不会读写桌面应用的数据库。

`pnpm tauri build` 生成 Windows NSIS 安装包，输出到 `src-tauri/target/release/bundle/nsis/`。本体提供情绪参考音频和清单，推理运行时与模型仍单独打包。已备好 GPT-SoVITS 源码、固定运行时和洛琪希模型的机器可以单独构建扩展。

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-gpt-sovits-voice-bundle.ps1
```

生成的扩展 ZIP 位于 `artifacts/`。复用构建目录时，`-ReuseStage` 会同步新版语音参考。只需要为便携版更新备用参考时，可运行下面的命令，生成 `RoxyVoice-references-1.0.2.zip` 和校验文件。此操作无需下载模型。退出桌宠后，将补丁覆盖到程序目录的 `voice/references/`，注意 ZIP 已包含 `voice` 这层路径。

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-gpt-sovits-voice-bundle.ps1 -ReferencesOnly
```

请勿提交 `.env`、数据库、日志、语音缓存或模型文件。

## 进一步阅读

- [重构说明与验收](docs/REFACTOR.md) · [开发指南](docs/DEVELOPMENT.md) · [功能边界](docs/REQUIREMENTS.md)
- [MCP 接入](docs/MCP_DESIGN.md) · [编程联动](docs/TOOL_HOOK_DESIGN.md) · [后续计划](docs/TODO.md)
- [GPT-SoVITS](https://github.com/RVC-Boss/GPT-SoVITS) · [语音模型参考](https://www.bilibili.com/video/BV1HfF6zNEK8) · [人设参考](https://github.com/umikok7/Roxy-SKILL)

语音模型、角色素材和第三方运行时的分发许可需分别核对。
