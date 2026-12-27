# AGENTS.md

> 本文面向 AI 编码代理，提供 RoxyDesktopPet 项目的架构、构建与协作约定。阅读本文前不需要任何项目背景知识。
> 项目文档与代码注释均以**中文**为主要语言，修改代码和文档时请沿用中文。

## 1. 项目概览

RoxyDesktopPet 是一个**仅限 Windows x64** 的本地优先（local-first）AI 桌面陪伴应用，绑定固定角色「洛琪希」（Roxy），提供文字交流、语音输入和可选的本地语音输出。项目不是通用角色平台，也不以生产力工具为目标。

核心功能：

- 以洛琪希人设进行中文回复（OpenAI-compatible Chat Completions API）。
- 文字输入、持续语音输入和全局「按住说话」（科大讯飞语音听写 WebAPI 做 ASR）。
- 主动对话、待办提醒（SQLite 可靠调度）。
- 可选 GPT-SoVITS v2ProPlus 本地日语语音输出（需 NVIDIA GPU，模型和运行时独立分发，参考音频随本体安装）。
- 基于本机 SQLite 的五份可编辑记忆文档，后台观察者按批整理主会话用户发言。详见 `docs/local-memory-design.md`。
- 主会话按需使用本地工具，后台执行耗时任务。心情按会话持久化并随时间衰减，主动搭话不读取系统状态。
- 日语学习模式内置入门词本，可选导入 `data/wordgroups/*.xlsx`。本机选题、判分和排期，学习 Agent 可维护词条、双语例句、释义、偏好及短期建议。按词本和会话取材，修订可撤销，移除可恢复。支持隔离学习、持续出题、手动自评和历史回顾。详见 `docs/JAPANESE_LEARNING.md`。
- MCP 服务器接入（rmcp crate）、编程工具完成提醒（Tool Hook）、只读系统感知（任务栏应用 / 硬件占用 / SMTC 当前播放）、联网搜索工具。
- 本地插件通过魔法书面板、设置和快捷菜单手动运行用户核对的固定动作，默认关闭。协议和边界见 `docs/LOCAL_SCRIPT_PLUGINS.md`。
- 可选开机自启（默认关闭，保存设置后写入或移除当前用户 Windows 启动项）。
- API 消耗统计（右键菜单「消耗统计」页：ASR 调用次数、LLM 调用次数与输入/输出 token，观察者单独归类）。

**命名说明**：仓库名/产品名/包名已统一为 `RoxyDesktopPet`（npm 包与 Cargo 包名为 `roxydesktoppet`，Tauri identifier 为 `com.roxydesktoppet.desktop`，Rust lib 为 `roxydesktoppet_lib`，二进制名为 `RoxyDesktopPet`）。历史名为 `chatpet`，启动时会自动将旧数据库 `chatpet.db` 迁移为 `roxydesktoppet.db`；更早文档中残留的「ChatPet」均指本项目。

## 2. 技术栈

| 层 | 技术 |
| --- | --- |
| 前端 | Svelte 5（runes 语法，`$state`/`$derived`）+ TypeScript + Vite 6，`lucide-svelte` 图标 |
| 桌面壳 | Tauri 2（WebView2），包管理用 pnpm |
| 后端 | Rust 2021（rust-version 1.80），tokio 异步运行时 |
| 数据 | SQLite（rusqlite bundled），单文件 `data/roxydesktoppet.db` |
| 音频 | cpal（采集）、rodio（播放）、voice_activity_detector（VAD）、tokio-tungstenite（讯飞 ASR WebSocket） |
| 网络 | reqwest（对话、搜索、本地语音）、rmcp（MCP 客户端，stdio + Streamable HTTP） |
| 学习模式 | calamine（解析 data/wordgroups/*.xlsx 单词组配置） |
| Windows 集成 | windows-sys / windows crate（托盘、全局输入钩子、命中测试、SMTC、DWM）、sysinfo（硬件占用）、tauri-plugin-autostart（开机自启） |

## 3. 目录结构与模块划分

```text
├─ src/                     # Svelte 前端（刻意保持极简）
│  ├─ App.svelte            # 轻量入口，按窗口 label 或 ?view= 选择视图
│  ├─ views/                # 六个常规窗口与按需创建的魔法书面板，设置分类位于 views/settings/
│  ├─ lib/api.ts            # Tauri invoke 封装，浏览器演示数据见 preview.ts
│  ├─ lib/events.ts         # 事件类型和监听释放，异步读取防止过期覆盖
│  └─ lib/types.ts          # 与 Rust 端对应的类型定义
├─ src-tauri/
│  ├─ src/
│  │  ├─ main.rs            # 入口，仅调用 roxydesktoppet_lib::run()
│  │  ├─ lib.rs             # 应用装配：.env 读取、状态注册、托盘、窗口事件、全部 Tauri commands 注册
│  │  ├─ commands.rs        # 窗口、状态、历史、权限等命令，领域命令在相应模块中
│  │  ├─ conversation.rs / intent.rs / chat_tools.rs / turns.rs  # 主对话、当轮工具范围和并发控制
│  │  ├─ llm.rs / reply.rs / persona.rs  # 共享请求、回复协议和人设
│  │  ├─ settings.rs / settings_store.rs / config.rs  # 设置、持久化和运行时配置
│  │  ├─ db.rs / schema.rs / schema.sql  # 连接、会话、启动迁移和基础表
│  │  ├─ audio.rs / asr.rs  # 麦克风采集 + VAD 状态机 + 讯飞 ASR
│  │  ├─ voice_commands.rs / voice_output.rs  # 语音输入编排、GPT-SoVITS 流式播放与取消
│  │  ├─ voice_reference.rs # 按清单选择日语参考、校验转写和 WAV 文件头
│  │  ├─ gpt_sovits.rs      # GPT-SoVITS 本地推理子进程生命周期管理
│  │  ├─ memory.rs / memory_store.rs / observer.rs  # 文档摘录、编辑、一次性导入与后台整理
│  │  ├─ mood.rs / companion.rs  # 心情、主动选题和去重
│  │  ├─ agent.rs           # 独立后台任务，处理分析复核、学习整理、搜索与 MCP
│  │  ├─ local_actions.rs / local_action_*.rs  # 手动动作的授权、登记、并发、直接进程与输出协议
│  │  ├─ mcp.rs / mcp_commands.rs / mcp_config.rs  # 连接、管理命令和配置校验
│  │  ├─ scheduler.rs / schedule_store.rs / reminder_store.rs  # 主动搭话、复习与待办调度
│  │  ├─ tool_hook.rs / tool_hook_config.rs / hook_server.rs  # OpenCode、Codex、Kimi 任务结束提醒
│  │  ├─ system_monitor.rs / media_control.rs  # 只读系统感知（任务栏、硬件、SMTC）
│  │  ├─ study.rs / study_store.rs / study_commands.rs  # 导入、三选一、判分、学习历史和设置命令
│  │  ├─ learning_intent.rs / learning_agent.rs # 解析管理指令、筛选材料、后台提案与权限校验
│  │  ├─ learning_store.rs / learning_plan.rs / learning_guide.rs # 词本修订、复习计划和短期建议
│  │  ├─ japanese.tsv       # 内置的日语入门词和双语例句
│  │  ├─ search.rs          # 联网搜索工具
│  │  ├─ usage.rs           # API 消耗统计埋点（usage_events 表，全局 AppHandle 无侵入记录）
│  │  │                     # 学习模式：messages 表含 session 列（main/study 隔离），quiz_records 表持久化每道复习题与用户作答
│  │  ├─ global_input.rs / native_hit_test.rs / pet_interaction.rs / fullscreen_watch.rs  # 桌面交互
│  │  └─ logger.rs          # log_info!/log_warn!/log_error! 宏（脱敏日志，写入 data/logs/）
│  ├─ resources/voice/roxy/references/ # 八种情绪的日语录音和清单
│  ├─ tauri.conf.json       # 7 个窗口定义（pet / pet-menu / action-book / settings / todos / history / usage）、CSP、NSIS 打包配置
│  └─ capabilities/default.json  # Tauri 权限
├─ docs/                    # 设计文档（见第 8 节）
├─ scripts/                 # PowerShell：语音扩展包构建与 GPT-SoVITS 开发环境准备
├─ public/                  # 洛琪希 8 种情绪 PNG（构建时复制到 dist/）
├─ data/                    # 运行时数据（roxydesktoppet.db、日志、窗口位置、wordgroups/ 日语单词组 xlsx），gitignored
├─ voice/                   # GPT-SoVITS 语音扩展（运行时、模型、参考音频），gitignored
├─ tools/                   # 美术素材处理脚本（Python/Node），gitignored
└─ artifacts/               # 发布产物（语音扩展 ZIP），gitignored
```

架构要点：

- **UI 只通过 Tauri `invoke` 和事件订阅访问后端**，不持有明文 API Key，不直接请求模型 API。
- 所有可靠状态（消息、待办、记忆、提醒 occurrence）写入 SQLite，不只存在内存中。
- 同一时刻只允许一个主 LLM 工具循环（`ConversationState` 互斥锁）；P0 提醒 > P1 用户交互 > P2 主动消息。
- 语音输出是可选能力门控：任何环节缺失（扩展包、GPU、凭据）都降级为纯文本，**不得影响主对话链路**。新语音到达时会打断尚未播完的旧语音（voice_output.rs 的 Playback 取消信号和播放器句柄）。
- `.env` 读取位置：开发时读项目根目录，发布版读 exe 同目录（见 `config.rs` 中 `cfg!(debug_assertions)` 分支）；`data_dir()` 同理。

## 4. 构建与开发命令

环境要求：Node.js、pnpm、Rust stable、Microsoft Edge WebView2 Runtime。

```powershell
Copy-Item .env.example .env   # 首次使用时填写大模型与可选的讯飞 ASR 凭据
pnpm install
pnpm check                    # svelte-check 类型检查（改动前端后必跑）
pnpm test                     # Vitest 只运行 src/ 下的项目测试
pnpm build                    # vite build → dist/
pnpm tauri dev                # 开发模式（自动先起 vite，端口固定 127.0.0.1:1421）
```

Rust 单独检查与测试：

```powershell
cd src-tauri
cargo check
cargo test                    # 单元测试以 #[cfg(test)] 模块内联在各 .rs 文件中
```

## 5. 测试策略与现状

- **Rust 单元测试为主**。各模块中的 `#[cfg(test)] mod tests` 使用临时数据库、模拟响应或本机回环服务。改动这些模块时应运行 `cargo test` 并为纯逻辑函数补充测试。
- 运行 `pnpm build` 后可用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --features desktop-smoke --lib --release desktop_smoke -- --nocapture` 在临时目录验收隐藏 WebView2 窗口与真实 IPC。
- 前端使用 `pnpm test` 运行 Vitest。`vitest.config.ts` 只收集 `src/` 的项目测试，避免加载 `voice/` 内第三方代码。
- `docs/DEVELOPMENT.md` 列出了自动测试与 Windows 专项验收范围。
- 无 CI/CD：仓库没有 `.github/workflows` 或其他流水线配置。

## 6. 代码风格与约定

- **注释、日志、文档一律使用中文**；代码标识符使用英文。
- 前端 `App.svelte` 是窗口入口，新增功能优先在 `src/views/` 的现有视图或标签页内扩展，不要贸然拆分路由框架。
- Rust 各模块为扁平单文件，不建子目录；新功能先评估能否归入现有模块。
- 日志使用 `logger.rs` 的 `log_info!/log_warn!/log_error!` 宏，**不得记录 API Key**；完整 Prompt、ASR 音频、翻译文本默认不写日志。
- 与 LLM 的 JSON 交互必须做容错解析（允许 Markdown fence 包裹），工具参数由 Rust 端校验，模型不得直接写数据库。
- 设置项的增改需同步 `schema.rs` / `schema.sql` 和 `settings_store.rs`、`settings.rs` 中的默认值与读写、`src/lib/types.ts` + `src/lib/settings.ts` + `src/lib/api.ts`、`src/views/settings/` 中的界面。

## 7. 打包与发布

```powershell
pnpm tauri build   # 输出 NSIS 安装包到 src-tauri/target/release/bundle/nsis/（currentUser 安装模式）
```

语音扩展包（仅限已备好 GPT-SoVITS 源码、固定 Python/CUDA 运行时与洛琪希模型的机器）：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-gpt-sovits-voice-bundle.ps1   # 产物在 artifacts/
```

- release profile 开启 `debug = true`：保留调试符号以便从 .dmp 反解崩溃堆栈，不影响优化等级。
- 发布版运行时目录约定：exe 同目录下的 `.env`、`data/`、`voice/manifest.json`（语音扩展解压后不嵌套额外目录）。

## 8. 文档索引

| 文件 | 内容 |
| --- | --- |
| `README.md` | 项目定位、外部服务凭据配置、开发与打包步骤 |
| `docs/REQUIREMENTS.md` | 需求规格（产品目标、非目标、隐私边界） |
| `docs/DEVELOPMENT.md` | 总体设计文档（模块架构、音频链路、调度、测试策略） |
| `docs/PRODUCT_AND_VOICE_ARCHITECTURE.md` | 产品边界与语音全链路架构 |
| `docs/local-memory-design.md` | 当前长期记忆方案和迁移边界 |
| `docs/REFACTOR.md` | 重构原因、验证方法和已知限制 |
| `docs/JAPANESE_LEARNING.md` | 日语词本、学习档案、排课和恢复 |
| `docs/LOCAL_SCRIPT_PLUGINS.md` | 本地动作的手动接入、通知协议和隔离测试 |
| `docs/MCP_DESIGN.md` | 服务器生命周期、外部工具与任务边界 |
| `docs/TOOL_HOOK_DESIGN.md` | 编程工具联动提醒设计 |
| `docs/TODO.md` | 待办与已知限制 |

遇到历史设计与现状冲突时，以代码和 `local-memory-design.md`、`MCP_DESIGN.md` 等较新文档为准。

## 9. 安全与隐私注意事项

- 凭据按项目约定在本机明文保存。已保存的密钥不回传前端，日志保持脱敏，备份和问题报告中不要夹带配置、数据库或凭据。
- `.env` 含 API 凭据，**绝不提交**（已 gitignored；只有 `.env.example` 入库）。同样不入库的还有 `data/`、`voice/`、`tools/`、`artifacts/`、`*.log`。
- `tauri.conf.json` 配置了收紧的 CSP（`connect-src 'self'` 等），改动前端网络请求前先看它。
- 内置聊天与模型工具不执行任意命令、不读任意文件、不截屏、不读取剪贴板或浏览历史。系统感知（任务栏、硬件、播放）有独立的用户授权开关，默认关闭。
- `local_action_commands.rs` 是用户手动操作的独立入口。设置窗口核对来源及信任，仅设置、菜单和打开的魔法书面板能按 ID 启动固定动作。模型、后台代理、MCP 与外部通知不能访问本地动作。脚本有当前用户权限。个人脚本、`data/local-actions.json` 和运行结果不得进入 Git、发布资源或诊断。只用临时通用脚本验收。
- Tool Hook 的本地 HTTP 端口只接收事件信号，不开放控制类能力。
- 第三方素材（GPT-SoVITS 运行时、洛琪希模型、表情 PNG）的分发许可需单独审查，不因主项目许可自动获得分发权。
- 不要执行 `git commit`/`push` 等变更操作，除非用户明确要求。
