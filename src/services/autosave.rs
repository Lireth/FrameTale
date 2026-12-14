//! 自动保存、会话标记与崩溃恢复。
//!
//! 设计目标：**正常保存之外的兜底**。自动保存写入独立的恢复目录
//! （`%LOCALAPPDATA%\FrameTale\autosave`），绝不改动用户的项目主文件。
//!
//! - 每次自动保存写两个文件：`<项目ID>.frametale`（完整文档）与
//!   `<项目ID>.json`（元信息：项目名、原路径、保存时间），后者用于崩溃后
//!   在界面上说明「这份自动保存属于谁、什么时候写的」；
//! - 启动时写会话标记 `session.json`，正常退出时删除。下次启动如果标记还在，
//!   说明上次是异常退出，此时才提示用户恢复，避免正常关闭也弹恢复面板；
//! - 手工保存成功后删除该项目的自动保存，防止恢复出旧内容。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::project::model::PROJECT_EXTENSION;
use crate::project::persistence;
use crate::utils::clock::now_ms;
use crate::utils::paths::local_app_dir;

/// 自动保存间隔（毫秒）。
pub const AUTOSAVE_INTERVAL_MS: u64 = 15_000;
/// 内容停止变化后至少等待多久再自动保存（毫秒），避免拖拽过程中频繁写盘。
pub const AUTOSAVE_QUIET_MS: u64 = 2_500;
/// 超过这个天数的遗留自动保存会被清理（毫秒）。
const STALE_AFTER_MS: u64 = 7 * 24 * 60 * 60 * 1_000;

/// 自动保存目录。
pub fn dir() -> PathBuf {
    local_app_dir().join("autosave")
}

/// 一份自动保存的元信息。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AutosaveEntry {
    pub project_id: Uuid,
    pub project_name: String,
    /// 项目主文件路径（未保存过的新项目为 `None`）。
    #[serde(default)]
    pub project_path: Option<PathBuf>,
    /// 自动保存时间（Unix 毫秒）。
    pub saved_at_ms: u64,
    /// 恢复用的文档路径。
    pub document_path: PathBuf,
}

impl AutosaveEntry {
    /// 项目主文件是否仍然存在。
    pub fn source_exists(&self) -> bool {
        self.project_path
            .as_ref()
            .map(|path| path.is_file())
            .unwrap_or(false)
    }

    /// 原项目是否比自动保存更新（说明用户后来手动保存过）。
    pub fn source_is_newer(&self) -> bool {
        self.project_path
            .as_ref()
            .map(|path| crate::utils::paths::modified_ms(path) > self.saved_at_ms)
            .unwrap_or(false)
    }
}

fn document_path(project_id: Uuid) -> PathBuf {
    dir().join(format!("{project_id}.{PROJECT_EXTENSION}"))
}

fn meta_path(project_id: Uuid) -> PathBuf {
    dir().join(format!("{project_id}.json"))
}

fn session_marker_path() -> PathBuf {
    local_app_dir().join("session.json")
}

/// 写入一份已经构造好的文档（后台线程调用）。
pub fn write_document(document: &persistence::ProjectDocument) -> Result<AutosaveEntry, String> {
    let project_id = document.project.id;
    std::fs::create_dir_all(dir()).map_err(|error| format!("创建自动保存目录失败：{error}"))?;

    let document_path_buf = document_path(project_id);
    persistence::save(document, &document_path_buf)?;

    let entry = AutosaveEntry {
        project_id,
        project_name: document.project.name.clone(),
        project_path: document.project.path.clone(),
        saved_at_ms: now_ms(),
        document_path: document_path_buf,
    };

    let bytes = serde_json::to_vec_pretty(&entry)
        .map_err(|error| format!("序列化自动保存信息失败：{error}"))?;
    let meta = meta_path(project_id);
    let temp = meta.with_extension("json.tmp");
    std::fs::write(&temp, &bytes).map_err(|error| format!("写入自动保存信息失败：{error}"))?;
    if std::fs::rename(&temp, &meta).is_err() {
        let _ = std::fs::remove_file(&temp);
        return Err("写入自动保存信息失败：无法替换目标文件".to_string());
    }

    Ok(entry)
}

/// 删除某个项目的自动保存（手工保存成功后调用）。
pub fn discard(project_id: Uuid) {
    let _ = std::fs::remove_file(document_path(project_id));
    let _ = std::fs::remove_file(meta_path(project_id));
}

/// 扫描自动保存目录，按时间倒序返回可恢复条目。
///
/// 无法解析的元信息会被跳过并清理，不会让界面出现半截条目。
pub fn scan() -> Vec<AutosaveEntry> {
    let Ok(entries) = std::fs::read_dir(dir()) else {
        return Vec::new();
    };

    let mut found: Vec<AutosaveEntry> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match serde_json::from_slice::<AutosaveEntry>(&bytes) {
            Ok(entry) if entry.document_path.is_file() => found.push(entry),
            _ => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    found.sort_by(|left, right| right.saved_at_ms.cmp(&left.saved_at_ms));
    // 只展示最新的几条：多次异常退出会累积多条同类记录，面板不必全部铺开。
    found.truncate(3);
    found
}

/// 清理过期的遗留自动保存。
pub fn purge_stale(entries: &[AutosaveEntry]) -> usize {
    let now = now_ms();
    let mut removed = 0;
    for entry in entries {
        if now.saturating_sub(entry.saved_at_ms) > STALE_AFTER_MS {
            discard(entry.project_id);
            removed += 1;
        }
    }
    removed
}

/// 读取一份自动保存文档。
pub fn load(entry: &AutosaveEntry) -> Result<persistence::ProjectDocument, String> {
    persistence::load_document(&entry.document_path)
}

/// 会话标记：记录本次运行的进程与启动时间。
#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionMarker {
    pid: u32,
    started_at_ms: u64,
}

/// 写入会话标记，覆盖上一次的残留。
pub fn mark_session_start() {
    let marker = SessionMarker {
        pid: std::process::id(),
        started_at_ms: now_ms(),
    };
    let Ok(bytes) = serde_json::to_vec(&marker) else {
        return;
    };
    let path = session_marker_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, bytes);
}

/// 正常退出时删除会话标记。
pub fn clear_session_marker() {
    let _ = std::fs::remove_file(session_marker_path());
}

/// 上次是否异常退出（存在未清理的会话标记）。
pub fn previous_session_crashed() -> bool {
    session_marker_path().is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_reports_newer_source() {
        let dir = std::env::temp_dir().join(format!("frametale-autosave-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let project_path = dir.join("项目.frametale");
        std::fs::write(&project_path, b"{}").unwrap();

        let mut entry = AutosaveEntry {
            project_id: Uuid::new_v4(),
            project_name: "项目".to_string(),
            project_path: Some(project_path.clone()),
            saved_at_ms: 1_000,
            document_path: dir.join("doc.frametale"),
        };
        assert!(entry.source_exists());
        assert!(entry.source_is_newer(), "刚写入的项目文件晚于自动保存");

        entry.saved_at_ms = crate::utils::clock::now_ms() + 60_000;
        assert!(!entry.source_is_newer());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn document_and_meta_paths_are_distinct() {
        let id = Uuid::new_v4();
        assert_ne!(document_path(id), meta_path(id));
        assert_eq!(
            document_path(id).extension().and_then(|ext| ext.to_str()),
            Some(PROJECT_EXTENSION)
        );
    }
}
