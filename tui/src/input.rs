//! The chat input editor: a char-indexed text buffer with a cursor, readline
//! style word and line editing, wrapped multi-line layout, and a history of
//! sent messages. Pure data, no drawing, so every edit is unit-tested.

use std::cell::Cell;
use unicode_width::UnicodeWidthChar;

/// Longest message accepted (chars).
pub const MAX_CHARS: usize = 4000;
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
    /// `draft` holds the user's own text and has not been given back yet
    /// (it survives editing a recalled entry and recalling again).
    draft_kept: bool,
    /// First visible display row (kept by the renderer so the box scrolls smoothly).
    view_top: Cell<usize>,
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
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.draft_kept = false;
        self.edited();
    }

    /// Insert one char; false when the limit stops it.
    pub fn insert_char(&mut self, c: char) -> bool {
        if self.len() >= MAX_CHARS {
            return false;
        }
        let at = self.byte_at(self.cursor);
        self.text.insert(at, c);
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
        let at = self.byte_at(self.cursor);
        self.text.insert_str(at, &ins);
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
        self.cursor -= 1;
        let at = self.byte_at(self.cursor);
        self.text.remove(at);
        self.edited();
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.len() {
            return;
        }
        let at = self.byte_at(self.cursor);
        self.text.remove(at);
        self.edited();
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }
    pub fn right(&mut self) {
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
        let (ba, bb) = (self.byte_at(a), self.byte_at(b));
        self.text.replace_range(ba..bb, "");
        self.cursor = a;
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
        for (i, c) in cs.iter().enumerate().take(r.end).skip(r.start) {
            let w = c.width().unwrap_or(0);
            if col < acc + w.max(1) {
                return i;
            }
            acc += w;
        }
        r.end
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
            self.set(&d);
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
}
