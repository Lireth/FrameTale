//! 撤销 / 重做历史。
//!
//! 采用快照方式：每次状态变更前记录一份轻量快照（项目、媒体库、时间线）。
//! 本阶段的编辑操作规模很小，快照成本可以忽略。

use crate::media::model::MediaLibrary;
use crate::project::model::Project;
use crate::timeline::model::Timeline;

/// 可撤销的状态快照。
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub project: Project,
    pub media: MediaLibrary,
    pub timeline: Timeline,
}

/// 双栈历史。
#[derive(Debug)]
pub struct History {
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    limit: usize,
}

impl History {
    /// 新建历史栈。
    pub fn new(limit: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// 记录一次变更前的快照，并清空重做栈。
    pub fn record(&mut self, snapshot: Snapshot) {
        if self.undo_stack.len() >= self.limit {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
    }

    /// 丢弃最近一次记录。
    ///
    /// 用于「已经记录快照、但操作在真正修改前失败」的场景，
    /// 避免撤销栈里出现一次没有实际变化的空步骤。
    pub fn discard_last(&mut self) {
        self.undo_stack.pop();
    }

    /// 撤销，返回应当恢复的快照。
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let previous = self.undo_stack.pop()?;
        self.redo_stack.push(current);
        Some(previous)
    }

    /// 重做，返回应当恢复的快照。
    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(current);
        Some(next)
    }

    /// 是否可撤销。
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// 是否可重做。
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// 清空历史（新建 / 打开项目时调用）。
    pub fn clear(&mut self) {
        self.undo_stack.clear();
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
}
