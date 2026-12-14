//! 项目持久化。
//!
//! 项目以 JSON 文档保存到磁盘，扩展名 `.frametale`。
//! 该实现是真实的文件读写：保存失败会返回错误，UI 不会伪造成功。
//!
//! 可靠性约定：
//! - 写入使用同目录临时文件 + `sync_all` + 原子替换，避免中途失败留下半个文件；
//! - 替换前尽力保留一份 `.bak`，便于极端情况下人工恢复；
//! - 读取时按 `schema_version` 迁移旧版本，未来新增字段只需追加迁移步骤；
//! - 文档只记录素材路径与元数据，不内嵌任何媒体二进制。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::media::model::MediaLibrary;
use crate::project::model::{Project, PROJECT_SCHEMA_VERSION};
use crate::timeline::model::Timeline;

/// 磁盘上的项目文档。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectDocument {
    /// 文件格式版本号。
    pub schema_version: u32,
    pub project: Project,
    pub media: MediaLibrary,
    pub timeline: Timeline,
}

/// 保存项目到指定路径。
pub fn save_document(
    path: &Path,
    project: &Project,
    media: &MediaLibrary,
    timeline: &Timeline,
) -> Result<(), String> {
    let document = ProjectDocument {
        schema_version: PROJECT_SCHEMA_VERSION,
        project: project.clone(),
        media: media.clone(),
        timeline: timeline.clone(),
    };

    let json =
        serde_json::to_vec_pretty(&document).map_err(|error| format!("序列化失败：{error}"))?;

    atomic_write(path, &json)
}

/// 从磁盘读取项目文档，并按需迁移到当前版本。
pub fn load_document(path: &Path) -> Result<ProjectDocument, String> {
    let bytes = fs::read(path).map_err(|error| format!("读取失败：{error}"))?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("解析失败：{error}"))?;

    let value = migrate(value)?;
    let document: ProjectDocument =
        serde_json::from_value(value).map_err(|error| format!("项目结构不完整：{error}"))?;
    Ok(document)
}

/// 把任意历史版本的文档升级到当前版本。
///
/// 未来新增字段 / 结构调整时，在这里追加一个 `if version < N` 分支即可，
/// 读取路径无需变化。
fn migrate(mut value: Value) -> Result<Value, String> {
    let version = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .map(|value| value as u32)
        .unwrap_or(1);

    if version > PROJECT_SCHEMA_VERSION {
        return Err(format!(
            "项目版本 {version} 高于当前支持的版本 {PROJECT_SCHEMA_VERSION}，请升级帧语"
        ));
    }

    if version < 2 {
        migrate_v1_to_v2(&mut value);
    }
    if version < 3 {
        migrate_v2_to_v3(&mut value);
    }
    if version < 4 {
        migrate_v3_to_v4(&mut value);
    }

    if let Some(map) = value.as_object_mut() {
        map.insert(
            "schema_version".to_string(),
            Value::from(PROJECT_SCHEMA_VERSION),
        );
    }

    Ok(value)
}

/// v1 → v2：素材增加源文件状态字段。
///
/// serde 的反序列化默认值已能兼容缺失字段，这里显式补齐，
/// 使迁移逻辑集中在一处，也方便未来写入数据库或二进制格式。
fn migrate_v1_to_v2(value: &mut Value) {
    let Some(assets) = value
        .get_mut("media")
        .and_then(|media| media.get_mut("assets"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for asset in assets {
        let Some(map) = asset.as_object_mut() else {
            continue;
        };
        map.entry("missing").or_insert(Value::Bool(false));
        map.entry("source_modified_ms").or_insert(Value::from(0));
    }
}

/// v2 → v3：片段增加源素材入点，旧项目默认从 0 开始。
fn migrate_v2_to_v3(value: &mut Value) {
    let Some(tracks) = value
        .get_mut("timeline")
        .and_then(|timeline| timeline.get_mut("tracks"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for track in tracks {
        let Some(clips) = track.get_mut("clips").and_then(Value::as_array_mut) else {
            continue;
        };
        for clip in clips {
            if let Some(map) = clip.as_object_mut() {
                map.entry("source_in_ms").or_insert(Value::from(0));
            }
        }
    }
}

/// v3 → v4：片段增加音量与音频开关，旧项目按原始音量、音频默认启用。
fn migrate_v3_to_v4(value: &mut Value) {
    let Some(tracks) = value
        .get_mut("timeline")
        .and_then(|timeline| timeline.get_mut("tracks"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for track in tracks {
        let Some(clips) = track.get_mut("clips").and_then(Value::as_array_mut) else {
            continue;
        };
        for clip in clips {
            if let Some(map) = clip.as_object_mut() {
                map.entry("volume")
                    .or_insert(Value::from(crate::timeline::model::DEFAULT_CLIP_VOLUME));
                map.entry("audio_enabled").or_insert(Value::Bool(true));
            }
        }
    }
}

/// 同目录临时文件 + 原子替换。
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| format!("创建目录失败：{error}"))?;
        }
    }

    let temp = sibling_with_suffix(path, &format!(".{}.tmp", std::process::id()));
    let backup = sibling_with_suffix(path, ".bak");

    {
        let mut file =
            fs::File::create(&temp).map_err(|error| format!("创建临时文件失败：{error}"))?;
        file.write_all(bytes)
            .map_err(|error| format!("写入临时文件失败：{error}"))?;
        // 确保数据落盘后再替换，避免断电后得到空文件
        file.sync_all()
            .map_err(|error| format!("同步临时文件失败：{error}"))?;
    }

    // 尽力保留上一版，替换失败时用户仍有可恢复副本
    if path.is_file() {
        let _ = fs::copy(path, &backup);
    }

    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("替换项目文件失败：{error}"));
    }

    Ok(())
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

/// 项目默认保存目录：`文档/FrameTale`。
pub fn default_project_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|home| home.join("Documents"))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FrameTale")
}

/// 为未命名项目生成默认保存路径。
pub fn default_project_path() -> PathBuf {
    default_project_dir().join("未命名项目.frametale")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::model::{MediaAsset, MediaKind};
    use crate::timeline::model::Clip;
    use uuid::Uuid;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("frametale-project-{tag}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("创建测试目录");
        dir
    }

    fn sample_asset(path: PathBuf) -> MediaAsset {
        MediaAsset {
            id: Uuid::new_v4(),
            name: "海边日落.mp4".to_string(),
            path,
            kind: MediaKind::Video,
            duration_ms: Some(12_000),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            sample_rate: Some(48_000),
            channels: Some(2),
            file_size: 2_048,
            source_modified_ms: 1_700_000_000_000,
            imported_at_ms: 1_700_000_000_000,
            missing: false,
            thumbnail: None,
            note: None,
        }
    }

    #[test]
    fn roundtrip_keeps_media_and_timeline() {
        let dir = temp_dir("roundtrip");
        let project_path = dir.join("海边项目.frametale");

        let mut project = Project::new("海边项目");
        project.settings.width = 3840;
        project.settings.height = 2160;
        project.settings.fps = 25.0;

        let mut media = MediaLibrary::new();
        let asset = sample_asset(dir.join("素材").join("海边日落.mp4"));
        let asset_id = asset.id;
        media.add_all([asset]);

        let mut timeline = Timeline::new_default();
        timeline.tracks[1].clips.push(Clip {
            id: Uuid::new_v4(),
            name: "海边日落.mp4".into(),
            kind: MediaKind::Video,
            start_ms: 1_000,
            duration_ms: 5_000,
            source_in_ms: 1_500,
            asset_id: Some(asset_id),
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        });
        timeline.playhead_ms = 2_500;

        save_document(&project_path, &project, &media, &timeline).expect("保存应当成功");
        let loaded = load_document(&project_path).expect("读取应当成功");

        assert_eq!(loaded.schema_version, PROJECT_SCHEMA_VERSION);
        assert_eq!(loaded.project.name, "海边项目");
        assert_eq!(loaded.project.settings.width, 3840);
        assert_eq!(loaded.project.settings.fps, 25.0);
        assert_eq!(loaded.media.assets.len(), 1);
        assert_eq!(loaded.media.assets[0].id, asset_id);
        assert_eq!(loaded.media.assets[0].source_modified_ms, 1_700_000_000_000);
        assert_eq!(loaded.timeline.tracks[1].clips.len(), 1);
        assert_eq!(loaded.timeline.tracks[1].clips[0].source_in_ms, 1_500);
        assert_eq!(loaded.timeline.tracks[1].clips[0].start_ms, 1_000);
        assert_eq!(loaded.timeline.playhead_ms, 2_500);

        // 项目文件只记录路径，不内嵌媒体数据
        let raw = fs::read(&project_path).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("海边日落.mp4"));
        assert!(text.len() < 64 * 1024, "项目文件不应包含媒体二进制");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_is_atomic_and_leaves_no_temp_file() {
        let dir = temp_dir("atomic");
        let path = dir.join("项目.frametale");
        let project = Project::new("重复保存");
        let media = MediaLibrary::new();
        let timeline = Timeline::new_default();

        save_document(&path, &project, &media, &timeline).unwrap();
        save_document(&path, &project, &media, &timeline).unwrap();

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "不应残留临时文件：{leftovers:?}");
        assert!(dir.join("项目.frametale.bak").is_file(), "应保留备份");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_one_document_is_migrated() {
        let dir = temp_dir("migrate");
        let path = dir.join("旧版本.frametale");

        let legacy = r#"{
            "schema_version": 1,
            "project": {
                "id": "7c2f4d8a-1b2c-4d5e-8f90-0a1b2c3d4e5f",
                "name": "旧项目",
                "path": null,
                "settings": {"width":1920,"height":1080,"fps":30.0,"sample_rate":48000,"channels":2},
                "created_at_ms": 1,
                "modified_at_ms": 2
            },
            "media": {"assets": [{
                "id": "11111111-1111-4111-8111-111111111111",
                "name": "旧素材.mp4",
                "path": "D:\\素材\\旧素材.mp4",
                "kind": "Video",
                "duration_ms": 1000,
                "width": 1920,
                "height": 1080,
                "fps": 30.0,
                "video_codec": "h264",
                "audio_codec": null,
                "sample_rate": null,
                "channels": null,
                "file_size": 100,
                "imported_at_ms": 1,
                "note": null
            }]},
            "timeline": {"tracks": [], "playhead_ms": 0, "pixels_per_second": 16.0}
        }"#;
        fs::write(&path, legacy).unwrap();

        let loaded = load_document(&path).expect("旧版本应当可读取");
        assert_eq!(loaded.schema_version, PROJECT_SCHEMA_VERSION);
        assert_eq!(loaded.media.assets.len(), 1);
        assert!(!loaded.media.assets[0].missing);
        assert_eq!(loaded.media.assets[0].source_modified_ms, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_two_clips_gain_source_in_point() {
        let dir = temp_dir("migrate-v2");
        let path = dir.join("第二版.frametale");

        let legacy = r#"{
            "schema_version": 2,
            "project": {
                "id": "7c2f4d8a-1b2c-4d5e-8f90-0a1b2c3d4e5f",
                "name": "第二版项目",
                "settings": {"width":1920,"height":1080,"fps":30.0,"sample_rate":48000,"channels":2},
                "created_at_ms": 1,
                "modified_at_ms": 2
            },
            "media": {"assets": []},
            "timeline": {
                "tracks": [{
                    "id": "22222222-2222-4222-8222-222222222222",
                    "kind": "Video",
                    "name": "V1 主视频",
                    "clips": [{
                        "id": "33333333-3333-4333-8333-333333333333",
                        "name": "旧片段.mp4",
                        "kind": "Video",
                        "start_ms": 2000,
                        "duration_ms": 4000,
                        "asset_id": null,
                        "missing": false
                    }],
                    "muted": false,
                    "locked": false,
                    "hidden": false
                }],
                "playhead_ms": 0,
                "pixels_per_second": 16.0
            }
        }"#;
        fs::write(&path, legacy).unwrap();

        let loaded = load_document(&path).expect("第二版项目应当可读取");
        assert_eq!(loaded.schema_version, PROJECT_SCHEMA_VERSION);
        assert_eq!(loaded.timeline.tracks.len(), 1);
        let clip = &loaded.timeline.tracks[0].clips[0];
        assert_eq!(clip.source_in_ms, 0);
        assert_eq!(clip.start_ms, 2_000);
        assert_eq!(clip.end_ms(), 6_000);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn future_version_is_rejected() {
        let dir = temp_dir("future");
        let path = dir.join("未来版本.frametale");
        fs::write(&path, r#"{"schema_version": 999}"#).unwrap();

        let error = load_document(&path).expect_err("更高版本应当被拒绝");
        assert!(error.contains("高于当前支持的版本"));

        let _ = fs::remove_dir_all(&dir);
    }
}
