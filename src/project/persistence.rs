//! 项目持久化。
//!
//! 项目以 JSON 文档保存到磁盘，扩展名 `.frametale`。
//! 该实现是真实的文件读写：保存失败会返回错误，UI 不会伪造成功。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::media::model::MediaLibrary;
use crate::project::model::{Project, PROJECT_SCHEMA_VERSION};
use crate::timeline::model::Timeline;

/// 磁盘上的项目文档。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectDocument {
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

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建目录失败：{error}"))?;
    }

    let json =
        serde_json::to_string_pretty(&document).map_err(|error| format!("序列化失败：{error}"))?;

    // 先写临时文件再替换，避免写入过程中断导致项目损坏
    let temp_path = path.with_extension("frametale.tmp");
    fs::write(&temp_path, json.as_bytes()).map_err(|error| format!("写入失败：{error}"))?;
    fs::rename(&temp_path, path).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        format!("替换项目文件失败：{error}")
    })?;
    Ok(())
}

/// 从磁盘读取项目文档。
pub fn load_document(path: &Path) -> Result<ProjectDocument, String> {
    let bytes = fs::read(path).map_err(|error| format!("读取失败：{error}"))?;
    let document: ProjectDocument =
        serde_json::from_slice(&bytes).map_err(|error| format!("解析失败：{error}"))?;

    if document.schema_version > PROJECT_SCHEMA_VERSION {
        return Err(format!(
            "项目版本 {} 高于当前支持的版本 {}",
            document.schema_version, PROJECT_SCHEMA_VERSION
        ));
    }
    Ok(document)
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
