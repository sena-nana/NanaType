use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry};
use std::sync::Arc;

use nanatype_model::{HistoryItem, LineId, SourceId};

use crate::core::Effects;
use crate::view::{HistoryRow, Reveal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalMessageKind {
    Text,
    SuperChat,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalMessageMeta {
    pub source: SourceId,
    pub room: String,
    pub id: String,
    pub kind: ExternalMessageKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExternalItem {
    pub item: HistoryItem,
    pub meta: Option<ExternalMessageMeta>,
}

impl ExternalItem {
    pub fn bare(item: HistoryItem) -> Self {
        Self { item, meta: None }
    }

    pub fn with_meta(item: HistoryItem, meta: ExternalMessageMeta) -> Self {
        Self {
            item,
            meta: Some(meta),
        }
    }
}

impl From<HistoryItem> for ExternalItem {
    fn from(item: HistoryItem) -> Self {
        Self::bare(item)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalDeleteScope {
    Any,
    TextOnly,
    SuperChatOnly,
}

impl ExternalDeleteScope {
    fn matches(self, kind: ExternalMessageKind) -> bool {
        match self {
            Self::Any => true,
            Self::TextOnly => kind == ExternalMessageKind::Text,
            Self::SuperChatOnly => kind == ExternalMessageKind::SuperChat,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalDelete {
    pub source: SourceId,
    pub room: Option<String>,
    pub scope: ExternalDeleteScope,
    pub ids: Vec<String>,
}

struct ExternalIndexEntry {
    row_key: u64,
    room: String,
    kind: ExternalMessageKind,
}

pub(crate) struct MessageFeed {
    pub history: VecDeque<Arc<HistoryRow>>,
    pub danmaku: VecDeque<Arc<HistoryRow>>,
    next_row: u64,
    pub separate: bool,
    pub cap: usize,
    by_id: HashMap<(SourceId, String), Vec<ExternalIndexEntry>>,
    by_row: HashMap<u64, (SourceId, String)>,
}

impl MessageFeed {
    pub fn new(cap: usize, separate: bool) -> Self {
        Self {
            history: VecDeque::new(),
            danmaku: VecDeque::new(),
            next_row: 1,
            separate,
            cap: cap.max(1),
            by_id: HashMap::new(),
            by_row: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn index_lens(&self) -> (usize, usize) {
        (self.by_row.len(), self.by_id.len())
    }

    #[cfg(test)]
    pub(crate) fn contains_row_index(&self, row_key: u64) -> bool {
        self.by_row.contains_key(&row_key)
    }

    fn take_key(&mut self) -> u64 {
        let key = self.next_row;
        self.next_row += 1;
        key
    }

    fn index_external(&mut self, row_key: u64, meta: ExternalMessageMeta) {
        let key = (meta.source, meta.id);
        let entry = ExternalIndexEntry {
            row_key,
            room: meta.room,
            kind: meta.kind,
        };
        self.by_row.insert(row_key, key.clone());
        self.by_id.entry(key).or_default().push(entry);
    }

    pub fn push_history(&mut self, item: HistoryItem, reveal: Option<Reveal>, fx: &mut Effects) {
        self.push_history_keyed(item, reveal, fx);
    }

    fn push_history_keyed(
        &mut self,
        item: HistoryItem,
        reveal: Option<Reveal>,
        fx: &mut Effects,
    ) -> u64 {
        let key = self.take_key();
        self.history
            .push_back(Arc::new(HistoryRow { key, item, reveal }));
        cap_rows(
            &mut self.history,
            self.cap,
            &mut self.by_id,
            &mut self.by_row,
        );
        fx.history_changed = true;
        key
    }

    pub fn push_external(&mut self, entry: ExternalItem, fx: &mut Effects) {
        let ExternalItem { item, meta } = entry;
        let is_local = item.source.is_local();
        let row_key = if self.separate {
            let key = self.take_key();
            self.danmaku.push_back(Arc::new(HistoryRow {
                key,
                item,
                reveal: None,
            }));
            cap_rows(
                &mut self.danmaku,
                self.cap,
                &mut self.by_id,
                &mut self.by_row,
            );
            fx.danmaku_changed = true;
            key
        } else {
            self.push_history_keyed(item, None, fx)
        };
        if !is_local && let Some(meta) = meta {
            self.index_external(row_key, meta);
        }
    }

    pub fn push_external_batch(&mut self, items: Vec<ExternalItem>, fx: &mut Effects) {
        for item in items {
            self.push_external(item, fx);
        }
    }

    pub fn follow_row(&mut self, id: LineId, reveal: Reveal, fx: &mut Effects) {
        if let Some(row) = self
            .history
            .iter_mut()
            .rev()
            .find(|r| r.item.line == Some(id))
            && row.reveal.is_some()
        {
            // Paging clears the display, but history keeps the whole line.
            Arc::make_mut(row).reveal = Some(Reveal {
                visible_from: 0,
                ..reveal
            });
            fx.history_changed = true;
        }
    }

    pub fn complete_row(&mut self, id: LineId, fx: &mut Effects) {
        let Some(row) = self
            .history
            .iter_mut()
            .rev()
            .find(|r| r.item.line == Some(id))
        else {
            return;
        };
        let Some(reveal) = row.reveal.clone() else {
            return;
        };
        let units = row.doc().unit_count() as u32;
        if reveal.is_full(units) {
            return;
        }
        // Let the running animation finish; nothing stays hidden any more.
        Arc::make_mut(row).reveal = reveal.segment.is_some().then_some(Reveal {
            visible_from: 0,
            hidden_from: units,
            ..reveal
        });
        fx.history_changed = true;
    }

    pub fn delete_external(&mut self, req: &ExternalDelete, fx: &mut Effects) {
        if req.ids.is_empty() {
            return;
        }
        let mut drop_keys = HashSet::new();
        for id in &req.ids {
            if let Entry::Occupied(mut slot) = self.by_id.entry((req.source.clone(), id.clone())) {
                slot.get_mut().retain(|entry| {
                    let matched = req.room.as_deref().is_none_or(|r| entry.room == r)
                        && req.scope.matches(entry.kind);
                    if matched {
                        self.by_row.remove(&entry.row_key);
                        drop_keys.insert(entry.row_key);
                        false
                    } else {
                        true
                    }
                });
                if slot.get().is_empty() {
                    slot.remove();
                }
            }
        }
        if drop_keys.is_empty() {
            return;
        }
        if retain_non_local(&mut self.history, &drop_keys) {
            fx.history_changed = true;
        }
        if retain_non_local(&mut self.danmaku, &drop_keys) {
            fx.danmaku_changed = true;
        }
    }

    pub fn clear_history(&mut self, fx: &mut Effects) {
        if !self.history.is_empty() {
            for row in &self.history {
                retire_row_index(row.key, &mut self.by_id, &mut self.by_row);
            }
            self.history.clear();
            fx.history_changed = true;
        }
    }

    pub fn clear_danmaku(&mut self, fx: &mut Effects) {
        if !self.danmaku.is_empty() {
            for row in &self.danmaku {
                retire_row_index(row.key, &mut self.by_id, &mut self.by_row);
            }
            self.danmaku.clear();
            fx.danmaku_changed = true;
        }
    }

    pub fn reconfigure(&mut self, cap: usize, separate: bool, fx: &mut Effects) {
        let cap = cap.max(1);
        let was_separate = self.separate;
        self.cap = cap;
        self.separate = separate;
        if !was_separate && separate {
            let mut kept = VecDeque::with_capacity(self.history.len());
            let mut moved = Vec::new();
            for row in self.history.drain(..) {
                if row.item.source.is_local() {
                    kept.push_back(row);
                } else {
                    moved.push(row);
                }
            }
            self.history = kept;
            if !moved.is_empty() {
                self.danmaku.extend(moved);
                self.danmaku.make_contiguous().sort_by_key(|r| r.key);
                fx.history_changed = true;
                fx.danmaku_changed = true;
            }
        } else if was_separate && !separate && !self.danmaku.is_empty() {
            let moved = std::mem::take(&mut self.danmaku);
            fx.danmaku_changed = true;
            self.history.extend(moved);
            self.history.make_contiguous().sort_by_key(|r| r.key);
            fx.history_changed = true;
        }
        if cap_rows(&mut self.history, cap, &mut self.by_id, &mut self.by_row) {
            fx.history_changed = true;
        }
        if cap_rows(&mut self.danmaku, cap, &mut self.by_id, &mut self.by_row) {
            fx.danmaku_changed = true;
        }
    }
}

fn retire_row_index(
    row_key: u64,
    by_id: &mut HashMap<(SourceId, String), Vec<ExternalIndexEntry>>,
    by_row: &mut HashMap<u64, (SourceId, String)>,
) {
    if let Some(key) = by_row.remove(&row_key)
        && let Entry::Occupied(mut slot) = by_id.entry(key)
    {
        slot.get_mut().retain(|e| e.row_key != row_key);
        if slot.get().is_empty() {
            slot.remove();
        }
    }
}

fn cap_rows(
    rows: &mut VecDeque<Arc<HistoryRow>>,
    cap: usize,
    by_id: &mut HashMap<(SourceId, String), Vec<ExternalIndexEntry>>,
    by_row: &mut HashMap<u64, (SourceId, String)>,
) -> bool {
    let mut trimmed = false;
    while rows.len() > cap {
        if let Some(evicted) = rows.pop_front() {
            retire_row_index(evicted.key, by_id, by_row);
        }
        trimmed = true;
    }
    trimmed
}

fn retain_non_local(rows: &mut VecDeque<Arc<HistoryRow>>, drop_keys: &HashSet<u64>) -> bool {
    let before = rows.len();
    rows.retain(|row| row.item.source.is_local() || !drop_keys.contains(&row.key));
    rows.len() != before
}
