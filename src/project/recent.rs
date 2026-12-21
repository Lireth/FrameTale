//! 最近打开的项目列表。
//!
//! 存储在 `%APPDATA%\FrameTale\recent-projects.json`，只记录路径、名称与打开时间，
//! 不缓存项目内容。文件已不存在的条目会在界面中明确标注，而不是静默消失。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::utils::clock::now_ms;
use crate::utils::paths::{normalize_key, roaming_app_dir};

/// 最多保留的项目数量。
pub const MAX_RECENT: usize = 10;

/// 一条最近打开记录。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecentEntry {
    pub path: PathBuf,
    pub name: String,
    pub opened_at_ms: u64,
}

impl RecentEntry {
    /// 项目文件是否仍然存在。
    pub fn exists(&self) -> bool {
        self.path.is_file()
    }
}

/// 最近打开项目列表（最新的在前）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecentProjects {
    #[serde(default)]
    pub entries: Vec<RecentEntry>,
}

impl RecentProjects {
    /// 从磁盘读取，失败时返回空列表。
    pub fn load() -> Self {
        let path = store_file();
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(list) => list,
            Err(error) => {
                tracing::warn!(error = %error, "最近项目列表解析失败，已忽略");
                Self::default()
            }
        }
    }

    /// 写回磁盘（尽力而为）。
    pub fn persist(&self) {
        let path = store_file();
        if let Some(parent) = path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                tracing::warn!(error = %error, "创建配置目录失败");
                return;
            }
        }
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                let temp = path.with_extension("json.tmp");
                if std::fs::write(&temp, &bytes).is_ok() {
                    if let Err(error) = std::fs::rename(&temp, &path) {
                        let _ = std::fs::remove_file(&temp);
                        tracing::warn!(error = %error, "写入最近项目列表失败");
                    }
                }
            }
            Err(error) => tracing::warn!(error = %error, "序列化最近项目列表失败"),
        }
    }

    /// 记录一次打开 / 保存，重复路径会被提到最前而不是追加。
    pub fn push(&mut self, path: impl Into<PathBuf>, name: &str) {
        let path = path.into();
        let key = normalize_key(&path);
        self.entries
            .retain(|entry| normalize_key(&entry.path) != key);
        self.entries.insert(
            0,
            RecentEntry {
                path,
                name: name.to_string(),
                opened_at_ms: now_ms(),
            },
        );
        self.entries.truncate(MAX_RECENT);
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// 最近项目列表文件：`%APPDATA%\FrameTale\recent-projects.json`。
pub fn store_file() -> PathBuf {
    roaming_app_dir().join("recent-projects.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_entry_comes_first_and_dedupes() {
        let mut list = RecentProjects::default();
        list.push(r"D:\项目\第一.frametale", "第一");
        list.push(r"D:\项目\第二.frametale", "第二");
        list.push(r"d:/项目/第一.frametale", "第一");

        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.entries[0].name, "第一");
        assert_eq!(list.entries[1].name, "第二");
    }

    #[test]
    fn list_is_truncated_to_limit() {
        let mut list = RecentProjects::default();
        for index in 0..(MAX_RECENT + 5) {
            list.push(format!("D:\\项目\\{index}.frametale"), "项目");
        }
        assert_eq!(list.entries.len(), MAX_RECENT);
    }

    #[test]
    fn missing_entries_are_reported() {
        let mut list = RecentProjects::default();
        list.push(r"D:\不存在\项目.frametale", "不存在的项目");
        assert!(!list.entries[0].exists());
        assert!(!list.is_empty());
    }
}
