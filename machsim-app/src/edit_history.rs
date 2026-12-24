//! A bounded undo history with its redo stack.

use machsim_core::job::JobValues;

/// The undo history keeps at most this many steps.
pub const HISTORY_MAX: usize = 50;

/// The values before each edit, for Ctrl+Z, and the values undone, for Ctrl+Shift+Z (the job's, or the tool library's).
#[derive(Clone, Debug, PartialEq)]
pub struct History<T = JobValues> {
    undo: Vec<T>,
    redo: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> History<T> {
    /// An edit is made from `before`: it can be undone, and nothing is left to redo.
    pub fn record(&mut self, before: T) {
        self.undo.push(before);
        if self.undo.len() > HISTORY_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Takes back the last `record`, as when the server refused the edit.
    pub fn rollback(&mut self) {
        self.undo.pop();
    }

    /// The values before the last edit; `current` becomes redoable.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    /// The values the last undo took back; `current` becomes undoable.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    /// Forgets everything (another job was loaded).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Steps that can be undone.
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Steps that can be redone.
    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}
