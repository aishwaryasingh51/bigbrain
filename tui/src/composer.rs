//! Chat-box extras that sit around the input: the popup menu (slash commands
//! and `@` files), the queue of messages waiting for the halves to go idle,
//! and the double-Esc interrupt timer. Pure state; `app.rs` wires the keys.

use crate::input::InputBuf;
use crate::mentions::{self, FileIndex};
use crate::slash;
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Two Esc presses within this long, while working, interrupt both halves.
pub const DOUBLE_ESC: Duration = Duration::from_secs(1);
/// Most messages that may wait in the queue.
pub const QUEUE_MAX: usize = 20;
/// Queued messages shown in the strip (the rest are counted).
pub const QUEUE_SHOWN: usize = 3;
/// How long a notice stays up.
pub const NOTICE_MS: u64 = 4000;
/// Rows of the popup menu at most.
pub const POPUP_ROWS: usize = 6;

/// First visible row of a popup of `rows` rows over `len` items with `sel` highlighted.
pub fn window_start(sel: usize, len: usize, rows: usize) -> usize {
    let rows = rows.max(1);
    sel.min(len.saturating_sub(1))
        .saturating_sub(rows - 1)
        .min(len.saturating_sub(rows))
}

/// What a popup picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKind {
    Slash,
    Mention,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupItem {
    /// Text of the row.
    pub label: String,
    /// Dim text after it.
    pub hint: String,
    /// What picking it puts in the box (replacing `from..cursor`).
    pub insert: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popup {
    pub kind: PopupKind,
    pub items: Vec<PopupItem>,
    /// Char index where the replaced text starts.
    pub from: usize,
}

/// `(query, files seen, index done, ranked result)`.
type MentionCache = (String, usize, bool, Vec<String>);

#[derive(Clone, Debug, Default)]
pub struct Composer {
    /// Messages waiting for both halves to go idle.
    pub queue: Vec<String>,
    /// Stop was pressed: the queue holds until the user sends or resumes it.
    pub paused: bool,
    last_esc: Option<Instant>,
    /// Highlighted popup row.
    pub sel: usize,
    /// The popup was dismissed with Esc at exactly this input text.
    closed_for: Option<String>,
    pub files: FileIndex,
    notice: Option<(String, u64)>,
    /// Interrupts asked for and not yet taken by the event loop.
    pub interrupts: u32,
    /// Last mention ranking: `(query, files seen, done, result)`.
    cache: RefCell<Option<MentionCache>>,
}

impl Composer {
    /// Record an Esc press; true when it is the second within [`DOUBLE_ESC`].
    pub fn esc_pressed(&mut self, now: Instant) -> bool {
        let double = self
            .last_esc
            .is_some_and(|t| now.saturating_duration_since(t) <= DOUBLE_ESC);
        self.last_esc = if double { None } else { Some(now) };
        double
    }

    pub fn forget_esc(&mut self) {
        self.last_esc = None;
    }

    pub fn set_notice(&mut self, text: impl Into<String>, now_ms: u64) {
        self.notice = Some((text.into(), now_ms));
    }

    /// A notice that lasts only `ms` (shorter than [`NOTICE_MS`]).
    pub fn set_brief_notice(&mut self, text: impl Into<String>, now_ms: u64, ms: u64) {
        self.notice = Some((
            text.into(),
            now_ms.saturating_sub(NOTICE_MS.saturating_sub(ms)),
        ));
    }

    pub fn notice(&self, now_ms: u64) -> Option<&str> {
        self.notice
            .as_ref()
            .filter(|(_, at)| now_ms.saturating_sub(*at) < NOTICE_MS)
            .map(|(t, _)| t.as_str())
    }

    /// Queue a message; false when the queue is full.
    pub fn enqueue(&mut self, text: String) -> bool {
        if self.queue.len() >= QUEUE_MAX {
            return false;
        }
        self.queue.push(text);
        true
    }

    pub fn dismiss(&mut self, input: &str) {
        self.closed_for = Some(input.to_string());
    }

    /// The popup for the current input, if one should show.
    pub fn popup(&self, input: &InputBuf) -> Option<Popup> {
        let text = input.as_str();
        if self.closed_for.as_deref() == Some(text) {
            return None;
        }
        if text.starts_with('/') && !text.contains(char::is_whitespace) {
            let found = slash::filter(text);
            // Exactly typed: let Enter send it instead of re-picking.
            if found.is_empty() || (found.len() == 1 && found[0].name == text.to_ascii_lowercase())
            {
                return None;
            }
            let items = found
                .iter()
                .map(|c| PopupItem {
                    label: c.name.to_string(),
                    hint: c.desc.to_string(),
                    insert: slash::completion(c),
                })
                .collect();
            return Some(Popup {
                kind: PopupKind::Slash,
                items,
                from: 0,
            });
        }
        let (from, query) = mentions::active_mention(text, input.cursor())?;
        let paths = self.mention_paths(&query);
        if paths.is_empty() {
            return None;
        }
        let items = paths
            .into_iter()
            .map(|p| {
                let (dir, base) = match p.trim_end_matches('/').rfind('/') {
                    Some(i) => (p[..=i].to_string(), p[i + 1..].to_string()),
                    None => (String::new(), p.clone()),
                };
                let is_dir = p.ends_with('/');
                let ins = mentions::insertion(&p);
                PopupItem {
                    label: base,
                    hint: dir,
                    // A folder keeps the picker open for the next step.
                    insert: if is_dir { ins } else { format!("{ins} ") },
                }
            })
            .collect();
        Some(Popup {
            kind: PopupKind::Mention,
            items,
            from,
        })
    }

    /// What to say for an `@` word that finds nothing: still indexing, or no match.
    pub fn mention_status(&self, input: &InputBuf) -> Option<&'static str> {
        let text = input.as_str();
        if self.closed_for.as_deref() == Some(text)
            || (text.starts_with('/') && !text.contains(char::is_whitespace))
        {
            return None;
        }
        let (_, query) = mentions::active_mention(text, input.cursor())?;
        if !self.mention_paths(&query).is_empty() {
            return None;
        }
        if mentions::is_path_query(&query) || self.files.snapshot().1 {
            Some("No matching files")
        } else {
            Some("Indexing files…")
        }
    }

    fn mention_paths(&self, query: &str) -> Vec<String> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if mentions::is_path_query(query) {
            let cwd = std::env::current_dir().unwrap_or_default();
            return mentions::list_dir(query, home.as_deref(), &cwd);
        }
        self.files.ensure_started(|| {
            // The project is the Opus pane's folder when Herdr knows it.
            std::env::current_dir().unwrap_or_default()
        });
        let (files, done) = self.files.snapshot();
        if let Some((q, n, d, r)) = self.cache.borrow().as_ref()
            && q == query
            && *n == files.len()
            && *d == done
        {
            return r.clone();
        }
        let r = mentions::rank(query, &files, mentions::MAX_RESULTS);
        *self.cache.borrow_mut() = Some((query.to_string(), files.len(), done, r.clone()));
        r
    }

    /// Move the highlight by `delta`, wrapping.
    pub fn move_sel(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.sel = 0;
            return;
        }
        let cur = self.sel.min(len - 1) as isize;
        self.sel = (cur + delta).rem_euclid(len as isize) as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(s: &str) -> InputBuf {
        let mut b = InputBuf::new();
        b.set(s);
        b
    }

    #[test]
    fn double_esc_needs_two_presses_within_a_second() {
        let mut c = Composer::default();
        let t0 = Instant::now();
        assert!(!c.esc_pressed(t0));
        assert!(c.esc_pressed(t0 + Duration::from_millis(900)));
        // The pair is used up: the next press starts over.
        assert!(!c.esc_pressed(t0 + Duration::from_millis(950)));
        assert!(!c.esc_pressed(t0 + Duration::from_millis(3000)));
        assert!(c.esc_pressed(t0 + Duration::from_millis(3500)));
    }

    #[test]
    fn queue_keeps_order_and_is_bounded() {
        let mut c = Composer::default();
        for i in 0..QUEUE_MAX {
            assert!(c.enqueue(format!("m{i}")));
        }
        assert!(!c.enqueue("x".into()));
        assert_eq!(c.queue[0], "m0");
        assert_eq!(c.queue.remove(0), "m0");
        assert_eq!(c.queue[0], "m1");
    }

    #[test]
    fn slash_popup_filters_and_hides_on_exact_match_or_dismiss() {
        let mut c = Composer::default();
        let p = c.popup(&buf("/co")).unwrap();
        let names: Vec<_> = p.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(names, ["/compact", "/cost", "/context"]);
        assert_eq!(p.items[0].insert, "/compact ");
        assert!(c.popup(&buf("/help")).is_none());
        assert!(c.popup(&buf("/nope")).is_none());
        assert!(c.popup(&buf("/model x")).is_none());
        c.dismiss("/co");
        assert!(c.popup(&buf("/co")).is_none());
        assert!(c.popup(&buf("/com")).is_some());
    }

    #[test]
    fn mention_popup_ranks_the_index() {
        let c = Composer::default();
        c.files.set(vec![
            "src/app.rs".into(),
            "src/input.rs".into(),
            "my docs/a b.md".into(),
        ]);
        let p = c.popup(&buf("see @inp")).unwrap();
        assert_eq!(p.kind, PopupKind::Mention);
        assert_eq!(p.from, 4);
        assert_eq!(p.items[0].label, "input.rs");
        assert_eq!(p.items[0].insert, "@src/input.rs ");
        let p = c.popup(&buf("@a b")).is_none();
        assert!(p);
        let q = c.popup(&buf("@a")).unwrap();
        assert!(q.items.iter().any(|i| i.insert.starts_with("@\"my docs/")));
        assert!(c.popup(&buf("plain text")).is_none());
    }

    #[test]
    fn selection_wraps_and_notice_expires() {
        let mut c = Composer::default();
        c.move_sel(-1, 3);
        assert_eq!(c.sel, 2);
        c.move_sel(1, 3);
        assert_eq!(c.sel, 0);
        c.move_sel(1, 0);
        assert_eq!(c.sel, 0);
        c.set_notice("hi", 1000);
        assert_eq!(c.notice(1500), Some("hi"));
        assert_eq!(c.notice(1000 + NOTICE_MS), None);
    }
}
