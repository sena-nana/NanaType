use std::collections::VecDeque;

use nanatype_model::Line;
use serde::{Deserialize, Serialize};

/// What sending a line does while another is still on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueuePolicy {
    /// The new line replaces the current one immediately.
    #[default]
    Replace,
    /// The current line finishes its reveal at once, then the new one starts.
    FinishThenNext,
    /// Wait until the current line is done (and its auto-advance or the
    /// continue key), then start the new one.
    Queue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum QueueDecision<T = Line> {
    StartNow(T),
    /// Fast-forward the current line, then start this one.
    FinishCurrentThenStart(T),
    Enqueued {
        position: usize,
    },
}

#[derive(Debug)]
pub struct LineQueue<T = Line> {
    pending: VecDeque<T>,
    pub policy: QueuePolicy,
}

impl<T> Default for LineQueue<T> {
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            policy: QueuePolicy::default(),
        }
    }
}

impl<T> LineQueue<T> {
    pub fn new(policy: QueuePolicy) -> Self {
        Self {
            pending: VecDeque::new(),
            policy,
        }
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }

    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, T> {
        self.pending.iter()
    }

    /// `busy` is whether a line is still revealing or gated.
    pub fn submit(&mut self, line: T, busy: bool) -> QueueDecision<T> {
        if !busy && self.pending.is_empty() {
            return QueueDecision::StartNow(line);
        }
        match self.policy {
            QueuePolicy::Replace => {
                self.pending.clear();
                QueueDecision::StartNow(line)
            }
            QueuePolicy::FinishThenNext => {
                self.pending.clear();
                QueueDecision::FinishCurrentThenStart(line)
            }
            QueuePolicy::Queue => {
                self.pending.push_back(line);
                QueueDecision::Enqueued {
                    position: self.pending.len(),
                }
            }
        }
    }

    /// The next line, when the current one is done and allowed to move on.
    pub fn pop_next(&mut self) -> Option<T> {
        self.pending.pop_front()
    }
}
