//! Keep the last settled document unchanged while the pointer is down.
//! Release includes final snapping; a round trip preserves the redo branch.
use std::collections::VecDeque;

const LIMIT: usize = 64;

pub(crate) struct History<T> {
    past: VecDeque<T>,
    current: T,
    future: Vec<T>,
    clean: T,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new(initial: &T) -> Self {
        Self {
            past: VecDeque::new(),
            current: initial.clone(),
            future: Vec::new(),
            clean: initial.clone(),
        }
    }

    pub fn dirty(&self, live: &T) -> bool {
        self.clean != *live
    }
    pub fn mark_saved(&mut self) {
        self.clean.clone_from(&self.current);
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn observe(&mut self, live: &T, dragging: bool) -> bool {
        if dragging || *live == self.current {
            return false;
        }
        if self.past.len() == LIMIT {
            self.past.pop_front();
        }
        self.past
            .push_back(std::mem::replace(&mut self.current, live.clone()));
        self.future.clear();
        true
    }

    pub fn undo(&mut self) -> Option<T> {
        let prior = self.past.pop_back()?;
        self.future
            .push(std::mem::replace(&mut self.current, prior));
        Some(self.current.clone())
    }
    pub fn redo(&mut self) -> Option<T> {
        let next = self.future.pop()?;
        self.past
            .push_back(std::mem::replace(&mut self.current, next));
        Some(self.current.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_includes_release_snap_and_preserves_noop_redo() {
        let mut h = History::new(&0);
        for n in 1..100 {
            assert!(!h.observe(&n, true));
        }
        assert!(h.dirty(&99));
        assert!(h.observe(&100, false));
        assert_eq!(h.undo(), Some(0));
        assert_eq!(h.undo(), None);
        h.observe(&8, true);
        assert!(!h.observe(&0, false));
        assert_eq!(h.redo(), Some(100));
    }
    #[test]
    fn save_point_survives_navigation_but_edits_fork() {
        let mut h = History::new(&0);
        h.observe(&1, false);
        h.mark_saved();
        let prior = h.undo().unwrap();
        assert!(h.dirty(&prior));
        let restored = h.redo().unwrap();
        assert!(!h.dirty(&restored));
        h.undo();
        h.observe(&2, false);
        assert!(!h.can_redo());
    }
    #[test]
    fn bounded_and_reset_on_replacement() {
        let mut h = History::new(&0);
        for i in 1..=LIMIT + 5 {
            h.observe(&i, false);
        }
        for i in (5..LIMIT + 5).rev() {
            assert_eq!(h.undo(), Some(i));
        }
        assert!(!h.can_undo());
        h = History::new(&42);
        assert!(!h.dirty(&42) && !h.can_redo() && !h.can_undo());
    }
}
