//! 情绪、日文转写和 WAV 一起来自清单。忽略目录里遗留的旧片段或其他临时文件。
use crate::gpt_sovits::resolve_relative;
use serde::Deserialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    character: String,
    references: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    emotion: String,
    file: String,
    prompt_text: String,
    prompt_lang: String,
}

pub struct Reference {
    pub path: PathBuf,
    pub prompt_text: String,
}

impl Manifest {
    fn read(root: &Path) -> Result<Self, String> {
        let raw =
            fs::read_to_string(root.join("manifest.json")).map_err(|_| "无法读取参考音频清单")?;
        let manifest: Self = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
            .map_err(|_| "参考音频清单格式有误")?;
        if manifest.character != "roxy" || !matches!(manifest.version, 1 | 2) {
            return Err("参考音频清单的角色或版本不匹配".into());
        }
        Ok(manifest)
    }
}

impl Entry {
    fn resolve(&self, root: &Path) -> Option<Reference> {
        let prompt = self.prompt_text.trim();
        if self.prompt_lang != "ja"
            || prompt.is_empty()
            || prompt.chars().any(char::is_control)
            || self.file.contains(':')
        {
            return None;
        }
        let path = resolve_relative(root, &self.file).ok()?;
        if !path.extension()?.to_str()?.eq_ignore_ascii_case("wav")
            || !path
                .canonicalize()
                .ok()?
                .starts_with(root.canonicalize().ok()?)
        {
            return None;
        }
        // 推理端只接受 3 到 10 秒的参考。只读文件头，避免为每次朗读加载整段音频。
        let mut file = fs::File::open(&path).ok()?;
        let size = file.metadata().ok()?.len();
        let mut header = [0; 1024];
        file.read_exact(&mut header).ok()?;
        let (offset, rate, channels) = crate::voice_output::parse_wav_stream_header(&header)?;
        let bytes_per_second = u64::from(rate) * u64::from(channels) * 2;
        let pcm = u64::from(u32::from_le_bytes(
            header.get(offset - 4..offset)?.try_into().ok()?,
        ));
        if !(3 * bytes_per_second..=10 * bytes_per_second).contains(&pcm)
            || size < pcm + offset as u64
        {
            return None;
        }
        Some(Reference {
            path,
            prompt_text: prompt.to_owned(),
        })
    }
}

pub fn select(root: &Path, emotion: &str) -> Result<Reference, String> {
    let manifest = Manifest::read(root)?;
    let emotion = crate::reply::normalize_emotion(emotion);
    let find = |key: &str| {
        manifest
            .references
            .iter()
            .filter(|entry| entry.emotion == key)
            .find_map(|entry| entry.resolve(root))
    };
    if let Some(reference) = find(&emotion) {
        return Ok(reference);
    }
    if emotion != "calm" {
        if let Some(reference) = find("calm") {
            log_warn!("情绪 {emotion} 缺少可用的参考音频，本次使用平静参考");
            return Ok(reference);
        }
    }
    Err("没有可用的参考音频，请检查语音清单和 WAV 文件".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/voice/roxy/references")
    }

    #[test]
    fn release_has_one_distinct_valid_reference_for_every_emotion() {
        let root = source();
        let manifest = Manifest::read(&root).unwrap();
        assert_eq!(manifest.version, 2);
        let keys = [
            "calm",
            "happy",
            "shy",
            "affectionate",
            "sad",
            "angry",
            "battle",
            "self_deprecating",
        ];
        assert_eq!(manifest.references.len(), keys.len());
        let mut paths = std::collections::HashSet::new();
        for key in keys {
            let entry = manifest
                .references
                .iter()
                .find(|entry| entry.emotion == key)
                .unwrap();
            let reference = entry
                .resolve(&root)
                .unwrap_or_else(|| panic!("无效的 {key} 参考"));
            assert!(paths.insert(reference.path.clone()));
            assert_eq!(select(&root, key).unwrap().path, reference.path);
            let wav = fs::read(&reference.path).unwrap();
            assert_eq!(
                crate::voice_output::parse_wav_stream_header(&wav),
                Some((44, 32000, 1))
            );
        }
        let calm = select(&root, "calm").unwrap();
        assert_eq!(
            calm.prompt_text,
            "じゃあ私の代わりに陛下のその目で人探してもお願いします"
        );
        assert_eq!(select(&root, "未知").unwrap().path, calm.path);
        assert_eq!(
            select(&root, "责备").unwrap().path,
            select(&root, "angry").unwrap().path
        );
    }

    #[test]
    fn uses_transcript_not_filename_and_ignores_leftovers_or_damaged_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let original = select(&source(), "calm").unwrap().path;
        for name in ["spoken.wav", "backup.wav"] {
            fs::copy(&original, root.join(name)).unwrap();
        }
        fs::write(
            root.join("short.wav"),
            &fs::read(&original).unwrap()[..1024],
        )
        .unwrap();
        let manifest = json!({"character":"roxy","version":1,"references":[
            {"emotion":"shy","file":"short.wav","prompt_text":"途中まで","prompt_lang":"ja"},
            {"emotion":"calm","file":"spoken.wav","prompt_text":" こんにちは。 ","prompt_lang":"ja"}
        ]});
        fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
        let chosen = select(root, "shy").unwrap();
        assert_eq!(chosen.path, root.join("spoken.wav"));
        assert_eq!(chosen.prompt_text, "こんにちは。");
        fs::remove_file(chosen.path).unwrap();
        assert!(select(root, "shy").is_err());
    }

    #[test]
    fn rejects_outside_paths_and_inconsistent_transcripts() {
        let root = source();
        let mut entry = Manifest::read(&root).unwrap().references.remove(0);
        let actual = entry.file.clone();
        entry.file = format!("../references/{actual}");
        assert!(entry.resolve(&root).is_none());
        entry.file = root.join(&actual).to_string_lossy().into_owned();
        assert!(entry.resolve(&root).is_none());
        entry.file = actual;
        entry.prompt_lang = "zh".into();
        assert!(entry.resolve(&root).is_none());
        entry.prompt_lang = "ja".into();
        entry.prompt_text = "  ".into();
        assert!(entry.resolve(&root).is_none());
    }
}
