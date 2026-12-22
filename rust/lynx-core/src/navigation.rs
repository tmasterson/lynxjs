// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<T> {
    entries: Vec<T>,
    current: usize,
}

impl<T> History<T> {
    pub fn new(initial: T) -> Self {
        Self {
            entries: vec![initial],
            current: 0,
        }
    }

    pub fn current(&self) -> &T {
        &self.entries[self.current]
    }

    pub fn current_mut(&mut self) -> &mut T {
        &mut self.entries[self.current]
    }

    pub fn push(&mut self, entry: T) {
        self.entries.truncate(self.current + 1);
        self.entries.push(entry);
        self.current = self.entries.len() - 1;
    }

    pub fn replace_current(&mut self, entry: T) {
        self.entries[self.current] = entry;
    }

    pub fn back(&mut self) -> Option<&T> {
        if self.current == 0 {
            return None;
        }
        self.current -= 1;
        Some(self.current())
    }

    pub fn forward(&mut self) -> Option<&T> {
        if self.current + 1 == self.entries.len() {
            return None;
        }
        self.current += 1;
        Some(self.current())
    }
}

#[cfg(test)]
mod tests {
    use super::History;

    #[test]
    fn following_after_back_replaces_forward_history() {
        let mut history = History::new("one");
        history.push("two");
        history.push("three");

        assert_eq!(history.back(), Some(&"two"));
        history.push("replacement");

        assert_eq!(history.current(), &"replacement");
        assert_eq!(history.forward(), None);
    }

    #[test]
    fn replacing_current_entry_preserves_history_position() {
        let mut history = History::new("one");
        history.push("two");
        history.replace_current("two-reloaded");

        assert_eq!(history.current(), &"two-reloaded");
        assert_eq!(history.back(), Some(&"one"));
    }
}
