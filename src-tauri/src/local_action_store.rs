//! 本地动作的登记簿。只保存用户配置，运行状态和进程输出不进入文件。
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

fn default_timeout() -> u32 {
    180
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Action {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout_sec: u32,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub pinned: bool,
}

/// 保存表单不能携带信任标志。编辑时仅能引用已有的宿主 ID。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Draft {
    pub id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout_sec: u32,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Change {
    Master { enabled: bool },
    Save { draft: Draft },
    Trust { id: String },
    Disable { id: String },
    Pin { id: String, pinned: bool },
    Remove { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    version: u32,
    pub enabled: bool,
    pub actions: Vec<Action>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            version: VERSION,
            enabled: false,
            actions: Vec::new(),
        }
    }
}

impl Action {
    pub fn same_target(&self, other: &Self) -> bool {
        self.program == other.program && self.args == other.args && self.cwd == other.cwd
    }

    pub fn directory(&self) -> Result<&Path, String> {
        self.cwd
            .as_deref()
            .map(Path::new)
            .or_else(|| Path::new(&self.program).parent())
            .ok_or_else(|| "请检查程序路径或选择工作目录".into())
    }

    /// 加载和保存登记只检查格式。文件是否存在留到用户明确启动时检查。
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.id.chars().any(char::is_control) {
            return Err("动作 ID 无效".into());
        }
        if self.name.trim().is_empty()
            || self.name.chars().any(char::is_control)
            || self.name.chars().count() > 80
        {
            return Err("动作名称须为 1 至 80 个字，不能换行".into());
        }
        if let Some(icon) = &self.icon {
            if !valid_icon(icon) {
                return Err("动作图标无效，请选择内置图标或重新选取图片".into());
            }
        }
        let program = Path::new(&self.program);
        if !absolute(&self.program) || !executable(program) {
            return Err("请在「程序」中选择 .exe 的绝对路径。脚本路径请单独填在参数中".into());
        }
        if self.cwd.as_deref().is_some_and(|dir| !absolute(dir)) {
            return Err("「工作目录」须为绝对路径，留空时使用程序所在目录".into());
        }
        if self.args.iter().any(|arg| arg.contains('\0')) {
            return Err("参数中不能含有空字符".into());
        }
        if !(1..=3600).contains(&self.timeout_sec) {
            return Err("「超时」须为 1 至 3600 秒的整数".into());
        }
        Ok(())
    }
}

/// 图标只是显示数据。只接收预设名称或前端画布重新编码的 64 像素 PNG，绝不解析文件路径、URL 和 SVG。
fn valid_icon(icon: &str) -> bool {
    if matches!(
        icon,
        "wand" | "terminal" | "folder" | "gamepad" | "music" | "globe" | "coffee" | "star"
    ) {
        return true;
    }
    let Some(data) = icon
        .strip_prefix("data:image/png;base64,")
        .filter(|v| v.len() <= 32 * 1024)
    else {
        return false;
    };
    let Ok(bytes) = STANDARD.decode(data) else {
        return false;
    };
    let mut decoder = png::Decoder::new(bytes.as_slice());
    decoder.set_limits(png::Limits { bytes: 256 * 1024 });
    decoder.set_ignore_text_chunk(true);
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let info = reader.info();
    if info.width != 64
        || info.height != 64
        || info.bit_depth != png::BitDepth::Eight
        || info.animation_control.is_some()
        || info.frame_control.is_some()
    {
        return false;
    }
    reader.next_frame(&mut [0; 64 * 64 * 4]).is_ok() && reader.finish().is_ok()
}

fn absolute(path: &str) -> bool {
    !path.contains('"') && !path.chars().any(char::is_control) && Path::new(path).is_absolute()
}

pub(super) fn executable(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

impl Registry {
    pub fn find(&self, id: &str) -> Result<&Action, String> {
        self.actions
            .iter()
            .find(|action| action.id == id)
            .ok_or_else(|| "找不到这个动作，请刷新后重试".into())
    }

    fn find_mut(&mut self, id: &str) -> Result<&mut Action, String> {
        self.actions
            .iter_mut()
            .find(|action| action.id == id)
            .ok_or_else(|| "找不到这个动作，请刷新后重试".into())
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err("本地插件登记文件版本不兼容，已暂停使用".into());
        }
        let mut ids = HashSet::new();
        for action in &self.actions {
            action.validate()?;
            if !ids.insert(&action.id) {
                return Err("本地插件存在重复的动作 ID，已暂停使用".into());
            }
        }
        Ok(())
    }

    /// 先在副本上修改，磁盘写入成功后由调用方替换当前版本。
    pub fn changed(&self, change: Change, running: impl Fn(&str) -> bool) -> Result<Self, String> {
        let mut next = self.clone();
        let idle = |id: &str| -> Result<(), String> {
            if running(id) {
                Err("请先取消正在运行的动作，或等待它结束".into())
            } else {
                Ok(())
            }
        };
        match change {
            Change::Master { enabled } => next.enabled = enabled,
            Change::Save { draft } => {
                let editing = draft.id.is_some();
                let mut action = Action {
                    id: draft.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    name: draft.name.trim().to_owned(),
                    icon: draft.icon,
                    program: draft.program,
                    args: draft.args,
                    cwd: draft.cwd.filter(|dir| !dir.trim().is_empty()),
                    timeout_sec: draft.timeout_sec,
                    enabled: false,
                    pinned: false,
                };
                if editing {
                    idle(&action.id)?;
                    let old = next.find_mut(&action.id)?;
                    action.pinned = old.pinned;
                    action.enabled = old.enabled && old.same_target(&action);
                    *old = action;
                } else {
                    next.actions.push(action);
                }
            }
            Change::Trust { id } => next.find_mut(&id)?.enabled = true,
            Change::Disable { id } => next.find_mut(&id)?.enabled = false,
            Change::Pin { id, pinned } => next.find_mut(&id)?.pinned = pinned,
            Change::Remove { id } => {
                idle(&id)?;
                next.find(&id)?;
                next.actions.retain(|item| item.id != id);
            }
        }
        next.validate()?;
        Ok(next)
    }
}

pub(super) struct Store(PathBuf);

impl Store {
    pub fn new(data_dir: &Path) -> Self {
        Self(data_dir.join("local-actions.json"))
    }

    pub fn load(&self) -> Result<Registry, String> {
        let file = match File::open(&self.0) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Registry::default()),
            Err(_) => return Err("无法读取 data/local-actions.json，请检查文件权限".into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "本地插件登记读取失败")?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("本地插件登记文件超过 4 MiB".into());
        }
        let registry: Registry =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                .map_err(|_| "data/local-actions.json 格式损坏，原文件已保留，请修复后重启")?;
        registry.validate()?;
        Ok(registry)
    }

    pub fn check_current(&self, expected: &Registry) -> Result<(), String> {
        if &self.load()? != expected {
            return Err("本地插件登记在应用外发生变化，请重启桌宠后确认内容".into());
        }
        Ok(())
    }

    pub fn save(&self, registry: &Registry) -> Result<(), String> {
        registry.validate()?;
        let parent = self.0.parent().ok_or("本地插件数据目录无效")?;
        let bytes = serde_json::to_vec_pretty(registry).map_err(|_| "本地插件登记序列化失败")?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("本地插件登记文件不能超过 4 MiB".into());
        }
        std::fs::create_dir_all(parent).map_err(|_| "无法创建本地插件数据目录")?;
        let mut tmp =
            tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法在数据目录创建临时文件")?;
        tmp.write_all(&bytes)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|_| "写入本地插件登记失败，原文件已保留")?;
        tmp.persist(&self.0)
            .map_err(|_| "无法替换本地插件登记，请检查目录权限和文件占用")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn draft() -> Draft {
        serde_json::from_value(json!({
            "name":"示例", "program":r"D:\有 空格\工具.exe",
            "args":["-File","示例 文档.ps1","", " %USERPROFILE% "]
        }))
        .unwrap()
    }

    fn save(config: &Registry, draft: Draft) -> Registry {
        config.changed(Change::Save { draft }, |_| false).unwrap()
    }

    #[test]
    fn fresh_registration_does_not_probe_launch_or_persist_results() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let blank = store.load().unwrap();
        assert!(!blank.enabled && blank.actions.is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let config = save(&blank, draft());
        let action = &config.actions[0];
        assert!(uuid::Uuid::parse_str(&action.id).is_ok());
        assert!(!action.enabled);
        assert_eq!(action.timeout_sec, 180);
        assert_eq!(action.directory().unwrap(), Path::new(r"D:\有 空格"));
        store.save(&config).unwrap();
        let restored = store.load().unwrap();
        assert_eq!(restored, config);
        store.save(&restored).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let text = fs::read_to_string(&store.0).unwrap();
        for absent in ["runId", "lastRun", "exitCode", "message"] {
            assert!(!text.contains(absent));
        }
    }

    #[test]
    fn editing_target_revokes_trust_but_display_changes_keep_id_and_pin() {
        let mut config = save(&Registry::default(), draft());
        let id = config.actions[0].id.clone();
        config = config
            .changed(Change::Trust { id: id.clone() }, |_| false)
            .unwrap()
            .changed(
                Change::Pin {
                    id: id.clone(),
                    pinned: true,
                },
                |_| false,
            )
            .unwrap();
        for field in ["program", "args", "cwd", "display"] {
            let mut edit = draft();
            edit.id = Some(id.clone());
            match field {
                "program" => edit.program = r"D:\新程序.exe".into(),
                "args" => edit.args.reverse(),
                "cwd" => edit.cwd = Some(r"C:\临时".into()),
                _ => {
                    edit.name = "新名字".into();
                    edit.icon = Some("gamepad".into());
                    edit.timeout_sec = 3600;
                }
            }
            let saved = save(&config, edit);
            assert_eq!(saved.actions[0].id, id);
            assert_eq!(saved.actions[0].enabled, field == "display");
            assert!(saved.actions[0].pinned);
        }
        let mut fake = draft();
        fake.id = Some("伪造".into());
        assert!(config
            .changed(Change::Save { draft: fake }, |_| false)
            .is_err());
        assert!(config.changed(Change::Remove { id }, |_| true).is_err());
        assert!(
            serde_json::from_value::<Change>(json!({"type":"save","draft":{
                "program":r"D:\file.exe","args":[],"name":"自启","enabled":true
            }}))
            .is_err()
        );
        assert!(
            serde_json::from_value::<Change>(json!({"type":"trust","id":"id","args":["bad"]}))
                .is_err()
        );
    }

    #[test]
    fn icons_are_optional_local_thumbnails_and_survive_reload() {
        let thumbnail = |side: u32| {
            let mut png = Vec::new();
            let mut encoder = png::Encoder::new(&mut png, side, side);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&vec![90; (side * side * 4) as usize])
                .unwrap();
            format!("data:image/png;base64,{}", STANDARD.encode(png))
        };
        let mut form = draft();
        assert!(form.icon.is_none());
        let picture = thumbnail(64);
        form.icon = Some(picture.clone());
        let config = save(&Registry::default(), form);
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        store.save(&config).unwrap();
        assert_eq!(
            store.load().unwrap().actions[0].icon.as_ref(),
            Some(&picture)
        );
        for icon in [
            "",
            "file:///D:/秘密.png",
            "https://example.org/img.png",
            "data:image/svg+xml,<svg/>",
            "data:image/png;base64,PHN2Zz4=",
            &thumbnail(65),
            &picture[..picture.len() - 8],
            &format!("data:image/png;base64,{}", "A".repeat(32772)),
        ] {
            let mut bad = draft();
            bad.icon = Some(icon.into());
            assert!(config
                .changed(Change::Save { draft: bad }, |_| false)
                .is_err());
        }
    }

    #[test]
    fn invalid_or_future_file_is_never_silently_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut config = save(&Registry::default(), draft());
        store.save(&config).unwrap();
        let saved = fs::read(&store.0).unwrap();
        config.actions.push(config.actions[0].clone());
        assert!(store.save(&config).is_err());
        assert_eq!(fs::read(&store.0).unwrap(), saved);
        for data in [
            r#"{"version":9,"enabled":true,"actions":[]}"#,
            "{bad",
            "null",
        ] {
            fs::write(&store.0, data).unwrap();
            assert!(store.load().is_err());
            assert_eq!(fs::read_to_string(&store.0).unwrap(), data);
        }
    }

    #[test]
    fn rejects_relative_paths_implicit_shell_and_invalid_timeouts() {
        let c = save(&Registry::default(), draft());
        let action = &c.actions[0];
        for program in [
            "tool.exe",
            r"D:tool.exe",
            r"C:\tmp\run.CMD",
            r"C:\tmp\run.bat",
            r"C:\tmp\run.ps1",
            r#""D:\a.exe""#,
            "D:/a\0.exe",
        ] {
            assert!(
                Action {
                    program: program.into(),
                    ..action.clone()
                }
                .validate()
                .is_err(),
                "{program}"
            );
        }
        for timeout_sec in [0, 3601, u32::MAX] {
            assert!(Action {
                timeout_sec,
                ..action.clone()
            }
            .validate()
            .is_err());
        }
        assert!(Action {
            cwd: Some("relative".into()),
            ..action.clone()
        }
        .validate()
        .is_err());
        assert!(Action {
            args: vec!["bad\0arg".into()],
            ..action.clone()
        }
        .validate()
        .is_err());
        assert!(Action {
            timeout_sec: 1,
            ..action.clone()
        }
        .validate()
        .is_ok());
    }
}
