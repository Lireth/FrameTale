//! 基于快照的撤销/重做历史。
//!
//! 每次对项目的修改都会先把修改前的 `Project` 快照压入撤销栈，
//! 并清空重做栈。快照数量有上限，避免长时间编辑占用过多内存。

#[derive(Clone, Debug)]
pub struct History<T> {
    undo_stack: Vec<T>,
    redo_stack: Vec<T>,
    limit: usize,
}

impl<T> History<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// 记录一次修改前的快照，并清空重做栈。
    pub fn record(&mut self, snapshot_before_change: T) {
        if self.undo_stack.len() >= self.limit {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot_before_change);
        self.redo_stack.clear();
    }

    /// 撤销：把当前状态压入重做栈并恢复上一个快照。
    pub fn undo(&mut self, current: &mut T) -> bool {
        match self.undo_stack.pop() {
            Some(previous) => {
                let current = std::mem::replace(current, previous);
                self.redo_stack.push(current);
                true
            }
            None => false,
        }
    }

    /// 重做：把当前状态压入撤销栈并恢复被撤销的快照。
    pub fn redo(&mut self, current: &mut T) -> bool {
        match self.redo_stack.pop() {
            Some(next) => {
                let current = std::mem::replace(current, next);
                self.undo_stack.push(current);
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[allow(dead_code)]
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    #[allow(dead_code)]
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self::new(64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_roundtrip() {
        let mut history: History<i32> = History::new(8);
        let mut current = 1;
        history.record(current);
        current = 2;
        history.record(current);
        current = 3;

        assert!(history.can_undo());
        assert!(history.undo(&mut current));
        assert_eq!(current, 2);
        assert!(history.undo(&mut current));
        assert_eq!(current, 1);
        assert!(!history.undo(&mut current));

        assert!(history.redo(&mut current));
        assert_eq!(current, 2);
        assert!(history.redo(&mut current));
        assert_eq!(current, 3);
        assert!(!history.redo(&mut current));
    }

    #[test]
    fn record_clears_redo_and_respects_limit() {
        let mut history: History<i32> = History::new(2);
        let mut current = 0;
        history.record(0);
        current = 1;
        history.record(1);
        current = 2;
        history.record(2);
        current = 3;
        assert_eq!(history.undo_len(), 2);

        history.undo(&mut current);
        assert_eq!(current, 2);
        assert!(history.can_redo());

        history.record(current);
        assert!(!history.can_redo());
    }
}
