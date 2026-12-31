/// Bounded Undo/Redo stack for the Transcript Editor.
#[derive(Debug, Default)]
pub struct EditorHistory {
    undo_stack: Vec<String>,
    redo_stack: Vec<String>,
    max_depth: usize,
}

impl EditorHistory {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(10),
        }
    }

    pub fn push_snapshot(&mut self, text: String) {
        if self.undo_stack.last().map(String::as_str) == Some(text.as_str()) {
            return;
        }
        if self.undo_stack.len() >= self.max_depth {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(text);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, current: String) -> Option<String> {
        let prev = self.undo_stack.pop()?;
        self.redo_stack.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: String) -> Option<String> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(current);
        Some(next)
    }
}
