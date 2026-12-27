# RoxyDesktopPet 开发指南

目标平台为 Windows 10/11 x64。界面使用 Svelte 5、TypeScript、Vite 和 Tauri 2。Rust 负责业务决策、外部请求、本机设备和 SQLite 写入。运行步骤及配置样例见 [README](../README.md)，行为边界见[需求与验收](REQUIREMENTS.md)。

## 1. 入口和数据位置

`src-tauri/src/main.rs` 调用 `lib.rs` 的 `run`。启动时先迁移并打开数据库、安装内置日语词本，再解析模型和语音输入配置并注册 Tauri 状态。窗口可能在 `setup` 尚未结束时请求设置，所以命令依赖的状态在创建窗口前就要可用。`setup` 负责窗口事件、托盘、输入钩子、调度器、记忆整理、工具连接和开机自启同步。

| 位置 | 用途 |
| --- | --- |
| `.env` | 主模型、可选的讯飞听写凭据，进程启动时读取 |
| `data/roxydesktoppet.db` | 消息、设置、记忆文档、心情、话题、提醒、任务、学习和调用统计 |
| `data/local-actions.json` | 本地动作的版本、总开关和固定配置。无登记时无需创建，最近运行状态只存于内存 |
| `data/logs/` | 脱敏后的诊断日志 |
| `data/wordgroups/*.xlsx` | 用户提供的单词组 |
| `voice/manifest.json` | 可选的本地语音扩展清单 |
| `resources/voice/roxy/references/` | 随 NSIS 安装的参考清单与八条日语录音，开发时位于 `src-tauri/` 下 |

调试版以项目根目录为基准，发布版以程序目录为基准。运行目录必须可写。配置文件和数据库中的凭据按本地明文保存。既有密钥只在后端使用，设置返回值不包含原密钥。测试只能使用合成数据和临时数据库，不要在真实配置上试迁移或覆盖保存。

## 2. 界面与 IPC

`src/App.svelte` 根据窗口标签或预览参数 `?view=` 选择视图，按需加载 `src/views` 下的模块。`pet`、`pet-menu`、`settings`、`todos`、`history`、`usage` 保持各自的窗口生命周期。辅助窗口通常关闭后隐藏，重新聚焦时要能读到其他窗口修改后的状态。

| 模块 | 维护职责 |
| --- | --- |
| `src/lib/types.ts`、`api.ts` | 跨层数据形状、命令参数和返回值，浏览器环境走 `preview.ts` |
| `events.ts`、`window.ts` | 事件订阅、卸载与异步读取的先后次序、窗口操作 |
| `petLayout.ts`、`views/Pet.svelte` | 图片透明度掩码、可点击区域、文字输入、气泡队列、当前题目 |
| `settings.ts`、`views/Settings.svelte` | 通用设置草稿与保存，七个标签页按功能分开 |
| `memory.ts`、`mcp.ts` | 文档冲突处理、服务表单与 JSON 之间的受检转换 |
| `history.ts`、`usage.ts`、`format.ts` | 时间线、调用统计和格式化的纯函数 |

所有模型调用都在 Rust 侧。添加一项设置时同步检查 `schema.rs`、`settings_store.rs`、`settings.rs`、前端类型、预览默认值、界面和测试。添加命令时在 `lib.rs` 注册并检查对应窗口的权限。菜单只开放需要的窗口操作。新增长期监听必须能在组件销毁时解除，包含监听尚未注册成功时就关闭窗口的情况。

## 3. 一轮文字或语音对话

1. `conversation.rs` 把文字或识别后的文本交给同一入口。限制空白输入和长度。`turns.rs` 取消低优先级草稿，串行执行用户回合。
2. `PreparedTurn::prepare` 读取配置和最近的同会话记录，保存用户原话和安静请求。主会话从本地文档选取最多 1400 字摘录，隔离学习不读取主会话记忆。历史上下文最多 23 条旧消息，旧文本总预算 6000 字，当前输入单独完整保留。
3. `intent.rs` 用当前中文表达选择候选能力。只有明确的提醒追问才会短暂借用上一轮。`reply.rs` 按需构造返回字段，未启用朗读时省略日文，日常消息不载入词表。
4. `chat_tools.rs` 让模型在同一次请求中选择回复或调用工具。本机工具核验权限和参数，成功后将结果交还模型。普通回复一次完成，允许一次格式纠正，最多 4 轮模型请求、6 次实际工具调用，主请求整体最多等待 50 秒。已写入的待办即使遇到模型超时也要给出本地回执。
5. `PreparedTurn::commit` 再次核对学习模式和题目，原子保存回复、题目、心情和可选的后台任务。提交成功后再发事件和安排工作。后台任务、记忆整理、语音播放各自执行，不占用交互锁。

`llm.rs` 复用 HTTP 客户端，限制连接、总请求时间和响应体大小。容许 Markdown 代码围栏及纯文字回复，工具实参必须是对象。不要在错误消息中包含服务端原始正文或完整请求。`usage.rs` 分开记录普通请求、后台任务和观察者等消耗。

### 独立后台任务

`agent::identify` 根据当前输入和会话决定是否需要专门的后台任务。查询状态、明确的学习管理操作或交办复杂任务时，应用可直接在本地响应，跳过主模型。普通分析任务用同会话历史起草成稿并复核，不拥有工具。学习任务只接收学习材料。联网和 MCP 委派仍需本次明确的外部请求。

任务表保存会话、类型、状态、任务摘要和时间。最多 8 个未结束任务，两个并发执行位置，排队和执行合计最长 300 秒。取消先改数据库状态，再通知异步工作退出。提交时检查任务仍在运行，后台整理失败会回滚本批变更。切换会话后保留原会话中的结果，自动整理只更新任务记录。重启会结束中断任务，不自动重复执行。

## 4. 心情、主动陪伴和通知

`mood.rs` 按会话保存愉悦程度、精力、亲近感和安静截止时间。三个值的半衰期分别为 2、1、6 小时。读取时计算自然回落，收到真实回复时更新。不根据用户沉默扣分。单条气泡优先显示当前回复的表情，空闲时使用持续心情。

`companion.rs` 先检查用户意愿、安静时段、未回复次数和最近互动，再从可用来源选题。拒绝重复来源、相近措辞和曾被明确拒绝的话题。模型可选择沉默。写入前再次检查条件，只有实际投递才记入当日次数。计划任务没有读取应用列表或当前播放的权限。`system_monitor.rs` 只处理本轮明确请求和设置页预览。

`scheduler.rs` 分开调度到期提醒与低优先级任务。`reminder_store.rs` 原子认领到期实例。生成文案不占数据库锁，用户开口、主会话繁忙、请求超时或模型不可用时直接投递本地标题。写入时按认领状态复核，防止取消后仍发消息。消息、投递状态及下一次触发一同提交。`schedule_store.rs` 处理主动消息与复习的本地日期、间隔和上限。

## 5. 文档、学习和外部工具

- `schema.sql` 定义基础表。`schema.rs` 在同一事务中补齐兼容列、回填快照、建立索引并迁移旧文档。数据库使用 WAL，升级前退出所有实例并备份整个 `data/`。旧名数据库先完成检查点，再尝试改名。新库已存在时不会覆盖。
- `memory_store.rs` 维护五篇可编辑文档和修订号，`memory.rs` 做字面选段与受限查阅，`observer.rs` 在后台整理发言。详见[文档记忆设计](local-memory-design.md)。
- `study.rs` 在数据库锁外解析工作簿，校验题型、目标词和三个选项。`study_store.rs` 按单词与假名合并统计，题目保留作答时所依据的词义快照。`study_commands.rs` 先在本机判题，后生成反馈并决定是否继续。连续模式与间隔模式共享挂起题检查。
- `learning_intent.rs` 处理直接管理和自评，`learning_store.rs` 管理内置词、修订和撤销。`learning_agent.rs` 生成受限提案，`learning_guide.rs` 隔离短期建议与长期偏好，`learning_plan.rs` 将偏好、建议和作答转成候选顺序。见[日语学习设计](JAPANESE_LEARNING.md)。
- `mcp_config.rs` 校验服务，`mcp_commands.rs` 管理设置，`mcp.rs` 管理连接和可用工具。`agent.rs` 执行后台任务，`search.rs` 封装联网提供方。详见 [MCP 接入](MCP_DESIGN.md)。
- `hook_server.rs` 接收回环 HTTP 信号，`tool_hook.rs` 限流和生成通知，`tool_hook_config.rs` 按明确操作修改外部工具的配置。详见[编程联动](TOOL_HOOK_DESIGN.md)。

### 本地插件

- `local_action_commands.rs` 检查 Tauri 注入的窗口及其本机来源。设置页读取完整快照，快捷菜单和魔法书面板只能拿到 ID、名称、图标、运行标记。桌宠窗口不能直接启动程序。全局事件只发变更信号，气泡文本由桌宠单独领取。命令不注册到模型工具、MCP、学习任务或通知端口。
- `MagicBook.svelte` 把静态点击框注册到原生命中测试中，仅在内部做开合动画。`action_book.rs` 按需创建透明窗口，根据工作区、显示器缩放与实际内容高度定位。只有手动拖动才更新 `data/action-book-position.json`，复位清除坐标。延迟隐藏时核对开合序号，避免快速重开后误关面板。
- `ActionIconPicker.svelte` 与 `actionIcons.ts` 将用户选择的本地图像重编码为缩略图。`local_action_store.rs` 在固定尺寸和解码内存上限内复核 PNG，拒收任意 URL。缺省图标兼容旧登记。
- `local_action_store.rs` 在同目录同步写入临时文件后原子替换。加载时不探测登记目标。保存使用修订号，核对信任时沿用用户查看的版本。遇到损坏、未知版本、重复 ID 或磁盘内容变化时拒绝覆盖。
- `local_actions.rs` 在同一临界区检查总开关、动作信任、互斥和两项并发限制。每次执行生成 `runId`，只允许当前编号更新进度、取消和进入终态。`local_action_process.rs` 隐藏控制台，单独的工作线程使用 `PeekNamedPipe` 查询两路管道的可读量，交替排空，不等待继承句柄的辅助进程退出。`local_action_protocol.rs` 实现[输出协议](LOCAL_SCRIPT_PLUGINS.md)。
- `LocalActions.svelte` 和 `LocalActionForm.svelte` 独立管理登记与确认，切换分类保留草稿。`Menu.svelte` 和 `ActionBook.svelte` 只按 ID 请求启动。`bubbles.ts` 按运行编号合并进度，用户关闭后只再展示终态。浏览器预览只在当前页面模拟登记，不运行程序。

## 6. 音频与 Windows

`audio.rs` 负责麦克风、声道合并、采样率转换和本地语音活动检测。`global_input.rs` 处理按住说话，`voice_commands.rs` 统一手动开关和按键状态。`asr.rs` 以 16 kHz 单声道 PCM 分片发送至讯飞，同时接收识别结果。错误、超时和中断不能把半段转写当成完整输入。

`voice_output.rs` 在已保存回复之后异步朗读。仅朗读已有的日文，`voice_reference.rs` 根据清单同时选定录音和日文转写。新语音打断旧的合成和播放。`gpt_sovits.rs` 管理本地服务和模型资源，只终止自己启动的子进程。没有扩展或设备时保留文字。详见[语音架构和扩展规划](PRODUCT_AND_VOICE_ARCHITECTURE.md)。

`voice_manager.rs` 统一管理启动许可、显存保护、全屏暂停和空闲唤醒。`voice_vram.rs` 仅在启用语音和显存保护时读取本机整卡余量。普通测试用模拟时钟、虚拟读数和两个独立的测试进程，不会主动耗尽显存。在装有 NVIDIA 驱动的开发机上可运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib voice_vram::tests::local_driver_samples -- --ignored --nocapture` 确认连续采样。性能数据和候选引擎比较见[语音调研](TTS_RESEARCH.md)。

`native_hit_test.rs`、`pet_interaction.rs`、`fullscreen_watch.rs` 分别处理点击穿透、桌宠交互和全屏策略。前端传逻辑尺寸，物理坐标按显示器缩放换算。托盘退出时需释放采集、播放和应用启动的本地服务。

### 站立、施法、坐下、起身和任务栏探头

切换规则集中在 [posture.json](../src/assets/pet/posture.json)。Rust 和前端读取同一份配置，随应用编译，不写用户数据库，设置页没有切换选项。

| 当前状态 | 触发条件 | 结果 |
| --- | --- | --- |
| 站立空闲 | 连续空闲 6～12 分钟且距坐下还有足够时间 | 施法一次，恢复普通呼吸，不改变原定坐下时间 |
| 施法或等待施法 | 打开输入、展示气泡、交谈、拖动、隐藏页面或开启减少动态效果 | 立即取消，恢复空闲后重新计时 |
| 站立 | 站稳后随机等 20～40 分钟，或从站姿拖到任务栏上沿松手 | 播放坐下，坐稳后独立眨眼 |
| 坐姿 | 坐稳后随机等 15～30 分钟 | 安全贴栏时等概率起身或躲藏，其他位置自然起身 |
| 趴在栏沿 | 左键单击桌宠、收到回复或开始朗读 | 手扶栏沿，连续抬头。单击时安静注视，只有回话才播放口型 |
| 探头 | 已抬稳且没有回话 | 随机停留 20～40 秒后缩回。单击重新计时，回话期间暂停计时，说完重新抽取时长 |
| 坐姿、躲藏及任意过渡 | 用户实际移动角色 | 立即取消当前动作，直接显示站姿。这次松手即使还在栏边也不再坐下 |

- [petPosture.ts](../src/lib/petPosture.ts) 在每次站稳、坐稳时重新抽取一次时长。拖动期间暂停计时。过渡、图集解码和任务栏检查共用取消信号，过期结果不能覆盖新姿势。普通点击、双击和气泡撑高窗口不算移动。
- [petClip.ts](../src/lib/petClip.ts) 按各自的锚点将三套素材对齐到 484 × 581 的画布，落点固定在 (242, 572)。坐下和正向起身各保留 121 帧，使用独立的三页透明 WebP 和微秒时间戳。坐下按 1.15 倍速播放，起身按原速播放。按需预读下一页，换页或取消时释放旧位图。制作视频和逐帧 PNG 留在 `artifacts/`。
- [petIdle.ts](../src/lib/petIdle.ts) 在同一画布上切换呼吸、坐姿眨眼、过渡和探头。减少动态效果时显示目标静止帧。回到站立时使用最新心情，动作加载失败也恢复站立。
- [petPeek.ts](../src/lib/petPeek.ts) 仅初次进入时下沉并播放 `enter`。低位 `idle`、抬头后静止的 `watch` 每隔 2.6～6.2 秒随机眨眼。`raise` 和 `lower` 共用十张图，按不同节奏正反播放，切换时双眼保持在栏沿以上。`talk` 仅控制回话口型。纯文字回话按字数持续 2.4～12 秒，朗读开始后改用 `pet-playback` 的实际播放状态。旧消息的停止事件不会打断新消息。
- 原生窗口在左键按下时检查角色像素，松开后复查实际位移。保持原位时发送 `pet-tapped`，避免 WebView 拖动区吞掉单击。刷新头型、眨眼和切换窗口可见性均不会延长停留。计时范围见 `peek.raisedSeconds`，拖动立即取消。

#### 站立施法

[petSpell.ts](../src/lib/petSpell.ts) 使用独立画幅，沿用原立绘的脚底中心和显示比例。[scene.json](../src/assets/pet/spell/scene.json) 记录画幅、时间和杖身经过帽檐的遮挡区。人物保留 193 个原片时间戳，24 帧每秒。帽子、无帽和猫耳只占用一套人物图集。挡在帽檐前面的杖身从同一帧按路径复画，避免法杖穿过帽子。人物帧没有烘焙云或光效。

云体分为 72 帧聚拢和 72 帧循环翻卷。动作开始 675 毫秒后聚拢，4450 毫秒时成形，5500 毫秒时沿水平方向每秒向右移动 174 个逻辑像素。[cloudMotion.ts](../src/lib/cloudMotion.ts) 根据动作时间计算位置。飞行时在两个人物时间戳之间再更新一次云层，云越过画布右边界时自然裁切。最终合成的透明像素与人物共用原生命中测试。

[petAtlas.ts](../src/lib/petAtlas.ts) 负责单页解码、预读和资源释放。施法用 22 张较小的人物页和一张云页，当前人物页、下一页和云页的未压缩 RGBA 合计约 51 MiB。只有真正播放才读取素材，结束、读图失败或取消都会回收位图。缩放大于 100% 时，原生窗口可从底部中心扩展到 480 个逻辑像素宽，多出的透明部分可穿透。

#### 上下双屏与透明穿透

窗口以底部中心的物理坐标保存位置。启动时按锚点上方一个物理像素选取目标显示器，先用两屏缩放比例换算无边框窗口的大小，再反推左上角。隐藏窗口验收在任务栏吸附前先检查底部中心，防止后续对齐把跨屏启动时的偏差遮掉。

1. [pet_interaction.rs](../src-tauri/src/pet_interaction.rs) 在真实拖动后等待 50 毫秒，按脚底中心上方一个物理像素选显示器，用该屏工作区底边计算吸附。允许脚底在栏顶上方 32 或下方 40 个逻辑像素内松手。只在松手时对齐窗口。
2. 坐姿计时结束抽中躲藏时检查一次，首张图集解码后再次检查。脚底与栏顶误差最多一个物理像素，窗口底边须在本屏内，栏底保留区要能容纳至少 8 个逻辑像素。底部空间不足、侧边栏、位置不符或无法确认时，禁止下沉。探头期间在眨眼和抬头切换前复查位置。
3. 下沉用 620 毫秒把当前坐姿向下绘制，逐帧裁掉栏顶以下的行，最后完全透明。随后在原地播放已裁切的探头素材。整个下沉与探头过程不下移窗口，探头指尖最多越过栏顶 9 个原画像素，角色放大到 150% 时约 5.23 个逻辑像素。栏顶由始终保留布局的站姿底边提供，不随可见像素变化。
4. [petLayout.ts](../src/lib/petLayout.ts) 将当前画布透明度大于 16 的逐行区间交给 [native_hit_test.rs](../src-tauri/src/native_hit_test.rs)。坐姿眼睑只改变脸部内部，眨眼可复用外轮廓。下沉全透明时角色没有可点击区域，气泡、输入框和魔法书仍独立命中。
5. [Pet.svelte](../src/views/Pet.svelte) 根据探头图集裁剪范围和任务栏锚点计算可见高度。探头说话时气泡靠近帽尖，魔法书跟随帽尖移到旁边，输入框打开时气泡再向上避让。画布上方的空白部分在浏览器内也要裁掉，防止透明按钮挡住答题选项。

头型独立于服装和动作。右键菜单与设置中的选择经 `set_pet_head` 持久化并立即同步。默认帽子沿用原图，现有无帽和猫耳共用一套底片。新无帽动作使用 `--hatless` 一次导出图集和轨迹。坐标、裁剪与验收详见[头型和动作](PET_HEADS.md)。

资源制作见 [透明帧工具](../scripts/frames/README.md)，跨动作换装的复用边界与体积测量见 [换装方案](OUTFIT_DESIGN.md)。前端测试覆盖计时、取消、资源对齐和朗读打断。桌面冒烟用隐藏窗口、真实屏幕工作区与 IPC 检查锚点、穿透和上下屏边界，模拟计时、拖动及朗读事件，不移动用户鼠标。

## 7. 验证与发布

在项目根目录执行以下命令。Node 环境和 Rust 依赖准备见 [README](../README.md)。

```powershell
pnpm check
pnpm test
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo check --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --features desktop-smoke --lib --release desktop_smoke -- --nocapture
pnpm tauri build --bundles nsis --ci
```

原生窗口测试要求先生成最新的 `dist/`。它使用真实的 Tauri 命令、前端资源和隐藏 WebView2 窗口，配置来自模拟服务和临时库，不加载正常启动时的全局钩子、托盘、外部服务或用户配置。`desktop-smoke` 仅用于验收。

本地动作的常规测试用系统自带的 Windows PowerShell、临时文件和测试程序自身。完整的解释器验收还使用本机已安装的 Python 和 Node.js。在确认这些解释器是要测试的程序后，可执行以下命令。环境变量只保留在当前 PowerShell 会话，不用于产品运行。

```powershell
$env:ROXY_TEST_PYTHON = (Get-Command python.exe).Source
$env:ROXY_TEST_NODE = (Get-Command node.exe).Source
$env:ROXY_TEST_NO_INHERIT = 'test-only-value'
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib local_action -- --include-ignored
```

该命令仅包含 `local_action` 测试。不要对整个仓库直接放开忽略的测试。隐藏窗口验收在临时目录内登记无业务逻辑的脚本，检查越权拒绝、魔法书按需创建与开合、原生移动与复位、图标缩放、魔法书和右键菜单启动、进度、纯文本气泡、试运行取消、移除和聊天隔离。开发者不需要提供私人插件、凭据或账号。

Vitest 只发现 `src` 中的项目测试，避免误扫可选语音包的第三方文件。Rust 测试主要用内存库、临时库和模拟 HTTP。忽略的外部服务或设备测试需要单独准备环境。`pnpm tauri build` 可生成 NSIS 安装包。检查安装、跨屏点击、全屏、托盘退出、麦克风、联网及扩展包时使用独立测试目录。重构前后的行为差异及实机检查见[重构说明](REFACTOR.md)。
