//! 有界 LRU 帧缓存：以 `(asset_id, frame_index)` 为键缓存解码后的 BGRA 帧。

use std::collections::HashMap;
use std::sync::Arc;

use uuid::Uuid;

/// 帧缓存键：素材 ID + 源帧序号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameKey {
    pub asset_id: Uuid,
    pub frame_index: u64,
}

/// 解码后的单帧画面（BGRA 交错像素，与 GPUI `RenderImage` 布局一致）。
#[derive(Debug)]
pub struct FrameData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl FrameData {
    pub fn byte_len(&self) -> usize {
        self.bgra.len()
    }

    /// 指定尺寸的 BGRA 帧字节数。
    pub fn frame_bytes(width: u32, height: u32) -> usize {
        width as usize * height as usize * 4
    }
}

struct CacheEntry {
    data: Arc<FrameData>,
    last_used: u64,
}

/// 按帧数与字节预算双上限淘汰的 LRU 帧缓存。
pub struct FrameCache {
    capacity: usize,
    max_bytes: usize,
    used_bytes: usize,
    clock: u64,
    entries: HashMap<FrameKey, CacheEntry>,
}

impl FrameCache {
    pub fn new(capacity: usize, max_bytes: usize) -> Self {
        Self {
            capacity,
            max_bytes,
            used_bytes: 0,
            clock: 0,
            entries: HashMap::new(),
        }
    }

    pub fn get(&mut self, key: &FrameKey) -> Option<Arc<FrameData>> {
        let entry = self.entries.get_mut(key)?;
        self.clock = self.clock.wrapping_add(1);
        entry.last_used = self.clock;
        Some(entry.data.clone())
    }

    #[cfg(test)]
    pub fn contains(&self, key: &FrameKey) -> bool {
        self.entries.contains_key(key)
    }

    pub fn insert(&mut self, key: FrameKey, data: Arc<FrameData>) {
        if let Some(old) = self.entries.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(old.data.byte_len());
        }
        let len = data.byte_len();
        self.clock = self.clock.wrapping_add(1);
        self.entries.insert(
            key,
            CacheEntry {
                data,
                last_used: self.clock,
            },
        );
        self.used_bytes += len;
        self.evict();
    }

    fn evict(&mut self) {
        while self.entries.len() > self.capacity || self.used_bytes > self.max_bytes {
            let Some(victim) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| *key)
            else {
                break;
            };
            if let Some(entry) = self.entries.remove(&victim) {
                self.used_bytes = self.used_bytes.saturating_sub(entry.data.byte_len());
            }
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.used_bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(asset: Uuid, frame_index: u64) -> FrameKey {
        FrameKey {
            asset_id: asset,
            frame_index,
        }
    }

    fn frame(width: u32, height: u32) -> Arc<FrameData> {
        Arc::new(FrameData {
            width,
            height,
            bgra: vec![0; FrameData::frame_bytes(width, height)],
        })
    }

    #[test]
    fn evicts_least_recently_used_when_over_capacity() {
        let asset = Uuid::new_v4();
        let mut cache = FrameCache::new(2, usize::MAX);
        cache.insert(key(asset, 0), frame(2, 2));
        cache.insert(key(asset, 1), frame(2, 2));
        // 访问 0 使其成为最近使用，插入 2 应淘汰 1
        assert!(cache.get(&key(asset, 0)).is_some());
        cache.insert(key(asset, 2), frame(2, 2));
        assert_eq!(cache.len(), 2);
        assert!(cache.contains(&key(asset, 0)));
        assert!(!cache.contains(&key(asset, 1)));
        assert!(cache.contains(&key(asset, 2)));
    }

    #[test]
    fn enforces_byte_budget() {
        let asset = Uuid::new_v4();
        // 每帧 4x4x4 = 64 字节，预算 128 字节最多保留 2 帧
        let mut cache = FrameCache::new(16, 128);
        for i in 0..4 {
            cache.insert(key(asset, i), frame(4, 4));
        }
        assert_eq!(cache.len(), 2);
        assert!(cache.used_bytes() <= 128);
        assert!(cache.contains(&key(asset, 2)));
        assert!(cache.contains(&key(asset, 3)));
    }

    #[test]
    fn replacing_key_updates_byte_accounting() {
        let asset = Uuid::new_v4();
        let mut cache = FrameCache::new(4, usize::MAX);
        cache.insert(key(asset, 0), frame(2, 2));
        assert_eq!(cache.used_bytes(), 16);
        cache.insert(key(asset, 0), frame(4, 4));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.used_bytes(), 64);
        cache.clear();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.used_bytes(), 0);
    }
}
