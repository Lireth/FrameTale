//! 撤销 / 重做历史。
//!
//! 采用快照方式：每次状态变更前记录一份快照（项目、媒体库、时间线）。
//! 快照是纯内存克隆，因此除了步数上限，还按「估算字节数」设了内存预算：
//! 时间线片段很多时，早期快照会被提前淘汰，避免长时间编辑把内存吃满。

use std::collections::VecDeque;

use crate::media::model::MediaLibrary;
use crate::project::model::Project;
use crate::timeline::model::Timeline;

/// 历史内存预算（48MB）。
pub const MAX_HISTORY_BYTES: usize = 48 * 1024 * 1024;
/// 无论预算如何，至少保留的可撤销步数。
pub const MIN_KEPT_STEPS: usize = 8;

/// 可撤销的状态快照。
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub project: Project,
    pub media: MediaLibrary,
    pub timeline: Timeline,
}

impl Snapshot {
    /// 估算快照占用的堆内存（字节）。
    ///
    /// 只用于内存预算判断，不需要精确：片段与素材的字符串、UUID 与数值字段
    /// 各自按固定上限估算，误差在可接受范围内。
    pub fn estimated_bytes(&self) -> usize {
        let clips: usize = self
            .timeline
            .tracks
            .iter()
            .map(|track| track.clips.len())
            .sum();
        let assets = self.media.assets.len();
        let tracks = self.timeline.tracks.len();
        clips * 200 + assets * 320 + tracks * 120 + 4 * 1024
    }
}

#[derive(Debug)]
struct Entry {
    snapshot: Snapshot,
    bytes: usize,
}

/// 双栈历史。
#[derive(Debug)]
pub struct History {
    undo_stack: VecDeque<Entry>,
    redo_stack: VecDeque<Entry>,
    limit: usize,
    max_bytes: usize,
    used_bytes: usize,
}

impl History {
    /// 新建历史栈。
    pub fn new(limit: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            limit: limit.max(1),
            max_bytes: MAX_HISTORY_BYTES,
            used_bytes: 0,
        }
    }

    /// 记录一次变更前的快照，并清空重做栈。
    pub fn record(&mut self, snapshot: Snapshot) {
        // 先清空重做栈：一次新的修改会让原有重做分支失效。
        self.clear_redo();
        self.push_undo(snapshot);
    }

    /// 丢弃最近一次记录。
    ///
    /// 用于「已经记录快照、但操作在真正修改前失败」的场景，
    /// 避免撤销栈里出现一次没有实际变化的空步骤。
    pub fn discard_last(&mut self) {
        if let Some(entry) = self.undo_stack.pop_back() {
            self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        }
    }

    /// 撤销，返回应当恢复的快照。
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let entry = self.undo_stack.pop_back()?;
        self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        self.push_redo(current);
        Some(entry.snapshot)
    }

    /// 重做，返回应当恢复的快照。
    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let entry = self.redo_stack.pop_back()?;
        self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        let snapshot = entry.snapshot;
        self.push_undo(current);
        Some(snapshot)
    }

    /// 是否可撤销。
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// 是否可重做。
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// 可撤销步数（供调试与内存展示）。
    #[allow(dead_code)]
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// 估算当前历史占用的内存（字节）。
    #[allow(dead_code)]
    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// 清空历史（新建 / 打开项目时调用）。
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.used_bytes = 0;
    }

    fn push_undo(&mut self, snapshot: Snapshot) {
        let bytes = snapshot.estimated_bytes();
        self.used_bytes += bytes;
        self.undo_stack.push_back(Entry { snapshot, bytes });
        while self.undo_stack.len() > self.limit {
            self.drop_front_undo();
        }
        while self.used_bytes > self.max_bytes && self.undo_stack.len() > MIN_KEPT_STEPS {
            self.drop_front_undo();
        }
    }

    fn push_redo(&mut self, snapshot: Snapshot) {
        let bytes = snapshot.estimated_bytes();
        self.used_bytes += bytes;
        self.redo_stack.push_back(Entry { snapshot, bytes });
        // 重做栈同样受限，避免撤销几十次后内存翻倍。
        while self.redo_stack.len() > self.limit {
            if let Some(entry) = self.redo_stack.pop_front() {
                self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
            }
        }
    }

    fn drop_front_undo(&mut self) {
        if let Some(entry) = self.undo_stack.pop_front() {
            self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        }
    }

    fn clear_redo(&mut self) {
        let bytes: usize = self.redo_stack.iter().map(|entry| entry.bytes).sum();
        self.used_bytes = self.used_bytes.saturating_sub(bytes);
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot_with_name(name: &str) -> Snapshot {
        Snapshot {
            project: Project::new(name),
            media: MediaLibrary::new(),
            timeline: Timeline::new_default(),
        }
    }

    #[test]
    fn undo_and_redo_roundtrip() {
        let mut history = History::new(16);
        assert!(!history.can_undo());

        let first = snapshot_with_name("第一次");
        history.record(first.clone());
        assert!(history.can_undo());

        let current = snapshot_with_name("当前");
        let restored = history.undo(current.clone()).expect("应当可以撤销");
        assert_eq!(restored.project.name, "第一次");
        assert!(history.can_redo());

        let redone = history.redo(restored).expect("应当可以重做");
        assert_eq!(redone.project.name, "当前");
    }

    #[test]
    fn record_clears_redo() {
        let mut history = History::new(4);
        history.record(snapshot_with_name("a"));
        let current = snapshot_with_name("b");
        let restored = history.undo(current).unwrap();
        assert!(history.can_redo());
        history.record(restored);
        assert!(!history.can_redo());
    }

    #[test]
    fn memory_budget_evicts_oldest_but_keeps_minimum() {
        let mut history = History::new(64);
        history.max_bytes = 150 * 1024;

        let mut timeline = Timeline::new_default();
        let mut clip = crate::timeline::model::Clip::new(
            "片段",
            crate::media::model::MediaKind::Video,
            0,
            1_000,
            None,
            false,
        );
        for index in 0..40 {
            clip.id = uuid::Uuid::new_v4();
            clip.start_ms = index as i64 * 1_000;
            timeline.tracks[1].clips.push(clip.clone());
        }

        for _ in 0..60 {
            let mut snapshot = snapshot_with_name("大项目");
            snapshot.timeline = timeline.clone();
            history.record(snapshot);
        }

        assert!(
            history.used_bytes() <= 150 * 1024,
            "内存预算应生效，实际 {} 字节",
            history.used_bytes()
        );
        assert!(history.undo_depth() >= MIN_KEPT_STEPS);
        assert!(
            history.undo_depth() < 60,
            "超出预算的早期快照应被淘汰，实际保留 {} 步",
            history.undo_depth()
        );
    }
}
