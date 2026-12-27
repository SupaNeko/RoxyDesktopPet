# 编程工具完成提醒

“设置 → 编程联动”用于接收本机编程工具发来的任务结束或出错信号。默认关闭。用户可以分工具写入、检测、移除通知配置，选择固定文案或 AI 生成的简短通知。通知只产生桌宠消息和可选朗读，不执行来源消息中的动作。

## 适配的工具

| 工具 | 联动位置 | 来源事件 |
| --- | --- | --- |
| OpenCode | `~/.config/opencode/plugins/roxydesktoppet-task-done.js` | `session.status` 进入 idle 或 `session.error` |
| Codex | `~/.codex/hooks.json` 与 `hooks/roxydesktoppet-stop.ps1` | `Stop` |
| Kimi | `~/.kimi/config.toml` 和辅助脚本，兼容仅存在的 `~/.kimi-code` | `Stop` |

`tool_hook_config.rs` 的 `TOOLS` 定义可选项。脚本在用户明确选择安装时写入。写入配置先备份已有内容，再在同一目录用临时文件替换。端口变更仅同步已有且带标记的脚本。删除操作核对标记，Codex 逐条比对完整命令并保留同组的其他处理器，Kimi 按开始和结束标记清理块。遇到冲突、标记不完整或文件已被其他工具替换时先保留原内容。

## 本机协议

`hook_server.rs` 只绑定 `127.0.0.1`，默认端口 `34125`。`GET /health` 用于就绪检查，`POST /hook/{tool}` 接收 JSON，路径仅允许 `opencode`、`codex` 或 `kimi`。请求体为 UTF-8 JSON，需提供 `Content-Type: application/json` 和单个正数 `Content-Length`。不支持 Origin 或 Transfer-Encoding。头部上限 16 KiB，正文上限 64 KiB。最多同时处理 16 个连接，每个最多 5 秒。

```json
{
  "tool": "opencode",
  "event": "session.idle",
  "session_id": "example",
  "project": "demo"
}
```

`tool` 与路径必须一致，`event` 必填。`session_id`、`project`、`cwd`、毫秒时间戳 `timestamp` 和 `last_assistant_message` 为可选字段。HTTP 成功仅说明请求已交给处理器。后续仍需验证内容、开关和额度。端口不含控制操作，也没有身份认证。本机其他进程可发送信号，未使用时请保持关闭。

## 投递过程

1. `tool_hook.rs` 只取项目名，按工具与会话合并短时间内重复的事件。没有会话标识时使用项目名。最多保留 64 组等待中的请求。
2. 每组默认至少间隔 10 分钟，防抖默认 0 秒。默认每天最多 20 条，设置为 0 可取消每日上限。跨重启的每日次数从当日已落库的 `tool_hook` 消息计算。
3. 固定模式按工具选择文案。支持 `{tool}`、`{project}`、`{event}`、`{time}`，留空沿用各工具默认值。错误事件有独立文案。
4. AI 模式仅使用有限的事件信息。允许附带最后一条回复时，最多提供 300 个字符并先筛除明显含凭据的内容。未配置模型、主会话繁忙、用户开始说话或等待超过 6 秒时使用固定文案。
5. 发送前再次核对启用状态、端口和额度，先写入消息表再推送气泡。编程通知朗读还受全局语音输出开关限制。

## 排错与回归

- 检查服务开关、端口、脚本安装状态以及工具是否需要重新加载配置。成功写入脚本不代表编程工具已加载新配置。
- 同一个会话的连续 idle 事件不一定产生多条通知。排错时先查看最短间隔、每日限额和防抖。
- 使用 `cargo test --manifest-path src-tauri/Cargo.toml hook` 验证本机协议、重复事件和配置清理。回归只使用本机测试端口和临时文件。

## 早期调研记录

以下是初期调研时的接口笔记，供适配器维护者追溯。可用工具以本文第一节及代码中的 `TOOLS` 为准。

| 工具 | 事件/机制 | 配置位置 | 是否支持 HTTP | 完成事件 |
| --- | --- | --- | --- | --- |
| **Claude Code** | hooks：`Stop`（每轮完成）、`SessionEnd`（会话结束）、`Notification(agent_completed)` | `~/.claude/settings.json` 的 `hooks` 段 | **原生 `type:"http"`** | `Stop` / `SessionEnd` / `Notification` |
| **Codex CLI** | hooks（仅 `command` 型）+ `notify`（`agent-turn-complete`） | `~/.codex/hooks.json`、`~/.codex/config.toml` | 无（需脚本 curl） | `SessionEnd` / `Stop` / `notify` |
| **opencode** | 插件（plugin）系统，进程内订阅事件 | `~/.config/opencode/plugins/*.js` 自动加载，**不改 opencode.json** | 无内置 HTTP；插件内 `fetch` | `session.status(idle)` / `session.error` |
| **Aider** | `--notifications-command` | `~/.aider.conf.yml` | 无（命令内 curl） | 通知命令 |
| **Cursor** | 仅云端 Agent webhook（`statusChange`），不投递本机 | 云端 API | 云端 | 本地无法接入 |


### 2.1 关键语义核实（opencode，源码 commit `3a31c4e`）

- **`session.status`（type=`idle`）就是"任务链执行完、等待用户输入"**：`Runner` 每次 run 结束回到 Idle 态并回调 `onIdle`（`packages/opencode/src/session/run-state.ts:60`），`runLoop` 覆盖"一条用户消息的完整链条"（多轮 LLM step、工具调用、compaction、自动续跑都在一个 work 内，全程 `busy`，最后统一回到 idle）。一次用户输入 → 一次 idle。
- **没有独立的"会话结束"事件**。会话长期存在，唯一生命周期事件是 `session.deleted`。子代理是独立 session，各自进入 idle。
- **`session.idle` 已标记 `deprecated`**（`session-status-event.ts:43`），官方推荐 `session.status`（载荷含 `status.type`）。
- 插件 `event` 回调收到的对象为 `{ id, type, properties }`：`session.status` 的 `properties = { sessionID, status }`；`session.error` 的 `properties = { sessionID?, error }`。载荷没有 turn 计数/token/时间戳，插件侧自行补 `Date.now()`；需要更丰富信息时调用 `client.session.get(sessionID)`。
- `project` 对象字段为 `id` / `worktree` / `name` 等，**没有 `directory`**；`directory` 是插件入参的独立字段。
