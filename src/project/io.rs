//! `.frametale` 项目文件（JSON）的序列化与读写。

use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::project::model::{PROJECT_FORMAT_VERSION, Project};

pub const PROJECT_EXTENSION: &str = "frametale";

/// 序列化为带缩进的 JSON。
pub fn serialize_project(project: &Project) -> Result<String> {
    Ok(serde_json::to_string_pretty(project)?)
}

/// 从 JSON 反序列化并校验项目。
pub fn deserialize_project(json: &str) -> Result<Project> {
    let project: Project = serde_json::from_str(json).context("项目文件格式无法解析")?;
    if project.format_version > PROJECT_FORMAT_VERSION {
        bail!(
            "项目文件版本过新（v{}），当前仅支持 v{}",
            project.format_version,
            PROJECT_FORMAT_VERSION
        );
    }
    project.validate().map_err(anyhow::Error::msg)?;
    Ok(project)
}

/// 将项目写入指定路径。
pub fn save_project_to(path: &Path, project: &Project) -> Result<()> {
    let json = serialize_project(project)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("无法创建目录 {}", parent.display()))?;
    }
    std::fs::write(path, json).with_context(|| format!("无法写入 {}", path.display()))?;
    Ok(())
}

/// 从指定路径读取项目。
pub fn load_project_from(path: &Path) -> Result<Project> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("无法读取 {}", path.display()))?;
    deserialize_project(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::library::{MediaAsset, MediaKind};
    use crate::timeline::model::TrackKind;
    use std::path::PathBuf;
    use uuid::Uuid;

    #[test]
    fn roundtrip_preserves_project() {
        let mut project = Project::new();
        project.name = "测试项目".to_string();
        project.settings.fps = 60.0;
        let asset_id = project.add_media(MediaAsset {
            id: Uuid::new_v4(),
            name: "海边日落.mp4".into(),
            path: PathBuf::from(r"D:\Videos\海边日落.mp4"),
            kind: MediaKind::Video,
            file_size: 2048,
            duration_secs: Some(12.5),
            width: Some(1920),
            height: Some(1080),
            frame_rate: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            channels: Some(2),
            channel_layout: Some("stereo".into()),
            sample_rate: Some(48000),
            bit_rate: Some(1_000_000),
            container: Some("mp4".into()),
            imported_at: 123,
            probe_error: None,
        });
        project.add_clip_from_asset(asset_id).unwrap();
        project.add_track(TrackKind::Audio);

        let json = serialize_project(&project).unwrap();
        let loaded = deserialize_project(&json).unwrap();
        assert_eq!(project, loaded);
    }

    #[test]
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("frametale-test-{}", Uuid::new_v4()));
        let path = dir.join("demo.frametale");
        let mut project = Project::new();
        project.name = "落盘测试".into();
        save_project_to(&path, &project).unwrap();
        let loaded = load_project_from(&path).unwrap();
        assert_eq!(loaded.name, "落盘测试");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_newer_version_and_garbage() {
        let mut project = Project::new();
        project.format_version = 99;
        let json = serde_json::to_string(&project).unwrap();
        assert!(deserialize_project(&json).is_err());
        assert!(deserialize_project("not json").is_err());
    }
}
