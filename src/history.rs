//! Undo and redo, by snapshots of the project.
//!
//! The interface edits the project directly; once per frame, when no drag is in
//! progress, [`History::track`] notices a change and records the state before it. A knob
//! drag is therefore one undo step, not one per frame.

use crate::model::Project;

const LIMIT: usize = 200;

pub struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
    /// The project as of the last recorded step.
    committed: Project,
}

impl History {
    pub fn new(project: &Project) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            committed: project.clone(),
        }
    }

    /// Starts over (new or opened project).
    pub fn reset(&mut self, project: &Project) {
        *self = Self::new(project);
    }

    /// Records an edit if the project changed. `settled` is false while the pointer is
    /// held down (the edit isn't finished).
    pub fn track(&mut self, project: &Project, settled: bool) {
        if !settled || self.committed.same_content(project) {
            self.committed.view = project.view.clone();
            return;
        }
        let before = std::mem::replace(&mut self.committed, project.clone());
        self.undo.push(before);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Restores the previous state. The selection and play mode stay as they are.
    pub fn undo(&mut self, project: &mut Project) -> bool {
        self.track(project, true);
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.committed, previous);
        self.redo.push(current);
        restore(project, &self.committed);
        true
    }

    pub fn redo(&mut self, project: &mut Project) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.committed, next);
        self.undo.push(current);
        restore(project, &self.committed);
        true
    }
}

fn restore(project: &mut Project, from: &Project) {
    let view = project.view.clone();
    *project = from.clone();
    project.view = view;
    project.sanitize(); // the kept selection may point past the restored patterns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_follow_settled_edits() {
        let mut p = Project::starter();
        let mut h = History::new(&p);
        p.bpm = 100.0;
        h.track(&p, false); // still dragging
        p.bpm = 110.0;
        h.track(&p, true);
        p.swing = 0.5;
        h.track(&p, true);

        assert!(h.undo(&mut p));
        assert_eq!((p.bpm, p.swing), (110.0, 0.0));
        assert!(h.undo(&mut p));
        assert_eq!(p.bpm, 130.0);
        assert!(!h.undo(&mut p));
        assert!(h.redo(&mut p));
        assert_eq!(p.bpm, 110.0);

        p.bpm = 90.0; // a new edit drops the redo branch
        h.track(&p, true);
        assert!(!h.can_redo());
    }

    #[test]
    fn selection_changes_are_not_undo_steps() {
        let mut p = Project::starter();
        p.add_pattern();
        let mut h = History::new(&p);
        p.view.current_pattern = 0;
        h.track(&p, true);
        assert!(!h.can_undo());
    }

    #[test]
    fn an_unrecorded_edit_is_undone_too() {
        let mut p = Project::starter();
        let mut h = History::new(&p);
        p.bpm = 99.0; // undo before the frame's track()
        assert!(h.undo(&mut p));
        assert_eq!(p.bpm, 130.0);
    }
}
