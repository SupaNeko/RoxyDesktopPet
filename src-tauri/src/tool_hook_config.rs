use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::db::AppSettings;

const OPENCODE_PLUGIN_FILE: &str = "roxydesktoppet-task-done.js";
const OPENCODE_MARKER: &str = "// roxydesktoppet-hook";
const CODEX_SCRIPT_FILE: &str = "roxydesktoppet-stop.ps1";
const CODEX_SCRIPT_MARKER: &str = "# roxydesktoppet-hook";
const CODEX_HOOKS_JSON: &str = "hooks.json";
const KIMI_SCRIPT_FILE: &str = "roxydesktoppet-stop.ps1";
const KIMI_SCRIPT_MARKER: &str = "# roxydesktoppet-hook";
const KIMI_HOOK_BEGIN: &str = "# >>> roxydesktoppet hook >>>";
const KIMI_HOOK_END: &str = "# <<< roxydesktoppet hook <<<";

#[derive(Debug, Clone, Serialize)]
pub struct ToolHookStatus {
    pub status: String,
    pub detail: String,
}

impl ToolHookStatus {
    fn not_configured() -> Self {
        Self {
            status: "not_configured".into(),
            detail: "未配置".into(),
        }
    }
    fn configured() -> Self {
        Self {
            status: "configured".into(),
            detail: "已配置".into(),
        }
    }
    fn needs_update() -> Self {
        Self {
            status: "needs_update".into(),
            detail: "配置已写入，但端口或校验信息已变更，需重新配置".into(),
        }
    }
    fn error(detail: impl Into<String>) -> Self {
        Self {
            status: "error".into(),
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolHookItemInfo {
    pub id: String,
    pub label: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolHookToolInfo {
    pub id: String,
    pub name: String,
    /// 该工具固定提示的默认中文文本（用户未配置时使用）。
    pub default_fixed_text: String,
    /// 该工具固定提示的默认日文语音文本（用户未配置时使用）。
    pub default_fixed_voice_text: String,
    pub items: Vec<ToolHookItemInfo>,
}

/// 一个编程工具的接入定义。新增工具 = 实现 detect/write/remove 三个函数，
/// 然后在 TOOLS 注册表中加一行，接收端与管线零改动。
pub struct ToolSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub default_fixed_text: &'static str,
    pub default_fixed_voice_text: &'static str,
    pub detect: fn(&AppSettings) -> ToolHookStatus,
    pub write: fn(&AppSettings) -> Result<ToolHookStatus, String>,
    pub remove: fn() -> Result<ToolHookStatus, String>,
}

pub const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        id: "opencode",
        name: "OpenCode",
        default_fixed_text: "OpenCode 已完成。",
        default_fixed_voice_text: "OpenCode のタスクが完了しました。",
        detect: opencode_detect,
        write: opencode_write,
        remove: opencode_remove,
    },
    ToolSpec {
        id: "codex",
        name: "Codex",
        default_fixed_text: "Codex 已完成。",
        default_fixed_voice_text: "Codex のタスクが完了しました。",
        detect: codex_detect,
        write: codex_write,
        remove: codex_remove,
    },
    ToolSpec {
        id: "kimi",
        name: "Kimi",
        default_fixed_text: "Kimi 已完成。",
        default_fixed_voice_text: "Kimi のタスクが完了しました。",
        detect: kimi_detect,
        write: kimi_write,
        remove: kimi_remove,
    },
];

pub fn find_tool(id: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.id == id)
}

pub fn list_supported(settings: &AppSettings) -> Vec<ToolHookToolInfo> {
    TOOLS
        .iter()
        .map(|tool| ToolHookToolInfo {
            id: tool.id.into(),
            name: tool.name.into(),
            default_fixed_text: tool.default_fixed_text.into(),
            default_fixed_voice_text: tool.default_fixed_voice_text.into(),
            items: vec![item_info(
                "task_done",
                "任务完成提示",
                (tool.detect)(settings),
            )],
        })
        .collect()
}

fn item_info(id: &str, label: &str, status: ToolHookStatus) -> ToolHookItemInfo {
    ToolHookItemInfo {
        id: id.into(),
        label: label.into(),
        status: status.status,
        detail: status.detail,
    }
}

/// 监听端口变化时只同步已安装的自有脚本，避免重写用户其他工具的配置文件。
pub fn refresh_scripts(settings: &AppSettings) {
    for tool in TOOLS {
        if (tool.detect)(settings).status != "needs_update" {
            continue;
        }
        let port = settings.tool_hook_port;
        let (path, marker, content) = match tool.id {
            "opencode" => (
                opencode_plugin_file(),
                OPENCODE_MARKER,
                opencode_plugin_content(port),
            ),
            "codex" => (
                codex_script_file(),
                CODEX_SCRIPT_MARKER,
                codex_script_content(port),
            ),
            "kimi" => (
                kimi_script_file(),
                KIMI_SCRIPT_MARKER,
                kimi_script_content(port),
            ),
            _ => continue,
        };
        if !std::fs::read_to_string(&path).is_ok_and(|text| text.starts_with(marker)) {
            continue;
        }
        if let Err(error) = write_file_atomic(&path, &content) {
            log_warn!("同步 {} 提醒脚本端口失败：{error}", tool.id);
        }
    }
}

pub fn write(tool: &str, item: &str, settings: &AppSettings) -> Result<ToolHookStatus, String> {
    if item != "task_done" {
        return Err("不支持的配置项".into());
    }
    match find_tool(tool) {
        Some(spec) => (spec.write)(settings),
        None => Err("不支持的软件".into()),
    }
}

pub fn remove(tool: &str, item: &str, _settings: &AppSettings) -> Result<ToolHookStatus, String> {
    if item != "task_done" {
        return Err("不支持的配置项".into());
    }
    match find_tool(tool) {
        Some(spec) => (spec.remove)(),
        None => Err("不支持的软件".into()),
    }
}

// ---------- 通用路径 / 备份工具 ----------

fn home_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(PathBuf::from))
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn timestamp() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("无法创建临时文件：{e}"))?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    // 在同一目录直接替换。写入或替换失败时原文件仍然完整。
    if let Err(error) = result.and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("保存配置失败：{error}"));
    }
    Ok(())
}

fn ensure_owned(path: &Path, marker: &str) -> Result<(), String> {
    if path.exists() && !std::fs::read_to_string(path).is_ok_and(|s| s.starts_with(marker)) {
        return Err("现有脚本不是桌宠生成的文件，已保留原内容".into());
    }
    Ok(())
}

fn uninstall_script(path: &Path, marker: &str) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    ensure_owned(path, marker)?;
    if let Some(backup) = latest_backup(path) {
        std::fs::rename(backup, path).map_err(|e| format!("恢复原脚本失败：{e}"))
    } else {
        std::fs::remove_file(path).map_err(|e| format!("移除提醒脚本失败：{e}"))
    }
}

fn backup_existing(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let backup = PathBuf::from(format!(
        "{}.roxydesktoppet.bak-{}",
        path.display(),
        timestamp()
    ));
    std::fs::copy(path, &backup).map_err(|e| format!("备份失败：{e}"))?;
    Ok(Some(backup))
}

fn latest_backup(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let name = path.file_name()?.to_string_lossy().to_string();
    let prefix = format!("{name}.roxydesktoppet.bak-");
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    candidates.sort();
    candidates.pop()
}

// ---------- opencode ----------

fn opencode_plugin_file() -> PathBuf {
    let xdg_dir = home_dir().join(".config").join("opencode").join("plugins");
    if let Ok(appdata) = std::env::var("APPDATA") {
        let alt_dir = PathBuf::from(&appdata).join("opencode").join("plugins");
        if alt_dir.exists() && !xdg_dir.exists() {
            return alt_dir.join(OPENCODE_PLUGIN_FILE);
        }
    }
    xdg_dir.join(OPENCODE_PLUGIN_FILE)
}

fn opencode_plugin_content(port: u32) -> String {
    format!(
        r#"// roxydesktoppet-hook — written by RoxyDesktopPet
export const RoxyDesktopPetHook = async ({{ project, directory }}) => {{
  return {{
    event: async ({{ event }}) => {{
      const {{ type, properties }} = event;
      let kind = null;
      let sessionID = "";
      if (type === "session.status" && properties?.status?.type === "idle") {{
        kind = "session.idle";
        sessionID = properties.sessionID ?? "";
      }} else if (type === "session.error") {{
        kind = "session.error";
        sessionID = properties?.sessionID ?? "";
      }} else {{
        return;
      }}
      try {{
        await fetch("http://127.0.0.1:{port}/hook/opencode", {{
          method: "POST",
          headers: {{ "content-type": "application/json" }},
          body: JSON.stringify({{
            tool: "opencode",
            event: kind,
            session_id: sessionID,
            project: project?.id ?? "",
            cwd: directory ?? "",
            timestamp: Date.now(),
          }}),
        }});
      }} catch (e) {{}}
    }},
  }};
}};
"#
    )
}

fn opencode_detect(settings: &AppSettings) -> ToolHookStatus {
    let file = opencode_plugin_file();
    if !file.exists() {
        return ToolHookStatus::not_configured();
    }
    let Ok(content) = std::fs::read_to_string(&file) else {
        return ToolHookStatus::error("插件文件存在但无法读取");
    };
    if !content.starts_with(OPENCODE_MARKER) {
        return ToolHookStatus::error("插件文件存在但不是桌宠写入（文件已被其它程序占用）");
    }
    if !content.contains(&format!(
        "http://127.0.0.1:{}/hook/",
        settings.tool_hook_port
    )) || content.contains("x-roxydesktoppet-token")
    {
        return ToolHookStatus::needs_update();
    }
    ToolHookStatus::configured()
}

fn opencode_write(settings: &AppSettings) -> Result<ToolHookStatus, String> {
    let file = opencode_plugin_file();
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建插件目录失败：{e}"))?;
    }
    if file.exists() {
        let content = std::fs::read_to_string(&file).unwrap_or_default();
        if !content.starts_with(OPENCODE_MARKER) {
            backup_existing(&file)?;
        }
    }
    let content = opencode_plugin_content(settings.tool_hook_port);
    write_file_atomic(&file, &content)?;
    let written = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    if !written.contains(OPENCODE_MARKER) {
        return Err("写入校验失败".into());
    }
    Ok(ToolHookStatus::configured())
}

fn opencode_remove() -> Result<ToolHookStatus, String> {
    let file = opencode_plugin_file();
    if !file.exists() {
        return Ok(ToolHookStatus::not_configured());
    }
    uninstall_script(&file, OPENCODE_MARKER)?;
    Ok(ToolHookStatus::not_configured())
}

// ---------- codex ----------

fn codex_dir() -> PathBuf {
    home_dir().join(".codex")
}

fn codex_script_file() -> PathBuf {
    codex_dir().join("hooks").join(CODEX_SCRIPT_FILE)
}

fn codex_hooks_json() -> PathBuf {
    codex_dir().join(CODEX_HOOKS_JSON)
}

fn codex_script_content(port: u32) -> String {
    format!(
        "# roxydesktoppet-hook — written by RoxyDesktopPet\ntry {{\n  $raw = [Console]::In.ReadToEnd()\n  $ev = $raw | ConvertFrom-Json\n  $project = \"\"\n  if ($ev.cwd) {{ $project = Split-Path $ev.cwd -Leaf }}\n  $body = @{{\n    tool = \"codex\"\n    event = \"turn_done\"\n    session_id = $ev.session_id\n    project = $project\n    cwd = $ev.cwd\n    timestamp = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()\n  }} | ConvertTo-Json -Compress\n  Invoke-WebRequest -Uri \"http://127.0.0.1:{port}/hook/codex\" -Method POST -ContentType \"application/json\" -Body $body -UseBasicParsing | Out-Null\n}} catch {{\n  exit 0\n}}\nexit 0\n"
    )
}

fn codex_command(script: &Path) -> String {
    format!(
        "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        script.display()
    )
}

fn is_own_handler(handler: &serde_json::Value, expected: &str) -> bool {
    // 同名脚本可能存在于别的目录。必须逐个比对完整命令，不能只按文件名后缀清理。
    let mut matched = false;
    for key in ["command", "commandWindows"] {
        if let Some(value) = handler.get(key) {
            if !value
                .as_str()
                .is_some_and(|cmd| cmd.trim().eq_ignore_ascii_case(expected))
            {
                return false;
            }
            matched = true;
        }
    }
    matched
}

fn group_contains_script(group: &serde_json::Value, expected: &str) -> bool {
    group
        .get("hooks")
        .and_then(|v| v.as_array())
        .is_some_and(|handlers| handlers.iter().any(|h| is_own_handler(h, expected)))
}

/// 同一分组里可能还有用户自己的命令，只移除本应用写入的条目。
fn remove_own_handlers(groups: &mut Vec<serde_json::Value>, expected: &str) -> bool {
    let mut changed = false;
    groups.retain_mut(|group| {
        let Some(handlers) = group.get_mut("hooks").and_then(|v| v.as_array_mut()) else {
            return true;
        };
        let before = handlers.len();
        handlers.retain(|h| !is_own_handler(h, expected));
        changed |= before != handlers.len();
        before == 0 || !handlers.is_empty()
    });
    changed
}

fn read_hooks_json(path: &Path) -> Result<serde_json::Value, String> {
    if !path.exists() {
        return Ok(serde_json::json!({}));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("读取 hooks.json 失败：{e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("hooks.json 不是合法 JSON：{e}"))
}

fn codex_upsert_hooks(script: &Path, timeout: u32) -> Result<(), String> {
    let hooks_path = codex_hooks_json();
    let mut root = read_hooks_json(&hooks_path)?;
    let root_obj = root.as_object_mut().ok_or("hooks.json 顶层必须是对象")?;
    let hooks_obj = root_obj
        .entry("hooks")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("hooks.json 的 hooks 必须是对象")?;
    let stop_arr = hooks_obj
        .entry("Stop")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or("hooks.json 的 Stop 必须是数组")?;
    let command = codex_command(script);
    remove_own_handlers(stop_arr, &command);
    stop_arr.push(serde_json::json!({
        "hooks": [
            { "type": "command", "command": command, "commandWindows": command, "timeout": timeout }
        ]
    }));
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    write_file_atomic(&hooks_path, &format!("{text}\n"))
}

fn codex_remove_hooks() -> Result<(), String> {
    let hooks_path = codex_hooks_json();
    if !hooks_path.exists() {
        return Ok(());
    }
    let mut root = read_hooks_json(&hooks_path)?;
    if !root.pointer("/hooks/Stop").is_some_and(|v| v.is_array()) {
        return Ok(());
    }
    let mut emptied = false;
    if let Some(hooks_obj) = root.get_mut("hooks").and_then(|v| v.as_object_mut()) {
        if let Some(stop_arr) = hooks_obj.get_mut("Stop").and_then(|v| v.as_array_mut()) {
            if !remove_own_handlers(stop_arr, &codex_command(&codex_script_file())) {
                return Ok(());
            }
            if stop_arr.is_empty() {
                hooks_obj.remove("Stop");
            }
        }
        if hooks_obj.is_empty() {
            root.as_object_mut().map(|o| o.remove("hooks"));
            emptied = true;
        }
    }
    let sentinel = PathBuf::from(format!(
        "{}.roxydesktoppet-original-missing",
        hooks_path.display()
    ));
    if emptied && root.as_object().is_some_and(|o| o.is_empty()) && sentinel.exists() {
        std::fs::remove_file(&hooks_path).map_err(|e| format!("删除 hooks.json 失败：{e}"))?;
        let _ = std::fs::remove_file(&sentinel);
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    write_file_atomic(&hooks_path, &format!("{text}\n"))
}

fn codex_detect(settings: &AppSettings) -> ToolHookStatus {
    let script = codex_script_file();
    let hooks_path = codex_hooks_json();
    let command = codex_command(&script);
    let entry_present = match read_hooks_json(&hooks_path) {
        Ok(root) => root
            .get("hooks")
            .and_then(|v| v.get("Stop"))
            .and_then(|v| v.as_array())
            .is_some_and(|groups| {
                groups
                    .iter()
                    .any(|group| group_contains_script(group, &command))
            }),
        Err(_) => false,
    };
    if !entry_present {
        return ToolHookStatus::not_configured();
    }
    if !script.exists() {
        return ToolHookStatus::error("hooks.json 已配置，但通知脚本缺失");
    }
    let Ok(content) = std::fs::read_to_string(&script) else {
        return ToolHookStatus::error("通知脚本无法读取");
    };
    if !content.starts_with(CODEX_SCRIPT_MARKER) {
        return ToolHookStatus::error("通知脚本不是桌宠写入（文件已被其它程序占用）");
    }
    if !content.contains(&format!(
        "http://127.0.0.1:{}/hook/",
        settings.tool_hook_port
    )) || content.contains("x-roxydesktoppet-token")
    {
        return ToolHookStatus::needs_update();
    }
    ToolHookStatus::configured()
}

fn codex_write(settings: &AppSettings) -> Result<ToolHookStatus, String> {
    let script = codex_script_file();
    if let Some(parent) = script.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建脚本目录失败：{e}"))?;
    }
    if script.exists() {
        let content = std::fs::read_to_string(&script).unwrap_or_default();
        if !content.starts_with(CODEX_SCRIPT_MARKER) {
            backup_existing(&script)?;
        }
    }
    let content = codex_script_content(settings.tool_hook_port);
    write_file_atomic(&script, &content)?;

    let hooks_path = codex_hooks_json();
    if !hooks_path.exists() {
        let sentinel = PathBuf::from(format!(
            "{}.roxydesktoppet-original-missing",
            hooks_path.display()
        ));
        std::fs::write(&sentinel, "").map_err(|e| format!("写入标记失败：{e}"))?;
    } else {
        backup_existing(&hooks_path)?;
    }
    codex_upsert_hooks(&script, 30)?;
    Ok(ToolHookStatus::configured())
}

fn codex_remove() -> Result<ToolHookStatus, String> {
    let script = codex_script_file();
    ensure_owned(&script, CODEX_SCRIPT_MARKER)?;
    codex_remove_hooks()?;
    uninstall_script(&script, CODEX_SCRIPT_MARKER)?;
    Ok(ToolHookStatus::not_configured())
}

// ---------- kimi ----------

fn kimi_dir() -> PathBuf {
    let code = home_dir().join(".kimi-code");
    let cli = home_dir().join(".kimi");
    if code.exists() && !cli.exists() {
        return code;
    }
    cli
}

fn kimi_script_file() -> PathBuf {
    kimi_dir().join("hooks").join(KIMI_SCRIPT_FILE)
}

fn kimi_config_toml() -> PathBuf {
    kimi_dir().join("config.toml")
}

fn kimi_script_content(port: u32) -> String {
    format!(
        "# roxydesktoppet-hook — written by RoxyDesktopPet\ntry {{\n  $raw = [Console]::In.ReadToEnd()\n  $ev = $raw | ConvertFrom-Json\n  $project = \"\"\n  if ($ev.cwd) {{ $project = Split-Path $ev.cwd -Leaf }}\n  $body = @{{\n    tool = \"kimi\"\n    event = \"turn_done\"\n    session_id = $ev.session_id\n    project = $project\n    cwd = $ev.cwd\n    timestamp = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()\n  }} | ConvertTo-Json -Compress\n  Invoke-WebRequest -Uri \"http://127.0.0.1:{port}/hook/kimi\" -Method POST -ContentType \"application/json\" -Body $body -UseBasicParsing | Out-Null\n}} catch {{\n  exit 0\n}}\nexit 0\n"
    )
}

fn kimi_command(script: &Path) -> String {
    format!(
        "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        script.display()
    )
}

fn kimi_hook_block(script: &Path) -> String {
    let command = kimi_command(script);
    format!(
        "{}\n[[hooks]]\nevent = \"Stop\"\ncommand = '{}'\ntimeout = 30\n{}\n",
        KIMI_HOOK_BEGIN, command, KIMI_HOOK_END
    )
}

fn strip_kimi_hook_block(content: &str) -> Result<String, String> {
    let mut result = String::new();
    let mut inside = false;
    for line in content.split_inclusive('\n') {
        match (inside, line.trim()) {
            (false, KIMI_HOOK_BEGIN) => inside = true,
            (true, KIMI_HOOK_END) => inside = false,
            (_, KIMI_HOOK_BEGIN | KIMI_HOOK_END) => {
                return Err("Kimi 联动标记异常，已保留原文件".into())
            }
            (false, _) => result.push_str(line),
            (true, _) => {}
        }
    }
    if inside {
        return Err("Kimi 联动标记不完整，已保留原文件".into());
    }
    Ok(result)
}

/// 删除 kimi-code 默认生成的顶层 `hooks = []` 空数组行。
/// 该行与 `[[hooks]]` 数组表冲突，必须先移除才能追加数组表。
fn strip_hooks_empty_line(content: &str) -> String {
    let mut result = String::new();
    let mut in_root = true;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_root = false;
        }
        if in_root
            && matches!(
                trimmed,
                "hooks = []" | "hooks = [ ]" | "hooks=[]" | "hooks=[ ]"
            )
        {
            continue;
        }
        result.push_str(line);
        result.push('\n');
    }
    result
}

fn has_hooks_key(content: &str) -> bool {
    content.lines().any(|line| {
        let trimmed = line.trim();
        trimmed == "[[hooks]]"
            || trimmed.starts_with("[hooks]")
            || trimmed.starts_with("hooks =")
            || trimmed.starts_with("hooks=")
    })
}

/// 检测是否存在与 `[[hooks]]` 数组表冲突的 hooks 定义：
/// 顶层 `[hooks]` 表、或 `hooks = [...]` 非空数组。`[[hooks]]` 数组表不算冲突。
fn has_conflicting_hooks(content: &str) -> bool {
    content.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed == "[[hooks]]" {
            return false;
        }
        trimmed.starts_with("[hooks]")
            || trimmed.starts_with("hooks =")
            || trimmed.starts_with("hooks=")
    })
}

fn kimi_detect(settings: &AppSettings) -> ToolHookStatus {
    let config = kimi_config_toml();
    let config_content = std::fs::read_to_string(&config).unwrap_or_default();
    if !config_content.contains(KIMI_HOOK_BEGIN) {
        return ToolHookStatus::not_configured();
    }
    let script = kimi_script_file();
    if !script.exists() {
        return ToolHookStatus::error("config.toml 已配置，但通知脚本缺失");
    }
    let Ok(content) = std::fs::read_to_string(&script) else {
        return ToolHookStatus::error("通知脚本无法读取");
    };
    if !content.starts_with(KIMI_SCRIPT_MARKER) {
        return ToolHookStatus::error("通知脚本不是桌宠写入（文件已被其它程序占用）");
    }
    if !content.contains(&format!(
        "http://127.0.0.1:{}/hook/",
        settings.tool_hook_port
    )) || content.contains("x-roxydesktoppet-token")
    {
        return ToolHookStatus::needs_update();
    }
    ToolHookStatus::configured()
}

fn kimi_write(settings: &AppSettings) -> Result<ToolHookStatus, String> {
    let script = kimi_script_file();
    if let Some(parent) = script.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建脚本目录失败：{e}"))?;
    }
    if script.exists() {
        let content = std::fs::read_to_string(&script).unwrap_or_default();
        if !content.starts_with(KIMI_SCRIPT_MARKER) {
            backup_existing(&script)?;
        }
    }
    let config = kimi_config_toml();
    if config.exists() {
        backup_existing(&config)?;
    }
    let existing = if config.exists() {
        std::fs::read_to_string(&config).map_err(|e| e.to_string())?
    } else {
        String::new()
    };
    let stripped = strip_kimi_hook_block(&existing)?;
    let stripped = strip_hooks_empty_line(&stripped);
    if has_conflicting_hooks(&stripped) {
        return Err(
            "config.toml 存在自定义 hooks 配置，请手动将桌宠 hook 合并到 [[hooks]] 数组".into(),
        );
    }
    write_file_atomic(&script, &kimi_script_content(settings.tool_hook_port))?;
    let new_content = format!("{stripped}{}", kimi_hook_block(&script));
    write_file_atomic(&config, &new_content)?;
    Ok(ToolHookStatus::configured())
}

fn kimi_remove() -> Result<ToolHookStatus, String> {
    let script = kimi_script_file();
    ensure_owned(&script, KIMI_SCRIPT_MARKER)?;
    let config = kimi_config_toml();
    if config.exists() {
        let existing = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
        let stripped = strip_kimi_hook_block(&existing)?;
        if stripped == existing {
            return Ok(ToolHookStatus::not_configured());
        }
        if stripped.trim().is_empty() {
            std::fs::remove_file(&config).map_err(|e| format!("删除 config.toml 失败：{e}"))?;
        } else {
            let restored = if has_hooks_key(&stripped) {
                stripped
            } else {
                format!("hooks = []\n{stripped}")
            };
            write_file_atomic(&config, &restored)?;
        }
    }
    uninstall_script(&script, KIMI_SCRIPT_MARKER)?;
    Ok(ToolHookStatus::not_configured())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keep_other_handlers_in_the_same_group() {
        let command = codex_command(Path::new(r"D:\test\roxydesktoppet-stop.ps1"));
        let mut groups = vec![
            json!({"matcher":"*","hooks":[{"command":command},{"command":"keep"}]}),
            json!({"hooks":[{"command":"other"}]}),
        ];
        assert!(remove_own_handlers(&mut groups, &command));
        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[0],
            json!({"matcher":"*","hooks":[{"command":"keep"}]})
        );
        assert_eq!(groups[1]["hooks"][0]["command"], "other");
    }

    #[test]
    fn keep_other_scripts_with_the_same_name_and_mixed_handlers() {
        let expected = codex_command(Path::new(r"D:\test\roxydesktoppet-stop.ps1"));
        let other = codex_command(Path::new(r"D:\another\roxydesktoppet-stop.ps1"));
        let mut groups = vec![
            json!({"hooks":[{"command":other},{"command":expected,"commandWindows":other}]}),
            json!({"hooks":[]}),
        ];
        let original = groups.clone();
        assert!(!remove_own_handlers(&mut groups, &expected));
        assert_eq!(groups, original);
    }

    #[test]
    fn refuse_unbalanced_config_markers() {
        let a = format!("value=1\r\n{KIMI_HOOK_BEGIN}\nexample\n{KIMI_HOOK_END}\nkeep=true\n");
        assert_eq!(strip_kimi_hook_block(&a).unwrap(), "value=1\r\nkeep=true\n");
        assert!(strip_kimi_hook_block(&format!("{KIMI_HOOK_BEGIN}\nkeep=true\n")).is_err());
        assert!(strip_kimi_hook_block(KIMI_HOOK_END).is_err());
    }

    #[test]
    fn keep_nested_settings_named_hooks() {
        assert_eq!(
            strip_hooks_empty_line("hooks = []\n[custom]\nhooks = []\n"),
            "[custom]\nhooks = []\n"
        );
    }

    #[test]
    fn refuse_to_uninstall_someone_elses_script() {
        let path = std::env::temp_dir().join(format!("roxy-test-{}.txt", uuid::Uuid::new_v4()));
        write_file_atomic(&path, "custom").unwrap();
        assert!(uninstall_script(&path, CODEX_SCRIPT_MARKER).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "custom");
        write_file_atomic(&path, CODEX_SCRIPT_MARKER).unwrap();
        uninstall_script(&path, CODEX_SCRIPT_MARKER).unwrap();
        assert!(!path.exists());
    }
}
