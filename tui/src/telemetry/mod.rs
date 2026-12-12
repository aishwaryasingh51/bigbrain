//! Telemetry event bus (M1). The public types and functions here are FROZEN:
//! producers (`claude`, `agy`, `herdr`) and the consumer (`reducer`) are built
//! in parallel against this API.
//!
//! Producers append one JSON line per event to a per-session spool file
//! (`<spool_dir>/<session>.jsonl`). The TUI tails that file with
//! [`SpoolReader`], feeds each [`Envelope`] to the [`reducer::Reducer`], and
//! draws the result. A line is `{"ts_ms":..,"event":{"type":"working","half":"opus"}}`.
//!
//! Rules: lines are small (<= [`MAX_LINE_BYTES`]), strings are sanitised
//! (whitespace collapsed, control characters stripped, obvious secrets
//! redacted, truncated), unknown event types and malformed lines are skipped
//! and counted, never fatal.

pub mod agy;
pub mod answer;
pub mod claude;
pub mod footer;
pub mod herdr;
pub mod pending;
pub mod reducer;

/// First non-empty of `partner`, then `neon`, trimmed. The launcher sets only
/// `BIGBRAIN_NEON_TERM`, so it is the fallback for `BIGBRAIN_PARTNER_ID`.
pub(crate) fn pick_partner_id(partner: Option<&str>, neon: Option<&str>) -> Option<String> {
    [partner, neon]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

/// Partner terminal id from the environment: `BIGBRAIN_PARTNER_ID`, else
/// `BIGBRAIN_NEON_TERM`.
pub(crate) fn partner_id_from_env() -> Option<String> {
    pick_partner_id(
        std::env::var("BIGBRAIN_PARTNER_ID").ok().as_deref(),
        std::env::var("BIGBRAIN_NEON_TERM").ok().as_deref(),
    )
}

use crate::brain::Pool;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Longest line (including the newline) a writer will emit.
pub const MAX_LINE_BYTES: usize = 4000;
/// Default gist length shown in the UI.
pub const DEFAULT_GIST_LEN: usize = 80;
/// Length cap applied to every string field before it is written to the spool.
pub const FIELD_MAX: usize = 200;
/// Fallback poll interval for the watcher (FSEvents can coalesce or miss events).
pub const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// The two halves of Big Brain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Half {
    Opus,
    Neon,
}

/// One bus message: a timestamp plus an event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// Milliseconds since the Unix epoch, stamped by the writer.
    pub ts_ms: u64,
    pub event: Event,
}

/// Everything producers can say. Tagged by `"type"` in snake_case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    HalfStatus {
        half: Half,
        line: String,
    },
    Working {
        half: Half,
    },
    Idle {
        half: Half,
    },
    Blocked {
        half: Half,
        reason: String,
    },
    PartnerMsg {
        from: Half,
        to: Half,
        gist: String,
    },
    LimbStart {
        id: String,
        half: Half,
        pool: Pool,
        model: String,
        job: String,
    },
    LimbEnd {
        id: String,
        ok: bool,
    },
    ApprovalNeeded {
        half: Half,
        cmd: String,
    },
    ApprovalCleared {
        half: Half,
    },
    Quota {
        pool: Pool,
        remaining_pct: Option<u8>,
        stale: bool,
        resets_at: Option<String>,
    },
    Context {
        half: Half,
        used_pct: u8,
    },
    StandIn {
        active: bool,
        model: Option<String>,
    },
    TelemetryDegraded {
        half: Half,
        reason: String,
    },
    /// The half's Herdr terminal finished or was removed while attached.
    HalfLeft {
        half: Half,
    },
    UserPrompt {
        gist: String,
    },
    /// The relay delivered the joint answer (full text in the answer document `id`).
    AnswerReady {
        id: String,
        gist: String,
        disagreement_count: u32,
        top_topic: Option<String>,
    },
    /// A half flags a live disagreement on `topic`.
    Disagree {
        half: Half,
        topic: String,
    },
    /// A half withdraws all its live disagreements.
    DisagreeClear {
        half: Half,
    },
}

/// Milliseconds since the Unix epoch now.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Parse one spool line. Returns `None` for malformed JSON, unknown event
/// types and anything else that is not a valid [`Envelope`].
pub fn parse_line(line: &str) -> Option<Envelope> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    serde_json::from_value(value).ok()
}

// ---------------------------------------------------------------------------
// Sanitising
// ---------------------------------------------------------------------------

const REDACTED: &str = "[redacted]";

/// Unicode bidirectional override/isolate/mark characters. They can make text
/// read in another order than it is stored (a command that looks harmless), so
/// nothing drawn from a pane or document may keep them.
pub fn is_bidi(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
    )
}

/// Collapse whitespace, strip control characters, redact obvious secrets and
/// truncate to `max` characters (the last one being `…` when cut).
pub fn sanitize_summary(s: &str, max: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !is_bidi(*c))
        .collect();
    let words: Vec<&str> = cleaned.split(' ').filter(|w| !w.is_empty()).collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut redact_next = false;
    for w in words {
        if redact_next {
            redact_next = false;
            out.push(REDACTED.to_string());
        } else if w.eq_ignore_ascii_case("bearer") {
            redact_next = true;
            out.push(w.to_string());
        } else {
            out.push(redact_word(w));
        }
    }
    truncate_chars(&out.join(" "), max)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut t: String = s.chars().take(max - 1).collect();
    t.push('…');
    t
}

fn redact_word(w: &str) -> String {
    // KEY=VALUE where KEY looks sensitive.
    if let Some((key, _)) = w.split_once('=') {
        let up = key.to_ascii_uppercase();
        if ["TOKEN", "SECRET", "PASSWORD", "KEY"]
            .iter()
            .any(|k| up.contains(k))
        {
            return format!("{key}={REDACTED}");
        }
    }
    let core = w.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    if is_token_shape(core) || is_long_opaque_run(w) {
        return REDACTED.to_string();
    }
    w.to_string()
}

fn is_token_shape(core: &str) -> bool {
    let rest_len = |prefix: &str, min: usize| {
        core.strip_prefix(prefix)
            .is_some_and(|r| r.chars().count() >= min)
    };
    rest_len("sk-", 8)
        || rest_len("ghp_", 8)
        || rest_len("gho_", 8)
        || rest_len("ghu_", 8)
        || rest_len("ghs_", 8)
        || rest_len("github_pat_", 8)
        || core.strip_prefix("AKIA").is_some_and(|r| {
            r.len() >= 12
                && r.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
}

/// A run of more than 32 base64/hex-looking characters with both letters and
/// digits (so plain long words and paths are left alone).
fn is_long_opaque_run(w: &str) -> bool {
    if w.starts_with(['/', '.', '~']) {
        return false;
    }
    let run = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    run.chars().count() > 32
        && run
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
        && run.chars().any(|c| c.is_ascii_digit())
        && run.chars().any(|c| c.is_ascii_alphabetic())
}

/// Sanitise every string field of an event to `max` characters.
pub fn sanitize_event(ev: Event, max: usize) -> Event {
    let s = |x: String| sanitize_summary(&x, max);
    match ev {
        Event::HalfStatus { half, line } => Event::HalfStatus {
            half,
            line: s(line),
        },
        Event::Blocked { half, reason } => Event::Blocked {
            half,
            reason: s(reason),
        },
        Event::PartnerMsg { from, to, gist } => Event::PartnerMsg {
            from,
            to,
            gist: s(gist),
        },
        Event::LimbStart {
            id,
            half,
            pool,
            model,
            job,
        } => Event::LimbStart {
            id: s(id),
            half,
            pool,
            model: s(model),
            job: s(job),
        },
        Event::LimbEnd { id, ok } => Event::LimbEnd { id: s(id), ok },
        Event::ApprovalNeeded { half, cmd } => Event::ApprovalNeeded { half, cmd: s(cmd) },
        Event::Quota {
            pool,
            remaining_pct,
            stale,
            resets_at,
        } => Event::Quota {
            pool,
            remaining_pct,
            stale,
            resets_at: resets_at.map(s),
        },
        Event::StandIn { active, model } => Event::StandIn {
            active,
            model: model.map(s),
        },
        Event::TelemetryDegraded { half, reason } => Event::TelemetryDegraded {
            half,
            reason: s(reason),
        },
        Event::HalfLeft { half } => Event::HalfLeft { half },
        Event::UserPrompt { gist } => Event::UserPrompt { gist: s(gist) },
        Event::AnswerReady {
            id,
            gist,
            disagreement_count,
            top_topic,
        } => Event::AnswerReady {
            id: s(id),
            gist: s(gist),
            disagreement_count,
            top_topic: top_topic.map(s),
        },
        Event::Disagree { half, topic } => Event::Disagree {
            half,
            topic: s(topic),
        },
        other @ (Event::Working { .. }
        | Event::Idle { .. }
        | Event::ApprovalCleared { .. }
        | Event::DisagreeClear { .. }
        | Event::Context { .. }) => other,
    }
}

// ---------------------------------------------------------------------------
// Spool location and writer
// ---------------------------------------------------------------------------

/// Directory holding per-session spool files: `$BIGBRAIN_SPOOL_DIR`, else
/// `$XDG_STATE_HOME/bigbrain/events`, else `~/.local/state/bigbrain/events`.
pub fn spool_dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(d) = env("BIGBRAIN_SPOOL_DIR") {
        return PathBuf::from(d);
    }
    if let Some(x) = env("XDG_STATE_HOME") {
        return PathBuf::from(x).join("bigbrain/events");
    }
    let home = env("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".local/state/bigbrain/events")
}

/// True when `BIGBRAIN_DEBUG=1`.
pub fn debug_enabled() -> bool {
    std::env::var("BIGBRAIN_DEBUG").is_ok_and(|v| v == "1")
}

/// Debug tap (`BIGBRAIN_DEBUG=1`): appends every envelope the live loop sees,
/// plus one-line notes from the adapters, to `<spool_dir>/<session>.tap.jsonl`
/// (mode 0600). Cheap to clone; all clones share one file.
#[derive(Clone, Debug)]
pub struct DebugTap {
    file: Arc<std::sync::Mutex<File>>,
}

impl DebugTap {
    /// Open the tap for `session`, or `None` when debugging is off or the file
    /// cannot be created (the tap never blocks the UI).
    pub fn open(session: &str) -> Option<Self> {
        if !debug_enabled() {
            return None;
        }
        Self::open_in(&spool_dir(), session)
    }

    /// [`DebugTap::open`] with an explicit directory, ignoring the env switch (tests).
    pub fn open_in(dir: &Path, session: &str) -> Option<Self> {
        if !valid_session(session) {
            return None;
        }
        ensure_dir(dir).ok()?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(dir.join(format!("{session}.tap.jsonl")))
            .ok()?;
        Some(Self {
            file: Arc::new(std::sync::Mutex::new(file)),
        })
    }

    fn write(&self, mut line: Vec<u8>) {
        line.push(b'\n');
        if let Ok(mut f) = self.file.lock() {
            let _ = f.write_all(&line);
        }
    }

    /// Record one envelope exactly as the reducer receives it.
    pub fn envelope(&self, env: &Envelope) {
        if let Ok(line) = serde_json::to_vec(env) {
            self.write(line);
        }
    }

    /// Record a one-line adapter note: `{"ts_ms":..,"debug":"<what>", ...fields}`.
    pub fn note(&self, what: &str, fields: serde_json::Value) {
        let mut obj = serde_json::Map::new();
        obj.insert("ts_ms".into(), now_ms().into());
        obj.insert("debug".into(), what.into());
        if let serde_json::Value::Object(m) = fields {
            obj.extend(m);
        }
        if let Ok(line) = serde_json::to_vec(&obj) {
            self.write(line);
        }
    }
}

/// Create `dir` (and parents) with mode 0700. A directory that already exists
/// is left as it is.
pub fn ensure_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

/// Session ids are `^[A-Za-z0-9_-]{1,64}$`, so they can never escape the spool dir.
pub fn valid_session(session: &str) -> bool {
    (1..=64).contains(&session.len())
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Path of the spool file for `session` inside `dir`.
pub fn spool_path(dir: &Path, session: &str) -> io::Result<PathBuf> {
    if !valid_session(session) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid session id (use 1-64 of A-Z a-z 0-9 _ -)",
        ));
    }
    Ok(dir.join(format!("{session}.jsonl")))
}

/// Appends events to a session spool file (O_APPEND, mode 0600).
#[derive(Debug)]
pub struct SpoolWriter {
    file: File,
    path: PathBuf,
}

impl SpoolWriter {
    /// Open the spool file for `session` in [`spool_dir`].
    pub fn open(session: &str) -> io::Result<Self> {
        Self::open_in(&spool_dir(), session)
    }

    /// Like [`SpoolWriter::open`] with an explicit directory.
    pub fn open_in(dir: &Path, session: &str) -> io::Result<Self> {
        let path = spool_path(dir, session)?;
        ensure_dir(dir)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)?;
        Ok(Self { file, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stamp the event with the current time and append it as one line.
    pub fn append(&mut self, event: &Event) -> io::Result<()> {
        self.append_at(now_ms(), event)
    }

    /// Like [`SpoolWriter::append`] with an explicit timestamp (tests, replay).
    pub fn append_at(&mut self, ts_ms: u64, event: &Event) -> io::Result<()> {
        let env = Envelope {
            ts_ms,
            event: sanitize_event(event.clone(), FIELD_MAX),
        };
        let mut line = serde_json::to_vec(&env).map_err(io::Error::other)?;
        line.push(b'\n');
        self.write_line(&line)
    }

    /// Write one already-encoded, newline-terminated line, refusing oversize ones.
    fn write_line(&mut self, line: &[u8]) -> io::Result<()> {
        if line.len() > MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("event line exceeds {MAX_LINE_BYTES} bytes"),
            ));
        }
        // One write call per line keeps O_APPEND writes from interleaving.
        self.file.write_all(line)
    }
}

// ---------------------------------------------------------------------------
// Reader and watcher
// ---------------------------------------------------------------------------

/// How much of the file tail to scan when attaching or folding history.
const TAIL_BYTES: u64 = 1 << 20;

/// Reads complete lines from a spool file, tracking a byte offset.
#[derive(Debug)]
pub struct SpoolReader {
    path: PathBuf,
    offset: u64,
    skipped: usize,
}

impl SpoolReader {
    /// `from_end = true` starts after the last complete line already in the
    /// file, so old history is not replayed as live events.
    pub fn new(path: impl Into<PathBuf>, from_end: bool) -> Self {
        let path = path.into();
        let offset = if from_end { end_of_complete(&path) } else { 0 };
        Self {
            path,
            offset,
            skipped: 0,
        }
    }

    /// Lines skipped so far (malformed or unknown event type).
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Read newly appended complete lines. A missing file yields nothing; a
    /// file shorter than the offset (truncated or rotated) restarts from 0.
    pub fn poll(&mut self) -> Vec<Envelope> {
        let Ok(mut f) = File::open(&self.path) else {
            return vec![];
        };
        let Ok(len) = f.metadata().map(|m| m.len()) else {
            return vec![];
        };
        if len < self.offset {
            self.offset = 0;
        }
        if len == self.offset || f.seek(SeekFrom::Start(self.offset)).is_err() {
            return vec![];
        }
        let mut buf = Vec::new();
        if f.take(len - self.offset).read_to_end(&mut buf).is_err() {
            return vec![];
        }
        let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else {
            return vec![];
        };
        self.offset += (last_nl + 1) as u64;
        let mut out = Vec::new();
        for raw in buf[..last_nl].split(|&b| b == b'\n') {
            if raw.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match std::str::from_utf8(raw).ok().and_then(parse_line) {
                Some(env) => out.push(env),
                None => self.skipped += 1,
            }
        }
        out
    }

    /// Last known Working/Idle per half, Quota per pool and StandIn from the
    /// last `window_ms` of history. For initial state only: apply these to a
    /// fresh reducer, then follow live with [`SpoolReader::poll`].
    pub fn fold_recent(&self, window_ms: u64) -> Vec<Envelope> {
        fold_recent_at(&self.path, now_ms(), window_ms)
    }
}

fn read_tail(path: &Path) -> Option<(Vec<u8>, u64)> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(len - start).read_to_end(&mut buf).ok()?;
    Some((buf, start))
}

/// Offset just after the last newline in the file (0 if none).
fn end_of_complete(path: &Path) -> u64 {
    match read_tail(path) {
        Some((buf, start)) => buf
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(start, |i| start + i as u64 + 1),
        None => 0,
    }
}

/// [`SpoolReader::fold_recent`] with an explicit clock.
pub fn fold_recent_at(path: &Path, now: u64, window_ms: u64) -> Vec<Envelope> {
    let Some((buf, _)) = read_tail(path) else {
        return vec![];
    };
    let cutoff = now.saturating_sub(window_ms);
    let mut keep: Vec<(String, Envelope)> = Vec::new();
    let end = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    for raw in buf[..end].split(|&b| b == b'\n') {
        let Some(env) = std::str::from_utf8(raw).ok().and_then(parse_line) else {
            continue;
        };
        if env.ts_ms < cutoff {
            continue;
        }
        let key = match &env.event {
            Event::Working { half } | Event::Idle { half } => format!("state:{half:?}"),
            Event::Quota { pool, .. } => format!("quota:{pool:?}"),
            Event::StandIn { .. } => "stand_in".to_string(),
            Event::HalfStatus { half, .. } => format!("status:{half:?}"),
            Event::AnswerReady { .. } => "answer".to_string(),
            Event::UserPrompt { .. } => "prompt".to_string(),
            _ => continue,
        };
        keep.retain(|(k, _)| *k != key);
        keep.push((key, env));
    }
    keep.into_iter().map(|(_, e)| e).collect()
}

/// Stops the watcher thread when dropped.
#[derive(Debug)]
pub struct WatchHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl SpoolReader {
    /// Attach live to `path` (history is not replayed) and send every new
    /// event to `tx` from a background thread.
    pub fn watch(path: impl Into<PathBuf>, tx: Sender<Envelope>) -> io::Result<WatchHandle> {
        Self::watch_reader(Self::new(path, true), tx)
    }

    /// Like [`SpoolReader::watch`] for an existing reader (any start offset).
    ///
    /// Uses `notify` on the parent directory to wake early, plus a
    /// [`POLL_INTERVAL`] fallback because FSEvents can coalesce or miss events.
    pub fn watch_reader(mut reader: SpoolReader, tx: Sender<Envelope>) -> io::Result<WatchHandle> {
        use notify::{RecursiveMode, Watcher};
        let (wake_tx, wake_rx) = channel::<()>();
        let mut watcher = notify::recommended_watcher(move |_res| {
            let _ = wake_tx.send(());
        })
        .ok();
        if let (Some(w), Some(parent)) = (watcher.as_mut(), reader.path.parent()) {
            let _ = w.watch(parent, RecursiveMode::NonRecursive);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("bigbrain-spool-watch".into())
            .spawn(move || {
                let _keep_alive = watcher;
                while !stop2.load(Ordering::Relaxed) {
                    for env in reader.poll() {
                        if tx.send(env).is_err() {
                            return;
                        }
                    }
                    match wake_rx.recv_timeout(POLL_INTERVAL) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                        // Watcher gone: keep polling on the timer alone.
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            std::thread::sleep(POLL_INTERVAL);
                        }
                    }
                }
            })?;
        Ok(WatchHandle {
            stop,
            thread: Some(thread),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn partner_id_falls_back_to_neon_term() {
        assert_eq!(
            pick_partner_id(Some("p1"), Some("n1")).as_deref(),
            Some("p1")
        );
        assert_eq!(pick_partner_id(None, Some("n1")).as_deref(), Some("n1"));
        assert_eq!(
            pick_partner_id(Some("  "), Some(" n1 ")).as_deref(),
            Some("n1")
        );
        assert_eq!(pick_partner_id(Some(""), None), None);
    }

    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn json_shape_is_stable() {
        let env = Envelope {
            ts_ms: 5,
            event: Event::LimbStart {
                id: "l1".into(),
                half: Half::Neon,
                pool: Pool::AgyClaude,
                model: "m".into(),
                job: "j".into(),
            },
        };
        let s = serde_json::to_string(&env).unwrap();
        assert_eq!(
            s,
            r#"{"ts_ms":5,"event":{"type":"limb_start","id":"l1","half":"neon","pool":"agy_claude","model":"m","job":"j"}}"#
        );
        assert_eq!(parse_line(&s), Some(env));
    }

    #[test]
    fn round_trip_writer_to_reader() {
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s-1").unwrap();
        let mut r = SpoolReader::new(w.path().to_path_buf(), false);
        assert!(r.poll().is_empty());
        w.append_at(1, &Event::Working { half: Half::Opus })
            .unwrap();
        w.append_at(
            2,
            &Event::PartnerMsg {
                from: Half::Opus,
                to: Half::Neon,
                gist: "hello".into(),
            },
        )
        .unwrap();
        let got = r.poll();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].ts_ms, 1);
        assert!(matches!(got[1].event, Event::PartnerMsg { .. }));
        assert!(r.poll().is_empty());
    }

    #[test]
    fn perms_are_private() {
        let d = dir();
        let sub = d.path().join("a/b");
        let w = SpoolWriter::open_in(&sub, "s").unwrap();
        let dm = fs::metadata(&sub).unwrap().permissions().mode() & 0o777;
        let fm = fs::metadata(w.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(dm, 0o700);
        assert_eq!(fm, 0o600);
    }

    #[test]
    fn invalid_session_ids_rejected() {
        let d = dir();
        for bad in ["", "../x", "a/b", "a b", "é", &"x".repeat(65)] {
            assert!(SpoolWriter::open_in(d.path(), bad).is_err(), "{bad:?}");
        }
        assert!(SpoolWriter::open_in(d.path(), &"x".repeat(64)).is_ok());
    }

    #[test]
    fn long_fields_are_cut_to_field_max() {
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        w.append(&Event::UserPrompt {
            gist: "x".repeat(5000),
        })
        .unwrap();
        let len = fs::metadata(w.path()).unwrap().len();
        assert!(len < 400, "gist must be cut to 200 chars, got {len}");
    }

    #[test]
    fn five_thousand_byte_line_refused() {
        // Sanitised events can never reach the cap (fields are cut to 200
        // chars), so the guard is tested on the raw line writer.
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        let mut line = vec![b'x'; 4999];
        line.push(b'\n');
        let err = w.write_line(&line).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::metadata(w.path()).unwrap().len(), 0);
    }

    #[test]
    fn truncation_resets_offset() {
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        let mut r = SpoolReader::new(w.path().to_path_buf(), false);
        for i in 0..5 {
            w.append_at(i, &Event::Idle { half: Half::Opus }).unwrap();
        }
        assert_eq!(r.poll().len(), 5);
        let big = r.offset();
        File::create(w.path()).unwrap(); // truncate
        assert!(r.poll().is_empty());
        let mut w2 = SpoolWriter::open_in(d.path(), "s").unwrap();
        w2.append_at(9, &Event::Working { half: Half::Neon })
            .unwrap();
        let got = r.poll();
        assert_eq!(got.len(), 1);
        assert!(r.offset() < big);
    }

    #[test]
    fn partial_lines_wait_for_newline() {
        let d = dir();
        let p = d.path().join("s.jsonl");
        let mut f = File::create(&p).unwrap();
        let mut r = SpoolReader::new(p.clone(), false);
        f.write_all(br#"{"ts_ms":1,"event":{"type":"idle","half":"opus"}"#)
            .unwrap();
        assert!(r.poll().is_empty());
        f.write_all(b"}\n").unwrap();
        assert_eq!(r.poll().len(), 1);
    }

    #[test]
    fn unknown_and_malformed_lines_skipped_and_counted() {
        let d = dir();
        let p = d.path().join("s.jsonl");
        fs::write(
            &p,
            concat!(
                "not json\n",
                "{\"ts_ms\":1,\"event\":{\"type\":\"from_the_future\",\"x\":1}}\n",
                "{\"ts_ms\":2,\"event\":{\"type\":\"idle\",\"half\":\"neon\"}}\n",
                "{\"ts_ms\":3}\n",
                "\n",
            ),
        )
        .unwrap();
        let mut r = SpoolReader::new(p, false);
        let got = r.poll();
        assert_eq!(got.len(), 1);
        assert_eq!(r.skipped(), 3);
    }

    #[test]
    fn from_end_does_not_replay_history() {
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        w.append_at(1, &Event::Working { half: Half::Opus })
            .unwrap();
        let mut r = SpoolReader::new(w.path().to_path_buf(), true);
        assert!(r.poll().is_empty());
        w.append_at(2, &Event::Idle { half: Half::Opus }).unwrap();
        let got = r.poll();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].ts_ms, 2);
    }

    #[test]
    fn fold_recent_keeps_last_state_inside_window() {
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        w.append_at(100, &Event::Working { half: Half::Opus })
            .unwrap();
        w.append_at(2000, &Event::Idle { half: Half::Opus })
            .unwrap();
        w.append_at(2100, &Event::Working { half: Half::Neon })
            .unwrap();
        w.append_at(
            2200,
            &Event::Quota {
                pool: Pool::Gemini,
                remaining_pct: Some(80),
                stale: false,
                resets_at: None,
            },
        )
        .unwrap();
        w.append_at(2300, &Event::UserPrompt { gist: "x".into() })
            .unwrap();
        w.append_at(10, &Event::Idle { half: Half::Neon }).unwrap(); // too old
        let got = fold_recent_at(w.path(), 3000, 1500);
        let kinds: Vec<_> = got.iter().map(|e| e.event.clone()).collect();
        assert_eq!(kinds.len(), 4);
        assert!(kinds.contains(&Event::UserPrompt { gist: "x".into() }));
        assert!(kinds.contains(&Event::Idle { half: Half::Opus }));
        assert!(kinds.contains(&Event::Working { half: Half::Neon }));
        assert!(matches!(kinds[2], Event::Quota { .. }));
    }

    #[test]
    fn watch_delivers_new_events_only() {
        let d = dir();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        w.append_at(1, &Event::Working { half: Half::Opus })
            .unwrap();
        let (tx, rx) = channel();
        let _h = SpoolReader::watch(w.path().to_path_buf(), tx).unwrap();
        w.append_at(2, &Event::Idle { half: Half::Opus }).unwrap();
        let env = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(env.ts_ms, 2);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn sanitize_collapses_and_strips() {
        assert_eq!(sanitize_summary("a \n\t b\u{7}c   d", 80), "a bc d");
        assert_eq!(sanitize_summary("abcdefghij", 5), "abcd…");
        assert_eq!(sanitize_summary("abc", 3), "abc");
        assert_eq!(sanitize_summary("abc", 0), "");
    }

    #[test]
    fn sanitize_redacts_secrets() {
        let cases = [
            "use sk-abcdefghijklmnop1234 now",
            "token ghp_abcdefghijklmnopqrstuvwx ok",
            "github_pat_11ABCDEFG0abcdefghijkl_xyz here",
            "key AKIAIOSFODNN7EXAMPLE here",
            "Authorization: Bearer abc.def.ghi",
            "blob 0123456789abcdef0123456789abcdef0123456789 end",
            "MY_API_TOKEN=hunter2 run",
            "db_password=hunter2",
            "STRIPE_KEY=abc",
            "client_secret=zzz",
        ];
        for c in cases {
            let out = sanitize_summary(c, 200);
            assert!(out.contains(REDACTED), "{c} -> {out}");
            for leak in [
                "abcdefghijklmnop1234",
                "ghp_abc",
                "11ABCDEFG0",
                "IOSFODNN7",
                "abc.def.ghi",
                "0123456789abcdef0123",
                "hunter2",
                "=abc",
                "=zzz",
            ] {
                assert!(!out.contains(leak), "{c} -> {out} leaks {leak}");
            }
        }
    }

    #[test]
    fn sanitize_leaves_normal_text() {
        let t = "reading hook docs in src/telemetry/mod.rs, 3 files";
        assert_eq!(sanitize_summary(t, 80), t);
        let p = "/some/very/long/path/that/goes/on/and/on/for/a/while/yes/indeed";
        assert_eq!(sanitize_summary(p, 200), p);
        assert_eq!(sanitize_summary("sk-", 20), "sk-");
    }
}
