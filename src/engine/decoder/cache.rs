//! 解码帧缓存（容量受限的 LRU）。
//!
//! 缓存键包含素材路径、输出帧率与绝对帧序号：即使同一素材被多个片段以
//! 不同入点引用，也能命中正确的帧。容量按「像素字节数」而不是帧数限制，
//! 分辨率变化时内存占用仍然可控。

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use gpui::RenderImage;

use crate::engine::decoder::MAX_CACHE_BYTES;

/// 一帧缓存的键。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FrameKey {
    /// 源素材路径。
    pub asset: PathBuf,
    /// 输出帧率（千分之一单位），项目帧率变化后不会误用旧帧。
    pub fps_milli: u32,
    /// 绝对帧序号（从素材起点算起）。
    pub frame_index: i64,
}

impl FrameKey {
    /// 构造缓存键。
    pub fn new(asset: PathBuf, fps_milli: u32, frame_index: i64) -> Self {
        Self {
            asset,
            fps_milli,
            frame_index,
        }
    }
}

struct Entry {
    image: Arc<RenderImage>,
    bytes: usize,
    /// 产出该帧的加速方式 id（`None` 表示 CPU 软解）。
    accel: Option<String>,
}

/// 缓存命中返回的帧。
pub struct CachedFrame {
    pub image: Arc<RenderImage>,
    pub accel: Option<String>,
}

/// 容量受限的帧缓存。
pub struct FrameCache {
    capacity_bytes: usize,
    used_bytes: usize,
    entries: HashMap<FrameKey, Entry>,
    /// 由旧到新的访问顺序，队首是最久未使用的键。
    order: VecDeque<FrameKey>,
}

impl Default for FrameCache {
    fn default() -> Self {
        Self::new(MAX_CACHE_BYTES)
    }
}

impl FrameCache {
    /// 按字节容量创建缓存。
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity_bytes: capacity_bytes.max(1),
            used_bytes: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// 读取一帧（命中时刷新其最近使用位置）。
    pub fn get(&mut self, key: &FrameKey) -> Option<CachedFrame> {
        let entry = self.entries.get(key)?;
        let cached = CachedFrame {
            image: entry.image.clone(),
            accel: entry.accel.clone(),
        };
        self.touch(key);
        Some(cached)
    }

    /// 写入一帧，必要时淘汰最久未使用的帧。
    pub fn insert(
        &mut self,
        key: FrameKey,
        image: Arc<RenderImage>,
        bytes: usize,
        accel: Option<String>,
    ) {
        let bytes = bytes.max(1);
        if let Some(previous) = self.entries.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(previous.bytes);
        }
        self.used_bytes = self.used_bytes.saturating_add(bytes);
        self.entries.insert(
            key.clone(),
            Entry {
                image,
                bytes,
                accel,
            },
        );
        self.order.push_back(key);
        self.evict();
    }

    /// 已占用字节数。
    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// 缓存帧数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn touch(&mut self, key: &FrameKey) {
        self.order.retain(|item| item != key);
        self.order.push_back(key.clone());
    }

    fn evict(&mut self) {
        // 至少保留一帧：单帧就超过容量时也要能显示当前画面。
        while self.used_bytes > self.capacity_bytes && self.entries.len() > 1 {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(entry) = self.entries.remove(&oldest) {
                self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
            }
        }
        self.compact_order();
    }

    fn compact_order(&mut self) {
        // 顺序队列长度控制在条目数的两倍以内，避免长期运行后无限增长。
        let limit = self.entries.len().saturating_mul(2).max(8);
        if self.order.len() > limit {
            self.order.retain(|key| self.entries.contains_key(key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::RenderImage;
    use image::{Frame, RgbaImage};

    fn dummy(bytes: usize) -> (Arc<RenderImage>, usize) {
        let pixels = vec![7u8; bytes];
        let buffer = RgbaImage::from_raw(2, 2, pixels).expect("尺寸匹配");
        (Arc::new(RenderImage::new(vec![Frame::new(buffer)])), bytes)
    }

    fn key(index: i64) -> FrameKey {
        FrameKey::new(PathBuf::from(r"D:\素材\测试.mp4"), 30_000, index)
    }

    #[test]
    fn evicts_least_recently_used() {
        let mut cache = FrameCache::new(300);
        for index in 0..3 {
            let (image, bytes) = dummy(100);
            cache.insert(key(index), image, bytes, Some("cuda".to_string()));
        }
        assert_eq!(cache.len(), 3);

        // 访问第 0 帧，使其成为最近使用；再插入会让第 1 帧被淘汰
        assert!(cache.get(&key(0)).is_some());
        let (image, bytes) = dummy(100);
        cache.insert(key(3), image, bytes, Some("cuda".to_string()));

        assert!(cache.get(&key(0)).is_some());
        assert!(cache.get(&key(1)).is_none(), "最久未使用的帧应被淘汰");
        assert!(cache.get(&key(2)).is_some());
        let cached = cache.get(&key(3)).expect("第 3 帧应存在");
        assert_eq!(
            cached.accel.as_deref(),
            Some("cuda"),
            "缓存需记录产帧的解码方式"
        );
        assert!(cache.used_bytes() <= 300);
    }

    #[test]
    fn keeps_single_oversized_frame() {
        let mut cache = FrameCache::new(10);
        let (image, bytes) = dummy(64);
        cache.insert(key(0), image, bytes, Some("cuda".to_string()));
        assert_eq!(cache.len(), 1, "单帧超过容量时必须保留当前画面");
        assert!(cache.get(&key(0)).is_some());
    }

    #[test]
    fn replacing_same_key_does_not_leak_bytes() {
        let mut cache = FrameCache::new(1_000);
        let (image, bytes) = dummy(100);
        cache.insert(key(0), image, bytes, Some("cuda".to_string()));
        let (image, bytes) = dummy(100);
        cache.insert(key(0), image, bytes, Some("cuda".to_string()));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.used_bytes(), 100);
    }
}
