//! The prefix a child may inherit ends between complete tool groups.
use std::{collections::HashSet, hash::Hash};

#[derive(Default)]
pub(crate) struct Prefix<T> {
    through: u32,
    pending: HashSet<T>,
}

impl<T: Eq + Hash> Prefix<T> {
    pub(crate) fn called(&mut self, id: T) {
        self.pending.insert(id);
    }

    pub(crate) fn resolved(&mut self, id: &T) {
        self.pending.remove(id);
    }

    pub(crate) fn finish_row(&mut self, position: u32, interrupted: bool) {
        if !interrupted && self.pending.is_empty() {
            self.through = position;
        }
    }

    pub(crate) fn through(&self) -> u32 {
        self.through
    }
}
