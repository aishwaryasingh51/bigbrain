//! The chat input editor: a char-indexed text buffer with a cursor, readline
//! style word and line editing, wrapped multi-line layout, and a history of
//! sent messages. Pure data, no drawing, so every edit is unit-tested.

use crate::attachments::{ChipSpan, format_path};
use std::cell::Cell;
use std::path::PathBuf;
use unicode_width::UnicodeWidthChar;

/// Longest message accepted (chars).
pub const MAX_CHARS: usize = 20_000;
/// Sent messages remembered for Up/Down recall.
pub const HISTORY_MAX: usize = 50;

/// One display row of the wrapped text: a char range `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    pub end: usize,
    /// True when the row ends because the line was wrapped (not at a newline or the end).
    pub soft: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InputBuf {
    text: String,
    /// Cursor in chars.
    cursor: usize,
    history: Vec<String>,
    /// Index into `history` while recalling.
    browse: Option<usize>,
    /// What was being typed before recall started.
    draft: String,
    /// Real attachment chips saved alongside `draft`.
    draft_chips: Vec<ChipSpan>,
    /// `draft` holds the user's own text and has not been given back yet
    /// (it survives editing a recalled entry and recalling again).
    draft_kept: bool,
    /// First visible display row (kept by the renderer so the box scrolls smoothly).
    view_top: Cell<usize>,
    /// Real attachment chips in `text`, sorted and non-overlapping.
    chips: Vec<ChipSpan>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Punct,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

impl InputBuf {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn is_browsing(&self) -> bool {
        self.browse.is_some()
    }
    pub fn view_top(&self) -> usize {
        self.view_top.get()
    }
    pub fn set_view_top(&self, v: usize) {
        self.view_top.set(v);
    }
    pub fn chips(&self) -> &[ChipSpan] {
        &self.chips
    }

    fn chip_index_strictly_inside(&self, idx: usize) -> Option<usize> {
        self.chips.iter().position(|c| c.start < idx && idx < c.end)
    }

    fn chip_ending_at(&self, idx: usize) -> Option<usize> {
        self.chips.iter().position(|c| c.end == idx)
    }

    fn chip_starting_at(&self, idx: usize) -> Option<usize> {
        self.chips.iter().position(|c| c.start == idx)
    }

    fn shift_chips_from(&mut self, at: usize, delta: isize) {
        for c in &mut self.chips {
            if c.start >= at {
                c.start = (c.start as isize + delta).max(0) as usize;
                c.end = (c.end as isize + delta).max(0) as usize;
            }
        }
    }

    /// Insert a real attachment chip at the cursor (adding a trailing space if
    /// needed so adjacent chips stay separated). Returns false if at the cap.
    pub fn insert_chip(&mut self, label: &str, path: PathBuf, is_image: bool) -> bool {
        if let Some(ci) = self.chip_index_strictly_inside(self.cursor) {
            self.cursor = self.chips[ci].end;
        }
        let label_len = label.chars().count();
        if self.len() + label_len > MAX_CHARS {
            return false;
        }
        let start = self.cursor;
        let at = self.byte_at(start);
        self.text.insert_str(at, label);
        self.cursor += label_len;
        self.shift_chips_from(start, label_len as isize);
        let span = ChipSpan {
            start,
            end: start + label_len,
            path,
            is_image,
        };
        let pos = self
            .chips
            .binary_search_by_key(&start, |c| c.start)
            .unwrap_or_else(|e| e);
        self.chips.insert(pos, span);
        // Add a separating space if there is room.
        if self.len() < MAX_CHARS {
            let sp_at = self.byte_at(self.cursor);
            self.text.insert(sp_at, ' ');
            self.shift_chips_from(self.cursor, 1);
            self.cursor += 1;
        }
        self.edited();
        true
    }

    /// Return the input text with real chips expanded to their formatted paths.
    /// Hand-typed text like `[Image #1]` has no `ChipSpan` and stays untouched.
    pub fn expand_chips(&self) -> String {
        if self.chips.is_empty() {
            return self.text.clone();
        }
        let mut out = String::with_capacity(self.text.len());
        let mut pos = 0;
        for chip in &self.chips {
            let a = chip.start.min(self.len());
            let b = chip.end.min(self.len());
            if a > pos {
                out.push_str(&self.text[self.byte_at(pos)..self.byte_at(a)]);
            }
            out.push_str(&format_path(&chip.path));
            pos = b;
        }
        if pos < self.len() {
            out.push_str(&self.text[self.byte_at(pos)..]);
        }
        out
    }

    fn chars(&self) -> Vec<char> {
        self.text.chars().collect()
    }

    fn byte_at(&self, idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(idx)
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn edited(&mut self) {
        self.browse = None;
    }

    /// Replace everything (recall, tests); the cursor goes to the end.
    pub fn set(&mut self, s: &str) {
        self.text = s.chars().take(MAX_CHARS).collect();
        self.cursor = self.len();
        self.chips.clear();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.chips.clear();
        self.draft_chips.clear();
        self.draft_kept = false;
        self.edited();
    }

    /// Insert one char; false when the limit stops it.
    pub fn insert_char(&mut self, c: char) -> bool {
        if self.len() >= MAX_CHARS {
            return false;
        }
        if let Some(ci) = self.chip_index_strictly_inside(self.cursor) {
            self.cursor = self.chips[ci].end;
        }
        let at = self.byte_at(self.cursor);
        self.text.insert(at, c);
        self.shift_chips_from(self.cursor, 1);
        self.cursor += 1;
        self.edited();
        true
    }

    /// Insert text (a paste): newlines are kept, `\r\n` and `\r` become `\n`,
    /// tabs become a space and other control chars are dropped. Returns true
    /// when some of it was cut to stay within [`MAX_CHARS`].
    pub fn insert_str(&mut self, s: &str) -> bool {
        let mut clean: Vec<char> = Vec::with_capacity(s.len());
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '\r' => {
                    if it.peek() == Some(&'\n') {
                        it.next();
                    }
                    clean.push('\n');
                }
                '\n' => clean.push('\n'),
                '\t' => clean.push(' '),
                c if c.is_control() => {}
                c => clean.push(c),
            }
        }
        let room = MAX_CHARS.saturating_sub(self.len());
        let trimmed = clean.len() > room;
        let ins: String = clean.into_iter().take(room).collect();
        let n = ins.chars().count();
        if let Some(ci) = self.chip_index_strictly_inside(self.cursor) {
            self.cursor = self.chips[ci].end;
        }
        let at = self.byte_at(self.cursor);
        self.text.insert_str(at, &ins);
        self.shift_chips_from(self.cursor, n as isize);
        self.cursor += n;
        if n > 0 {
            self.edited();
        }
        trimmed
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        if let Some(ci) = self
            .chip_index_strictly_inside(self.cursor)
            .or_else(|| self.chip_ending_at(self.cursor))
        {
            let (a, b) = (self.chips[ci].start, self.chips[ci].end);
            self.remove_range(a, b);
            return;
        }
        self.cursor -= 1;
        let at = self.byte_at(self.cursor);
        self.text.remove(at);
        self.shift_chips_from(self.cursor + 1, -1);
        self.edited();
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.len() {
            return;
        }
        if let Some(ci) = self
            .chip_index_strictly_inside(self.cursor)
            .or_else(|| self.chip_starting_at(self.cursor))
        {
            let (a, b) = (self.chips[ci].start, self.chips[ci].end);
            self.remove_range(a, b);
            return;
        }
        let at = self.byte_at(self.cursor);
        self.text.remove(at);
        self.shift_chips_from(self.cursor + 1, -1);
        self.edited();
    }

    pub fn left(&mut self) {
        if let Some(ci) = self
            .chip_index_strictly_inside(self.cursor)
            .or_else(|| self.chip_ending_at(self.cursor))
        {
            self.cursor = self.chips[ci].start;
            return;
        }
        self.cursor = self.cursor.saturating_sub(1);
    }
    pub fn right(&mut self) {
        if let Some(ci) = self
            .chip_index_strictly_inside(self.cursor)
            .or_else(|| self.chip_starting_at(self.cursor))
        {
            self.cursor = self.chips[ci].end;
            return;
        }
        self.cursor = (self.cursor + 1).min(self.len());
    }

    /// Index of the start of the word before the cursor.
    fn word_start(&self) -> usize {
        let cs = self.chars();
        let mut i = self.cursor.min(cs.len());
        while i > 0 && class(cs[i - 1]) == Class::Space {
            i -= 1;
        }
        if i > 0 {
            let k = class(cs[i - 1]);
            while i > 0 && class(cs[i - 1]) == k {
                i -= 1;
            }
        }
        if let Some(ci) = self.chip_index_strictly_inside(i) {
            i = self.chips[ci].start;
        }
        i
    }

    /// Index just past the word after the cursor.
    fn word_end(&self) -> usize {
        let cs = self.chars();
        let mut i = self.cursor.min(cs.len());
        while i < cs.len() && class(cs[i]) == Class::Space {
            i += 1;
        }
        if i < cs.len() {
            let k = class(cs[i]);
            while i < cs.len() && class(cs[i]) == k {
                i += 1;
            }
        }
        if let Some(ci) = self.chip_index_strictly_inside(i) {
            i = self.chips[ci].end;
        }
        i
    }

    pub fn word_left(&mut self) {
        self.cursor = self.word_start();
    }
    pub fn word_right(&mut self) {
        self.cursor = self.word_end();
    }

    fn remove_range(&mut self, a: usize, b: usize) {
        if a >= b {
            return;
        }
        let mut lo = a;
        let mut hi = b;
        for c in &self.chips {
            if c.start < hi && c.end > lo {
                lo = lo.min(c.start);
                hi = hi.max(c.end);
            }
        }
        let removed = hi - lo;
        let (ba, bb) = (self.byte_at(lo), self.byte_at(hi));
        self.text.replace_range(ba..bb, "");
        self.chips.retain(|c| !(c.start < hi && c.end > lo));
        self.shift_chips_from(hi, -(removed as isize));
        self.cursor = lo;
        self.edited();
    }

    /// Ctrl+W / Alt+Backspace.
    pub fn delete_word_back(&mut self) {
        let a = self.word_start();
        self.remove_range(a, self.cursor);
    }

    /// Start of the logical line (up to the previous newline) holding the cursor.
    pub fn line_start(&self) -> usize {
        let cs = self.chars();
        let mut i = self.cursor.min(cs.len());
        while i > 0 && cs[i - 1] != '\n' {
            i -= 1;
        }
        i
    }

    pub fn line_end(&self) -> usize {
        let cs = self.chars();
        let mut i = self.cursor.min(cs.len());
        while i < cs.len() && cs[i] != '\n' {
            i += 1;
        }
        i
    }

    pub fn home(&mut self) {
        self.cursor = self.line_start();
    }
    pub fn end(&mut self) {
        self.cursor = self.line_end();
    }

    /// Ctrl+K: delete to the end of the line; at the end of a line, join the next one.
    pub fn kill_to_end(&mut self) {
        let e = self.line_end();
        if e == self.cursor {
            self.remove_range(self.cursor, (self.cursor + 1).min(self.len()));
        } else {
            self.remove_range(self.cursor, e);
        }
    }

    // -- wrapped layout -----------------------------------------------------

    /// Display rows at `width` columns. One column is kept free so the cursor
    /// can sit after the last char of a full row.
    pub fn rows(&self, width: usize) -> Vec<Row> {
        let cap = width.saturating_sub(1).max(1);
        let cs = self.chars();
        let mut rows = Vec::new();
        let mut start = 0;
        let mut used = 0;
        let mut i = 0;
        while i < cs.len() {
            let c = cs[i];
            if c == '\n' {
                rows.push(Row {
                    start,
                    end: i,
                    soft: false,
                });
                i += 1;
                start = i;
                used = 0;
                continue;
            }
            let w = c.width().unwrap_or(0);
            if used + w > cap && i > start {
                rows.push(Row {
                    start,
                    end: i,
                    soft: true,
                });
                start = i;
                used = 0;
            }
            used += w;
            i += 1;
        }
        rows.push(Row {
            start,
            end: cs.len(),
            soft: false,
        });
        rows
    }

    fn row_of(rows: &[Row], cursor: usize) -> usize {
        // Prefer the later row when the cursor sits on a soft wrap boundary.
        let mut found = 0;
        for (i, r) in rows.iter().enumerate() {
            if cursor >= r.start && cursor <= r.end {
                found = i;
                if !(cursor == r.end && r.soft) {
                    break;
                }
            }
        }
        found
    }

    fn col_in(&self, row: Row, upto: usize) -> usize {
        self.chars()[row.start..upto.clamp(row.start, row.end)]
            .iter()
            .map(|c| c.width().unwrap_or(0))
            .sum()
    }

    /// `(row, display column)` of the cursor at `width`.
    pub fn cursor_pos(&self, width: usize) -> (usize, usize) {
        let rows = self.rows(width);
        let r = Self::row_of(&rows, self.cursor);
        (r, self.col_in(rows[r], self.cursor))
    }

    /// Char index nearest to display `(row, col)` (clamped into the text).
    pub fn index_at(&self, width: usize, row: usize, col: usize) -> usize {
        let rows = self.rows(width);
        let r = rows[row.min(rows.len() - 1)];
        let cs = self.chars();
        let mut acc = 0;
        let idx = (|| {
            for (i, c) in cs.iter().enumerate().take(r.end).skip(r.start) {
                let w = c.width().unwrap_or(0);
                if col < acc + w.max(1) {
                    return i;
                }
                acc += w;
            }
            r.end
        })();
        if let Some(ci) = self.chip_index_strictly_inside(idx) {
            let c = &self.chips[ci];
            if idx - c.start <= c.end - idx {
                c.start
            } else {
                c.end
            }
        } else {
            idx
        }
    }

    pub fn set_cursor(&mut self, idx: usize) {
        self.cursor = idx.min(self.len());
    }

    /// Move one display row up keeping the column; false on the first row.
    pub fn move_up(&mut self, width: usize) -> bool {
        let rows = self.rows(width);
        let r = Self::row_of(&rows, self.cursor);
        if r == 0 {
            return false;
        }
        let col = self.col_in(rows[r], self.cursor);
        self.cursor = self.index_at(width, r - 1, col);
        true
    }

    /// Move one display row down keeping the column; false on the last row.
    pub fn move_down(&mut self, width: usize) -> bool {
        let rows = self.rows(width);
        let r = Self::row_of(&rows, self.cursor);
        if r + 1 >= rows.len() {
            return false;
        }
        let col = self.col_in(rows[r], self.cursor);
        self.cursor = self.index_at(width, r + 1, col);
        true
    }

    // -- history ------------------------------------------------------------

    /// Remember a sent message (consecutive duplicates collapse).
    pub fn remember(&mut self, sent: &str) {
        let s = sent.trim();
        if s.is_empty() {
            return;
        }
        if self.history.last().map(String::as_str) != Some(s) {
            self.history.push(s.to_string());
            if self.history.len() > HISTORY_MAX {
                self.history.remove(0);
            }
        }
        self.browse = None;
        self.draft_chips.clear();
        self.draft_kept = false;
    }

    pub fn has_history(&self) -> bool {
        !self.history.is_empty()
    }

    /// Recall the next older sent message; false when there is none.
    pub fn recall_older(&mut self) -> bool {
        let next = match self.browse {
            None if self.history.is_empty() => return false,
            None => {
                // Keep an earlier draft if an edited recalled entry is on screen.
                if !self.draft_kept {
                    self.draft = self.text.clone();
                    self.draft_chips = self.chips.clone();
                    self.draft_kept = true;
                }
                self.history.len() - 1
            }
            Some(0) => return false,
            Some(i) => i - 1,
        };
        self.browse = Some(next);
        let s = self.history[next].clone();
        self.set(&s);
        true
    }

    /// Recall the next newer message, or the draft after the newest; false
    /// when not recalling.
    pub fn recall_newer(&mut self) -> bool {
        let Some(i) = self.browse else {
            return false;
        };
        if i + 1 < self.history.len() {
            self.browse = Some(i + 1);
            let s = self.history[i + 1].clone();
            self.set(&s);
        } else {
            self.browse = None;
            self.draft_kept = false;
            let d = std::mem::take(&mut self.draft);
            let chips = std::mem::take(&mut self.draft_chips);
            self.set(&d);
            self.chips = chips;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(s: &str) -> InputBuf {
        let mut b = InputBuf::new();
        b.insert_str(s);
        b
    }

    #[test]
    fn word_jumps_skip_spaces_and_punctuation_runs() {
        let mut b = buf("git push --force origin");
        b.word_left();
        assert_eq!(b.cursor(), 17);
        b.word_left();
        assert_eq!(b.cursor(), 11);
        b.word_left();
        assert_eq!(b.cursor(), 9);
        b.set_cursor(0);
        b.word_right();
        assert_eq!(b.cursor(), 3);
        b.word_right();
        assert_eq!(b.cursor(), 8);
        b.set_cursor(23);
        b.word_right();
        assert_eq!(b.cursor(), 23);
    }

    #[test]
    fn ctrl_w_deletes_previous_word_only() {
        let mut b = buf("hello big  world");
        b.delete_word_back();
        assert_eq!(b.as_str(), "hello big  ");
        b.delete_word_back();
        assert_eq!(b.as_str(), "hello ");
        b.set_cursor(3);
        b.delete_word_back();
        assert_eq!(b.as_str(), "lo ");
        assert_eq!(b.cursor(), 0);
        b.delete_word_back();
        assert_eq!(b.as_str(), "lo ");
    }

    #[test]
    fn kill_to_end_stays_on_the_line_then_joins() {
        let mut b = buf("one\ntwo\nthree");
        b.set_cursor(6);
        b.kill_to_end();
        assert_eq!(b.as_str(), "one\ntw\nthree");
        b.kill_to_end();
        assert_eq!(b.as_str(), "one\ntwthree");
        b.set_cursor(11);
        b.kill_to_end();
        assert_eq!(b.as_str(), "one\ntwthree");
    }

    #[test]
    fn home_end_are_line_aware() {
        let mut b = buf("ab\ncd");
        b.home();
        assert_eq!(b.cursor(), 3);
        b.set_cursor(0);
        b.end();
        assert_eq!(b.cursor(), 2);
    }

    #[test]
    fn paste_keeps_newlines_normalises_and_trims_at_the_cap() {
        let mut b = InputBuf::new();
        assert!(!b.insert_str("a\r\nb\rc\x1b[31m\td"));
        assert_eq!(b.as_str(), "a\nb\nc[31m d");
        let mut b = InputBuf::new();
        let big = "x".repeat(MAX_CHARS + 50);
        assert!(b.insert_str(&big));
        assert_eq!(b.len(), MAX_CHARS);
        assert!(!b.insert_char('y'));
        assert!(b.insert_str("zz"));
        assert_eq!(b.len(), MAX_CHARS);
    }

    #[test]
    fn wrapping_cursor_and_clicks_are_width_aware() {
        let mut b = buf("abcdefghij");
        // Width 6 leaves 5 columns per row.
        let rows = b.rows(6);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].start, rows[0].end), (0, 5));
        assert_eq!(b.cursor_pos(6), (1, 5));
        b.set_cursor(5);
        assert_eq!(b.cursor_pos(6), (1, 0));
        assert_eq!(b.index_at(6, 0, 3), 3);
        assert_eq!(b.index_at(6, 1, 99), 10);
        assert_eq!(b.index_at(6, 9, 1), 6);
        // Wide chars occupy two columns.
        let w = buf("日本語");
        assert_eq!(w.cursor_pos(40), (0, 6));
        assert_eq!(w.index_at(40, 0, 2), 1);
        assert_eq!(w.index_at(40, 0, 3), 1);
        assert_eq!(w.index_at(40, 0, 4), 2);
    }

    #[test]
    fn vertical_moves_keep_column_and_report_edges() {
        let mut b = buf("abcd\nef\nghij");
        b.set_cursor(3);
        assert!(b.move_down(40));
        assert_eq!(b.cursor(), 7);
        assert!(b.move_down(40));
        assert_eq!(b.cursor(), 10);
        assert!(!b.move_down(40));
        assert!(b.move_up(40));
        assert!(b.move_up(40));
        assert!(!b.move_up(40));
    }

    #[test]
    fn history_recall_restores_the_draft() {
        let mut b = InputBuf::new();
        assert!(!b.recall_older());
        b.remember("first");
        b.remember("second");
        b.remember("second");
        b.insert_str("draft");
        assert!(b.recall_older());
        assert_eq!(b.as_str(), "second");
        assert!(b.recall_older());
        assert_eq!(b.as_str(), "first");
        assert!(!b.recall_older());
        assert!(b.recall_newer());
        assert_eq!(b.as_str(), "second");
        assert!(b.recall_newer());
        assert_eq!(b.as_str(), "draft");
        assert!(!b.is_browsing());
        assert!(!b.recall_newer());
    }

    #[test]
    fn editing_while_recalling_ends_the_browse() {
        let mut b = InputBuf::new();
        b.remember("old");
        assert!(b.recall_older());
        b.insert_char('!');
        assert!(!b.is_browsing());
        assert_eq!(b.as_str(), "old!");
    }

    #[test]
    fn the_draft_survives_editing_a_recalled_entry_and_recalling_again() {
        let mut b = InputBuf::new();
        b.remember("old");
        b.insert_str("my draft");
        assert!(b.recall_older());
        b.insert_char('!');
        assert_eq!(b.as_str(), "old!");
        assert!(b.recall_older());
        assert_eq!(b.as_str(), "old");
        assert!(b.recall_newer());
        assert_eq!(b.as_str(), "my draft");
        // Clearing on purpose starts a fresh draft.
        assert!(b.recall_older());
        b.clear();
        b.insert_str("fresh");
        assert!(b.recall_older());
        assert!(b.recall_newer());
        assert_eq!(b.as_str(), "fresh");
    }

    #[test]
    fn never_panics_on_degenerate_widths() {
        let mut b = buf("a\n\nb日");
        for w in [0, 1, 2, 3] {
            let _ = b.rows(w);
            let _ = b.cursor_pos(w);
            let _ = b.index_at(w, 5, 5);
            b.move_up(w);
            b.move_down(w);
        }
    }

    #[test]
    fn chips_expand_while_hand_typed_stays_literal() {
        let mut b = InputBuf::new();
        b.insert_str("see ");
        assert!(b.insert_chip("[Image #1]", PathBuf::from("/tmp/my shot.png"), true));
        b.insert_str("and [Image #1]");
        assert_eq!(b.as_str(), "see [Image #1] and [Image #1]");
        assert_eq!(b.expand_chips(), "see \"/tmp/my shot.png\" and [Image #1]");
    }

    #[test]
    fn history_recall_preserves_draft_chips() {
        let mut b = InputBuf::new();
        b.remember("earlier message");
        b.insert_str("look ");
        assert!(b.insert_chip("[Image #1]", PathBuf::from("/tmp/shot.png"), true));
        b.insert_str("please");
        assert!(b.recall_older());
        assert_eq!(b.as_str(), "earlier message");
        assert!(b.chips().is_empty());
        assert!(b.recall_newer());
        assert_eq!(b.as_str(), "look [Image #1] please");
        assert_eq!(b.chips().len(), 1);
        assert_eq!(b.expand_chips(), "look /tmp/shot.png please");
    }

    #[test]
    fn deleting_and_moving_around_chips() {
        let mut b = InputBuf::new();
        b.insert_str("hi ");
        assert!(b.insert_chip("[Image #1]", PathBuf::from("/tmp/a.png"), true));
        // Cursor sits right after the trailing space.
        b.backspace();
        assert_eq!(b.as_str(), "hi [Image #1]");
        // One backspace deletes the whole chip.
        b.backspace();
        assert_eq!(b.as_str(), "hi ");
        assert!(b.chips().is_empty());

        assert!(b.insert_chip("[Image #2]", PathBuf::from("/tmp/b.png"), true));
        b.home();
        assert_eq!(b.cursor(), 0);
        // Step onto chip start (index 3), then right jumps over the whole chip.
        for _ in 0..3 {
            b.right();
        }
        assert_eq!(b.cursor(), 3);
        b.right();
        assert_eq!(b.cursor(), 13);
        b.left();
        assert_eq!(b.cursor(), 3);
        // Delete at chip start removes the whole chip.
        b.delete();
        assert_eq!(b.as_str(), "hi  ");
        assert!(b.chips().is_empty());
    }

    #[test]
    fn word_movement_and_delete_word_back_respect_chips() {
        let mut b = InputBuf::new();
        b.insert_str("hi ");
        assert!(b.insert_chip("[Image #1]", PathBuf::from("/tmp/a.png"), true));
        // word_left from right after the trailing space jumps over the whole chip.
        b.word_left();
        assert_eq!(b.cursor(), 3);
        // word_right jumps over the whole chip to its end.
        b.word_right();
        assert_eq!(b.cursor(), 13);
        // delete_word_back from right after the trailing space removes the whole chip.
        b.right();
        b.delete_word_back();
        assert_eq!(b.as_str(), "hi ");
        assert!(b.chips().is_empty());
    }

    #[test]
    fn kill_to_end_removes_whole_chip_if_overlapping() {
        let mut b = InputBuf::new();
        b.insert_str("a ");
        assert!(b.insert_chip("[Image #1]", PathBuf::from("/tmp/a.png"), true));
        b.insert_str("b\nc");
        // Cursor strictly inside chip (forced via set_cursor) expands to remove the whole chip.
        b.set_cursor(5);
        b.kill_to_end();
        assert_eq!(b.as_str(), "a \nc");
        assert!(b.chips().is_empty());
    }

    #[test]
    fn multibyte_utf8_around_chips_and_index_at_snaps_outside() {
        let mut b = InputBuf::new();
        b.insert_str("🚀日本語 ");
        assert!(b.insert_chip("[Image #1]", PathBuf::from("/tmp/café.png"), true));
        b.insert_str("終わり🎉");
        assert_eq!(b.as_str(), "🚀日本語 [Image #1] 終わり🎉");
        assert_eq!(b.expand_chips(), "🚀日本語 /tmp/café.png 終わり🎉");
        // Clicking inside the chip snaps to either chip.start (5) or chip.end (15).
        let idx = b.index_at(80, 0, 14);
        assert!(idx == 5 || idx == 15, "got {idx}");
        // Deleting the chip leaves surrounding multi-byte text intact.
        b.set_cursor(15);
        b.backspace();
        assert_eq!(b.as_str(), "🚀日本語  終わり🎉");
        assert!(b.chips().is_empty());
    }
}
