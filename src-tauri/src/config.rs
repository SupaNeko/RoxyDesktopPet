//! 同一份 .env 快照供模型与听写使用；开发版和安装版共享目录解析规则。
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub struct ModelConfig {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
}

pub struct AsrEnvConfig {
    pub app_id: String,
    pub api_key: String,
    pub api_secret: String,
}

fn read_dotenv(path: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|content| {
            content
                .lines()
                .filter_map(|line| {
                    let line = line.trim_start_matches('\u{feff}').trim();
                    if line.is_empty() || line.starts_with('#') {
                        return None;
                    }
                    let (key, value) = line.split_once('=')?;
                    Some((key.trim().to_string(), unquote(value.trim()).to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn load() -> (ModelConfig, AsrEnvConfig) {
    let file = read_dotenv(&app_dir().join(".env"));
    from_values(&file)
}

fn from_values(file: &HashMap<String, String>) -> (ModelConfig, AsrEnvConfig) {
    let value = |key: &str, default: &str| {
        file.get(key)
            .filter(|v| !v.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| default.into())
    };
    (
        ModelConfig {
            api_key: value("DEEPSEEK_API_KEY", ""),
            base_url: value("DEEPSEEK_BASE_URL", "https://api.deepseek.com")
                .trim_end_matches('/')
                .to_string(),
            model: value("DEEPSEEK_MODEL", "deepseek-v4-flash"),
        },
        AsrEnvConfig {
            app_id: value("XFYUN_ASR_APP_ID", ""),
            api_key: value("XFYUN_ASR_API_KEY", ""),
            api_secret: value("XFYUN_ASR_API_SECRET", ""),
        },
    )
}

pub fn data_dir() -> PathBuf {
    app_dir().join("data")
}

pub fn app_dir() -> PathBuf {
    if cfg!(debug_assertions) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
    } else {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|s| s.strip_suffix(quote))
        {
            return inner;
        }
    }
    value
}

impl AsrEnvConfig {
    pub fn credentials(&self, settings: &crate::db::AppSettings) -> crate::asr::XfyunCredentials {
        let pick = |stored: &str, fallback: &str| {
            if stored.trim().is_empty() {
                fallback.to_string()
            } else {
                stored.to_string()
            }
        };
        crate::asr::XfyunCredentials {
            app_id: pick(&settings.asr_app_id, &self.app_id),
            api_key: pick(&settings.asr_api_key, &self.api_key),
            api_secret: pick(&settings.asr_api_secret, &self.api_secret),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_example_fields_keep_the_builtin_endpoint_and_model() {
        let values = HashMap::from([
            ("DEEPSEEK_BASE_URL".into(), String::new()),
            ("DEEPSEEK_MODEL".into(), " ".into()),
        ]);
        let (model, _) = from_values(&values);
        assert_eq!(model.base_url, "https://api.deepseek.com");
        assert!(!model.model.trim().is_empty());
        assert!(model.api_key.is_empty());
    }

    #[test]
    fn parses_one_snapshot_and_handles_bom_quotes_and_equals() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config");
        std::fs::write(
            &path,
            "\u{feff}DEEPSEEK_BASE_URL=https://example.org/v1/\n# 注释\nXFYUN_ASR_APP_ID='一=二'\n",
        )
        .unwrap();
        let (model, asr) = from_values(&read_dotenv(&path));
        assert_eq!(model.base_url, "https://example.org/v1");
        assert_eq!(asr.app_id, "一=二");
        assert_eq!(unquote("尾部'"), "尾部'");
    }
}
