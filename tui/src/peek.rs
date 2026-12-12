//! Peek: read-only in-TUI pane overlay (`^p`) and Herdr pane focus (`Alt+P`).
//!
//! All `hc` and `herdr-app` calls run on background worker threads through
//! [`PeekBackend`], never on the render thread.

use crate::approval::{HC_TIMEOUT, Hc, RealHc, fnv1a, valid_terminal};
use crate::telemetry::Half;
use crate::telemetry::answer::strip_escapes;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Auto-refresh interval while the in-TUI Peek overlay is open (ms).
pub const PEEK_REFRESH_MS: u64 = 750;
/// Lines moved by `PageUp` / `PageDown` inside the Peek overlay.
pub const PEEK_PAGE: u16 = 12;
/// Maximum number of pane lines retained per half.
pub const PEEK_MAX_LINES: usize = 400;
/// Timeout for `herdr-app` pane-focus calls.
const HERDR_APP_TIMEOUT: Duration = Duration::from_secs(3);

/// How a Herdr pane focus succeeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusOutcome {
    Focused,
    KeptPane,
}

/// Work queued for a background worker thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeekJob {
    Read { half: Half },
    FocusOrOverlay { half: Half },
    OpenInHerdr { half: Half },
}

/// Result returned from a background worker thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeekResult {
    Screen {
        half: Half,
        terminal: Option<String>,
        lines: Vec<String>,
        err: Option<String>,
    },
    Focused {
        half: Half,
        terminal: String,
        outcome: FocusOutcome,
    },
    FocusFallbackToOverlay {
        half: Half,
        terminal: Option<String>,
        lines: Vec<String>,
        err: Option<String>,
        focus_note: String,
    },
}

/// Mockable backend for resolving, reading, and focusing Herdr panes.
pub trait PeekBackend: Send + Sync {
    fn resolve(&self, half: Half) -> Option<String>;
    fn read_screen(&self, terminal: &str) -> Result<String, String>;
    fn focus_pane(&self, terminal: &str) -> Result<(), String>;
    fn keep_pane(&self, terminal: &str) -> Result<(), String>;
}

/// Arguments for `herdr-app` to focus an existing pane.
pub fn focus_args(terminal: &str) -> Result<Vec<String>, String> {
    if !valid_terminal(terminal) {
        return Err("bad terminal address".into());
    }
    Ok(vec![
        "do".into(),
        "pane.focus".into(),
        "--terminal".into(),
        terminal.into(),
    ])
}

/// Arguments for `herdr-app` to keep/open a terminal pane on the right.
pub fn keep_args(terminal: &str) -> Result<Vec<String>, String> {
    if !valid_terminal(terminal) {
        return Err("bad terminal address".into());
    }
    Ok(vec![
        "do".into(),
        "terminal.keep".into(),
        "--terminal".into(),
        terminal.into(),
        "--place".into(),
        "right".into(),
    ])
}

fn run_herdr_app(args: &[String], timeout: Duration) -> Result<(), String> {
    let mut child = Command::new("herdr-app")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot run herdr-app: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                return if st.success() {
                    Ok(())
                } else {
                    Err("herdr-app failed".into())
                };
            }
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("herdr-app timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(format!("herdr-app failed: {e}")),
        }
    }
}

/// Real backend backed by `RealHc` and `herdr-app`.
pub struct RealPeekBackend {
    hc: Arc<RealHc>,
}

impl RealPeekBackend {
    pub fn new(hc: Arc<RealHc>) -> Self {
        Self { hc }
    }
}

impl PeekBackend for RealPeekBackend {
    fn resolve(&self, half: Half) -> Option<String> {
        self.hc.resolve(half)
    }

    fn read_screen(&self, terminal: &str) -> Result<String, String> {
        let _ = HC_TIMEOUT;
        self.hc.read_screen(terminal)
    }

    fn focus_pane(&self, terminal: &str) -> Result<(), String> {
        let args = focus_args(terminal)?;
        run_herdr_app(&args, HERDR_APP_TIMEOUT)
    }

    fn keep_pane(&self, terminal: &str) -> Result<(), String> {
        let args = keep_args(terminal)?;
        run_herdr_app(&args, HERDR_APP_TIMEOUT)
    }
}

fn read_clean_lines(backend: &dyn PeekBackend, terminal: &str) -> (Vec<String>, Option<String>) {
    match backend.read_screen(terminal) {
        Ok(raw) => {
            let clean = strip_escapes(&raw);
            let mut lines: Vec<String> = clean.lines().map(str::to_string).collect();
            if lines.len() > PEEK_MAX_LINES {
                let drop = lines.len() - PEEK_MAX_LINES;
                lines.drain(..drop);
            }
            (lines, None)
        }
        Err(e) => (Vec::new(), Some(e)),
    }
}

fn focus_or_keep(backend: &dyn PeekBackend, half: Half) -> PeekResult {
    let Some(terminal) = backend.resolve(half) else {
        return PeekResult::FocusFallbackToOverlay {
            half,
            terminal: None,
            lines: Vec::new(),
            err: Some("no live pane for this half".into()),
            focus_note: "no live pane to focus".into(),
        };
    };
    if backend.focus_pane(&terminal).is_ok() {
        return PeekResult::Focused {
            half,
            terminal,
            outcome: FocusOutcome::Focused,
        };
    }
    if backend.keep_pane(&terminal).is_ok() {
        return PeekResult::Focused {
            half,
            terminal,
            outcome: FocusOutcome::KeptPane,
        };
    }
    let (lines, err) = read_clean_lines(backend, &terminal);
    PeekResult::FocusFallbackToOverlay {
        half,
        terminal: Some(terminal),
        lines,
        err,
        focus_note: "Herdr focus unavailable; showing in-TUI peek".into(),
    }
}

/// Execute one [`PeekJob`] against `backend`. Blocking: call from a worker thread.
pub fn run_peek_job(backend: &dyn PeekBackend, job: PeekJob) -> PeekResult {
    match job {
        PeekJob::Read { half } => {
            let Some(terminal) = backend.resolve(half) else {
                return PeekResult::Screen {
                    half,
                    terminal: None,
                    lines: Vec::new(),
                    err: Some("no live pane for this half".into()),
                };
            };
            let (lines, err) = read_clean_lines(backend, &terminal);
            PeekResult::Screen {
                half,
                terminal: Some(terminal),
                lines,
                err,
            }
        }
        PeekJob::FocusOrOverlay { half } | PeekJob::OpenInHerdr { half } => {
            focus_or_keep(backend, half)
        }
    }
}

fn half_idx(h: Half) -> usize {
    usize::from(h == Half::Neon)
}

fn half_label(h: Half) -> &'static str {
    match h {
        Half::Opus => "Opus",
        Half::Neon => "Neon",
    }
}

/// UI state for the in-TUI Peek overlay.
#[derive(Clone, Debug)]
pub struct PeekState {
    pub open: bool,
    pub half: Half,
    pub terminal: [Option<String>; 2],
    pub lines: [Vec<String>; 2],
    pub err: [Option<String>; 2],
    /// Distance from top when pinned; ignored while `follow_bottom` is true.
    pub scroll: u16,
    /// Pin viewport to the bottom so newest pane lines are visible immediately.
    pub follow_bottom: bool,
    pub loading: bool,
    pub note: Option<String>,
    pub last_poll_ms: u64,
}

impl Default for PeekState {
    fn default() -> Self {
        Self::new()
    }
}

impl PeekState {
    pub fn new() -> Self {
        Self {
            open: false,
            half: Half::Opus,
            terminal: [None, None],
            lines: [Vec::new(), Vec::new()],
            err: [None, None],
            scroll: 0,
            follow_bottom: true,
            loading: false,
            note: None,
            last_poll_ms: 0,
        }
    }

    pub fn active_lines(&self) -> &[String] {
        &self.lines[half_idx(self.half)]
    }

    pub fn active_terminal(&self) -> Option<&str> {
        self.terminal[half_idx(self.half)].as_deref()
    }

    pub fn active_err(&self) -> Option<&str> {
        self.err[half_idx(self.half)].as_deref()
    }

    pub fn open_overlay(&mut self, half: Half, now_ms: u64) {
        self.open = true;
        self.half = half;
        self.follow_bottom = true;
        self.scroll = 0;
        self.loading = true;
        self.note = None;
        self.last_poll_ms = now_ms;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.loading = false;
        self.note = None;
    }

    pub fn switch_half(&mut self, half: Half, now_ms: u64) {
        if self.half != half {
            self.half = half;
            self.follow_bottom = true;
            self.scroll = 0;
            self.note = None;
        }
        self.loading = true;
        self.last_poll_ms = now_ms;
    }

    pub fn max_scroll(&self, visible_h: u16) -> u16 {
        self.active_lines()
            .len()
            .saturating_sub(usize::from(visible_h))
            .min(usize::from(u16::MAX)) as u16
    }

    pub fn top_line(&self, visible_h: u16) -> usize {
        let max = usize::from(self.max_scroll(visible_h));
        if self.follow_bottom {
            max
        } else {
            usize::from(self.scroll).min(max)
        }
    }

    pub fn scroll_up(&mut self, n: u16, visible_h: u16) {
        let max = self.max_scroll(visible_h);
        let cur = if self.follow_bottom {
            max
        } else {
            self.scroll.min(max)
        };
        self.follow_bottom = false;
        self.scroll = cur.saturating_sub(n);
    }

    pub fn scroll_down(&mut self, n: u16, visible_h: u16) {
        if self.follow_bottom {
            return;
        }
        let max = self.max_scroll(visible_h);
        let next = self.scroll.saturating_add(n);
        if next >= max {
            self.follow_bottom = true;
            self.scroll = max;
        } else {
            self.scroll = next;
        }
    }

    pub fn jump_top(&mut self) {
        self.follow_bottom = false;
        self.scroll = 0;
    }

    pub fn jump_bottom(&mut self) {
        self.follow_bottom = true;
    }

    pub fn needs_refresh(&self, now_ms: u64) -> bool {
        self.open && !self.loading && now_ms.saturating_sub(self.last_poll_ms) >= PEEK_REFRESH_MS
    }

    /// Apply a completed [`PeekResult`]; returns an optional status hint for
    /// the approvals bar when Herdr pane focus succeeded.
    pub fn on_result(&mut self, res: PeekResult, now_ms: u64) -> Option<String> {
        self.loading = false;
        self.last_poll_ms = now_ms;
        match res {
            PeekResult::Screen {
                half,
                terminal,
                lines,
                err,
            } => {
                let i = half_idx(half);
                if let Some(t) = terminal {
                    self.terminal[i] = Some(t);
                }
                if err.is_none() || !lines.is_empty() {
                    self.lines[i] = lines;
                }
                self.err[i] = err;
                None
            }
            PeekResult::Focused {
                half,
                terminal,
                outcome,
            } => {
                let i = half_idx(half);
                self.terminal[i] = Some(terminal);
                self.open = false;
                self.note = None;
                let verb = match outcome {
                    FocusOutcome::Focused => "focused",
                    FocusOutcome::KeptPane => "opened",
                };
                Some(format!(
                    "{verb} {} pane · switch tab to return",
                    half_label(half)
                ))
            }
            PeekResult::FocusFallbackToOverlay {
                half,
                terminal,
                lines,
                err,
                focus_note,
            } => {
                let i = half_idx(half);
                if let Some(t) = terminal {
                    self.terminal[i] = Some(t);
                }
                if err.is_none() || !lines.is_empty() {
                    self.lines[i] = lines;
                }
                self.err[i] = err;
                self.open = true;
                self.half = half;
                self.follow_bottom = true;
                self.scroll = 0;
                self.note = Some(focus_note);
                None
            }
        }
    }

    pub fn epoch(&self) -> u64 {
        let i = half_idx(self.half);
        let tail_hash = self.lines[i].last().map_or(0, |s| fnv1a(s));
        u64::from(self.open)
            ^ (u64::from(i as u8) << 1)
            ^ (u64::from(self.loading) << 2)
            ^ (u64::from(self.follow_bottom) << 3)
            ^ (u64::from(self.note.is_some()) << 4)
            ^ (u64::from(self.err[i].is_some()) << 5)
            ^ (u64::from(self.scroll) << 8)
            ^ ((self.lines[i].len() as u64) << 24)
            ^ (tail_hash << 36)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockBackend {
        opus_term: Option<String>,
        neon_term: Option<String>,
        screen: Result<String, String>,
        focus_res: Result<(), String>,
        keep_res: Result<(), String>,
    }

    impl MockBackend {
        fn ok() -> Self {
            Self {
                opus_term: Some("t1".into()),
                neon_term: Some("t2".into()),
                screen: Ok("line1\nline2".into()),
                focus_res: Ok(()),
                keep_res: Ok(()),
            }
        }
    }

    impl PeekBackend for MockBackend {
        fn resolve(&self, half: Half) -> Option<String> {
            match half {
                Half::Opus => self.opus_term.clone(),
                Half::Neon => self.neon_term.clone(),
            }
        }
        fn read_screen(&self, _terminal: &str) -> Result<String, String> {
            self.screen.clone()
        }
        fn focus_pane(&self, _terminal: &str) -> Result<(), String> {
            self.focus_res.clone()
        }
        fn keep_pane(&self, _terminal: &str) -> Result<(), String> {
            self.keep_res.clone()
        }
    }

    #[test]
    fn args_validate_terminal_and_build_expected_flags() {
        assert_eq!(
            focus_args("t5g").unwrap(),
            vec!["do", "pane.focus", "--terminal", "t5g"]
        );
        assert_eq!(
            keep_args("t5g").unwrap(),
            vec![
                "do",
                "terminal.keep",
                "--terminal",
                "t5g",
                "--place",
                "right"
            ]
        );
        for bad in ["", "-flag", "--evil", "t1;rm", "t1 space"] {
            assert!(focus_args(bad).is_err(), "expected err for {bad:?}");
            assert!(keep_args(bad).is_err(), "expected err for {bad:?}");
        }
    }

    #[test]
    fn focus_or_overlay_prefers_focus_then_keep_then_overlay() {
        let b = MockBackend::ok();
        assert_eq!(
            run_peek_job(&b, PeekJob::FocusOrOverlay { half: Half::Neon }),
            PeekResult::Focused {
                half: Half::Neon,
                terminal: "t2".into(),
                outcome: FocusOutcome::Focused,
            }
        );

        let mut b2 = MockBackend::ok();
        b2.focus_res = Err("not visible".into());
        assert_eq!(
            run_peek_job(&b2, PeekJob::FocusOrOverlay { half: Half::Neon }),
            PeekResult::Focused {
                half: Half::Neon,
                terminal: "t2".into(),
                outcome: FocusOutcome::KeptPane,
            }
        );

        let mut b3 = MockBackend::ok();
        b3.focus_res = Err("no socket".into());
        b3.keep_res = Err("no socket".into());
        b3.screen = Ok("hello\nworld".into());
        match run_peek_job(&b3, PeekJob::FocusOrOverlay { half: Half::Opus }) {
            PeekResult::FocusFallbackToOverlay {
                half,
                terminal,
                lines,
                err,
                focus_note,
            } => {
                assert_eq!(half, Half::Opus);
                assert_eq!(terminal.as_deref(), Some("t1"));
                assert_eq!(lines, vec!["hello", "world"]);
                assert!(err.is_none());
                assert!(!focus_note.is_empty());
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }

    #[test]
    fn read_strips_ansi_and_caps_to_max_lines() {
        let mut raw = String::new();
        for i in 0..450 {
            raw.push_str(&format!("\x1b[32mline {i}\x1b[0m\n"));
        }
        let mut b = MockBackend::ok();
        b.screen = Ok(raw);
        match run_peek_job(&b, PeekJob::Read { half: Half::Opus }) {
            PeekResult::Screen {
                half,
                terminal,
                lines,
                err,
            } => {
                assert_eq!(half, Half::Opus);
                assert_eq!(terminal.as_deref(), Some("t1"));
                assert!(err.is_none());
                assert_eq!(lines.len(), PEEK_MAX_LINES);
                assert_eq!(lines.first().map(String::as_str), Some("line 50"));
                assert_eq!(lines.last().map(String::as_str), Some("line 449"));
            }
            other => panic!("unexpected result: {other:?}"),
        }

        let mut none = MockBackend::ok();
        none.opus_term = None;
        match run_peek_job(&none, PeekJob::Read { half: Half::Opus }) {
            PeekResult::Screen { err, .. } => {
                assert_eq!(err.as_deref(), Some("no live pane for this half"));
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }

    #[test]
    fn state_scroll_follow_bottom_and_half_switching() {
        let mut st = PeekState::new();
        st.open_overlay(Half::Opus, 100);
        assert!(st.open);
        assert!(st.follow_bottom);
        let lines: Vec<String> = (0..50).map(|i| format!("row {i}")).collect();
        st.on_result(
            PeekResult::Screen {
                half: Half::Opus,
                terminal: Some("t1".into()),
                lines,
                err: None,
            },
            120,
        );
        assert_eq!(st.top_line(20), 30);
        st.scroll_up(5, 20);
        assert!(!st.follow_bottom);
        assert_eq!(st.top_line(20), 25);
        st.scroll_down(3, 20);
        assert!(!st.follow_bottom);
        assert_eq!(st.top_line(20), 28);
        st.scroll_down(10, 20);
        assert!(st.follow_bottom);
        assert_eq!(st.top_line(20), 30);
        st.jump_top();
        assert!(!st.follow_bottom);
        assert_eq!(st.top_line(20), 0);
        st.jump_bottom();
        assert!(st.follow_bottom);

        st.switch_half(Half::Neon, 200);
        assert_eq!(st.half, Half::Neon);
        assert!(st.follow_bottom);
        assert!(st.loading);
    }

    #[test]
    fn needs_refresh_respects_interval_and_loading() {
        let mut st = PeekState::new();
        assert!(!st.needs_refresh(10_000));
        st.open_overlay(Half::Opus, 1000);
        // Still loading: do not stack refreshes.
        assert!(!st.needs_refresh(1000 + PEEK_REFRESH_MS));
        st.loading = false;
        assert!(!st.needs_refresh(1000 + PEEK_REFRESH_MS - 1));
        assert!(st.needs_refresh(1000 + PEEK_REFRESH_MS));
        st.close();
        assert!(!st.needs_refresh(5000));
    }
}
