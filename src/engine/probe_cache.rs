//! FFprobe 结果缓存。
//!
//! 探测一个 4K 视频需要启动一次 ffprobe 子进程并读取容器头，
//! 对大型媒体重复探测会明显拖慢打开项目的速度。
//! 这里把结果按「路径 + 大小 + 修改时间」缓存到本地 JSON，
//! 文件未变化时直接复用，不再启动 ffprobe。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::probe::ProbeData;
use crate::utils::paths::{local_app_dir, normalize_key};

/// 缓存条目上限，超出后整体清空（缓存可重建，不做复杂淘汰）。
const MAX_ENTRIES: usize = 4_096;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CacheEntry {
    size: u64,
    modified_ms: u64,
    data: ProbeData,
}

/// 探测结果缓存。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProbeCache {
    #[serde(default)]
    entries: HashMap<String, CacheEntry>,
}

impl ProbeCache {
    /// 从本地文件读取；文件不存在或损坏时返回空缓存。
    pub fn load() -> Self {
        let path = cache_file();
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(cache) => cache,
            Err(error) => {
                tracing::warn!(error = %error, "探测缓存解析失败，已忽略");
                Self::default()
            }
        }
    }

    /// 写回本地文件（尽力而为，失败只记录日志）。
    pub fn persist(&self) {
        let path = cache_file();
        if let Some(parent) = path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                tracing::warn!(error = %error, "创建缓存目录失败");
                return;
            }
        }
        match serde_json::to_vec(self) {
            Ok(bytes) => {
                let temp = path.with_extension("json.tmp");
                if std::fs::write(&temp, &bytes).is_ok() {
                    if let Err(error) = std::fs::rename(&temp, &path) {
                        let _ = std::fs::remove_file(&temp);
                        tracing::warn!(error = %error, "写入探测缓存失败");
                    }
                }
            }
            Err(error) => tracing::warn!(error = %error, "序列化探测缓存失败"),
        }
    }

    /// 命中且文件状态一致时返回缓存结果。
    pub fn get(&self, path: &Path, size: u64, modified_ms: u64) -> Option<ProbeData> {
        let entry = self.entries.get(&normalize_key(path))?;
        if entry.size != size || entry.modified_ms != modified_ms {
            return None;
        }
        Some(entry.data.clone())
    }

    /// 写入一条探测结果。
    pub fn insert(&mut self, path: &Path, size: u64, modified_ms: u64, data: ProbeData) {
        if self.entries.len() >= MAX_ENTRIES {
            self.entries.clear();
        }
        self.entries.insert(
            normalize_key(path),
            CacheEntry {
                size,
                modified_ms,
                data,
            },
        );
    }
}

/// 缓存文件位置：`%LOCALAPPDATA%\FrameTale\probe-cache.json`。
pub fn cache_file() -> PathBuf {
    local_app_dir().join("probe-cache.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::model::MediaKind;

    fn sample() -> ProbeData {
        ProbeData {
            kind: Some(MediaKind::Video),
            duration_ms: Some(12_000),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            sample_rate: Some(48_000),
            channels: Some(2),
        }
    }

    #[test]
    fn hit_requires_same_size_and_mtime() {
        let mut cache = ProbeCache::default();
        let path = PathBuf::from(r"D:\素材\海边日落.mp4");
        cache.insert(&path, 1_024, 100, sample());

        assert!(cache.get(&path, 1_024, 100).is_some());
        assert!(cache.get(&path, 2_048, 100).is_none());
        assert!(cache.get(&path, 1_024, 101).is_none());
    }

    #[test]
    fn path_key_is_case_insensitive() {
        let mut cache = ProbeCache::default();
        cache.insert(Path::new(r"D:\Media\Clip.MP4"), 1, 1, sample());
        assert!(cache.get(Path::new("d:/media/clip.mp4"), 1, 1).is_some());
        // 同一路径再次写入只保留一条
        cache.insert(Path::new(r"d:\media\clip.mp4"), 2, 2, sample());
        assert!(cache.get(Path::new(r"D:\Media\Clip.MP4"), 1, 1).is_none());
        assert!(cache.get(Path::new(r"D:\Media\Clip.MP4"), 2, 2).is_some());
    }
}
