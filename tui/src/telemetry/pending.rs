//! The authoritative "what is this permission prompt about" side file.
//!
//! The approvals bar never trusts command text parsed off a pane: a command
//! can contain fake rules, forged headers or be longer than the window. Each
//! half instead writes the FULL, untruncated command of the tool call that is
//! about to be asked about to a private file, and the TUI reads that.
//!
//! File: `<spool dir>/<session>.<half>.pending` (`half` is `opus` or `neon`),
//! mode 0600, replaced atomically (temp file + rename). JSON object:
//!
//! ```text
//! { "ts_ms": 1700000000000,   // wall clock ms when the call was announced
//!   "seq": 7,                 // optional, writer's own counter
//!   "tool": "Bash",           // tool name
//!   "cmd": "git push",        // FULL command text, never truncated
//!   "cmds": ["git push"] }    // every promptable call (more than one = ambiguous)
//! ```
//!
//! Optional fields a writer may add: `too_long` (the command did not fit and
//! `cmd` is only a stub) and `calls` (the Claude hook's own bookkeeping).
//! Readers ignore unknown fields. A file over [`MAX_BYTES`] counts as too long.

use super::{Half, ensure_dir, now_ms, spool_dir, valid_session};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Largest side file the TUI will read (and the hook will write in full).
pub const MAX_BYTES: u64 = 64 * 1024;
/// Characters of each command kept when a record does not fit in [`MAX_BYTES`].
const STUB_CHARS: usize = 400;

/// One tool call a hook announced (the Claude hook's bookkeeping).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingCall {
    pub id: String,
    /// Made by a subagent (several can be outstanding at once).
    #[serde(default)]
    pub sub: bool,
    pub ts_ms: u64,
    pub tool: String,
    pub cmd: String,
}

/// What a half is about to ask permission for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingCmd {
    pub ts_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(default)]
    pub tool: String,
    /// The full command text.
    #[serde(default)]
    pub cmd: String,
    /// Every promptable call; the TUI answers only when there is exactly one.
    #[serde(default)]
    pub cmds: Vec<String>,
    /// `cmd` is a stub because the real text did not fit.
    #[serde(default, skip_serializing_if = "is_false")]
    pub too_long: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<PendingCall>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl PendingCmd {
    /// A record for one call.
    pub fn single(ts_ms: u64, tool: &str, cmd: &str) -> Self {
        Self {
            ts_ms,
            seq: None,
            tool: tool.to_string(),
            cmd: cmd.to_string(),
            cmds: vec![cmd.to_string()],
            too_long: false,
            calls: vec![],
        }
    }
}

fn half_name(half: Half) -> &'static str {
    match half {
        Half::Opus => "opus",
        Half::Neon => "neon",
    }
}

/// Path of the side file, or an error for an unsafe session id.
pub fn pending_path(dir: &Path, session: &str, half: Half) -> io::Result<PathBuf> {
    if !valid_session(session) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid session id",
        ));
    }
    Ok(dir.join(format!("{session}.{}.pending", half_name(half))))
}

fn shrink(p: &PendingCmd) -> PendingCmd {
    let cut = |s: &str| s.chars().take(STUB_CHARS).collect::<String>();
    let mut q = p.clone();
    q.too_long = true;
    q.cmd = cut(&p.cmd);
    q.cmds = p.cmds.iter().map(|c| cut(c)).collect();
    for c in &mut q.calls {
        c.cmd = cut(&c.cmd);
    }
    q
}

/// Write the side file for `half` in the spool directory.
pub fn write_pending(session: &str, half: Half, p: &PendingCmd) -> io::Result<()> {
    write_pending_in(&spool_dir(), session, half, p)
}

/// [`write_pending`] with an explicit directory. Private (0600), atomic.
pub fn write_pending_in(dir: &Path, session: &str, half: Half, p: &PendingCmd) -> io::Result<()> {
    let path = pending_path(dir, session, half)?;
    let mut body = serde_json::to_vec(p).map_err(io::Error::other)?;
    if body.len() as u64 > MAX_BYTES {
        body = serde_json::to_vec(&shrink(p)).map_err(io::Error::other)?;
    }
    let _ = ensure_dir(dir);
    let tmp = dir.join(format!(
        ".{session}.{}.pending.{}.tmp",
        half_name(half),
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp);
    let res = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
        f.write_all(&body)?;
        f.sync_all().ok();
        fs::rename(&tmp, &path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// Read-modify-write the side file under an exclusive lock, so hooks running
/// at the same moment (parallel tool calls) cannot lose each other's update.
/// `f` gets the current record and returns the new one (`None` clears it).
pub fn update_pending_in(
    dir: &Path,
    session: &str,
    half: Half,
    f: impl FnOnce(Option<PendingCmd>) -> Option<PendingCmd>,
) -> io::Result<()> {
    let _ = pending_path(dir, session, half)?;
    let _ = ensure_dir(dir);
    let lock_path = dir.join(format!(".{session}.{}.pending.lock", half_name(half)));
    // Never follow a symlink planted at the lock path (it could point at a
    // file the writer should not touch). `create` + `write` on a missing path
    // is the only case allowed to proceed without an existing plain file.
    match fs::symlink_metadata(&lock_path) {
        Ok(m) if !m.is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "lock path is not a plain file",
            ));
        }
        _ => {}
    }
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&lock_path)?;
    if !lock.metadata().is_ok_and(|m| m.is_file()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "lock path is not a plain file",
        ));
    }
    // A lock that cannot be taken must not stop the update.
    let _ = lock.lock();
    let next = f(read_pending_in(dir, session, half));
    let res = match next {
        Some(p) => write_pending_in(dir, session, half, &p),
        None => {
            clear_pending_in(dir, session, half);
            Ok(())
        }
    };
    let _ = lock.unlock();
    res
}

/// Read the side file for `half` from the spool directory.
pub fn read_pending(session: &str, half: Half) -> Option<PendingCmd> {
    read_pending_in(&spool_dir(), session, half)
}

/// [`read_pending`] with an explicit directory. `None` when the file is
/// missing, is not a plain file, or does not parse. A file over [`MAX_BYTES`]
/// comes back as a `too_long` stub.
pub fn read_pending_in(dir: &Path, session: &str, half: Half) -> Option<PendingCmd> {
    let path = pending_path(dir, session, half).ok()?;
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    if meta.len() > MAX_BYTES {
        return Some(PendingCmd {
            ts_ms: now_ms(),
            too_long: true,
            ..PendingCmd::default()
        });
    }
    let mut text = String::new();
    fs::File::open(&path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

/// Remove the side file for `half` from the spool directory.
pub fn clear_pending(session: &str, half: Half) {
    clear_pending_in(&spool_dir(), session, half);
}

/// [`clear_pending`] with an explicit directory.
pub fn clear_pending_in(dir: &Path, session: &str, half: Half) {
    if let Ok(path) = pending_path(dir, session, half) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_private_and_untruncated() {
        let d = tempfile::tempdir().unwrap();
        let long = format!("echo {}", "x".repeat(5000));
        let p = PendingCmd::single(5, "Bash", &long);
        write_pending_in(d.path(), "s1", Half::Opus, &p).unwrap();
        let path = pending_path(d.path(), "s1", Half::Opus).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(read_pending_in(d.path(), "s1", Half::Opus), Some(p));
        assert!(read_pending_in(d.path(), "s1", Half::Neon).is_none());
        clear_pending_in(d.path(), "s1", Half::Opus);
        assert!(read_pending_in(d.path(), "s1", Half::Opus).is_none());
        // No temp files are left behind.
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn lock_file_is_never_followed_through_a_symlink() {
        let d = tempfile::tempdir().unwrap();
        let victim = d.path().join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        let lock = d.path().join(".s1.opus.pending.lock");
        std::os::unix::fs::symlink(&victim, &lock).unwrap();
        let r = update_pending_in(d.path(), "s1", Half::Opus, |_| {
            Some(PendingCmd::single(1, "Bash", "ls"))
        });
        assert!(r.is_err());
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        assert!(read_pending_in(d.path(), "s1", Half::Opus).is_none());
        // A normal lock is created 0600 and works.
        fs::remove_file(&lock).unwrap();
        update_pending_in(d.path(), "s1", Half::Opus, |_| {
            Some(PendingCmd::single(1, "Bash", "ls"))
        })
        .unwrap();
        assert_eq!(
            fs::metadata(&lock).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(read_pending_in(d.path(), "s1", Half::Opus).is_some());
    }

    #[test]
    fn bad_session_ids_never_touch_the_disk() {
        let d = tempfile::tempdir().unwrap();
        let p = PendingCmd::single(1, "Bash", "ls");
        for s in ["", "../x", "a/b", "a.b", &"x".repeat(65)] {
            assert!(write_pending_in(d.path(), s, Half::Opus, &p).is_err());
            assert!(read_pending_in(d.path(), s, Half::Opus).is_none());
        }
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn oversize_is_marked_too_long() {
        let d = tempfile::tempdir().unwrap();
        let p = PendingCmd::single(1, "Bash", &"y".repeat(200_000));
        write_pending_in(d.path(), "s1", Half::Opus, &p).unwrap();
        let r = read_pending_in(d.path(), "s1", Half::Opus).unwrap();
        assert!(r.too_long);
        // A foreign oversize file is too long as well.
        let path = pending_path(d.path(), "s1", Half::Neon).unwrap();
        fs::write(&path, vec![b' '; 70_000]).unwrap();
        assert!(
            read_pending_in(d.path(), "s1", Half::Neon)
                .unwrap()
                .too_long
        );
    }

    #[test]
    fn garbage_and_foreign_fields_are_handled() {
        let d = tempfile::tempdir().unwrap();
        let path = pending_path(d.path(), "s1", Half::Neon).unwrap();
        fs::write(&path, "not json").unwrap();
        assert!(read_pending_in(d.path(), "s1", Half::Neon).is_none());
        fs::write(
            &path,
            r#"{"ts_ms":9,"tool":"run_command","cmd":"ls","cmds":["ls"],"extra":1}"#,
        )
        .unwrap();
        let r = read_pending_in(d.path(), "s1", Half::Neon).unwrap();
        assert_eq!((r.ts_ms, r.cmd.as_str(), r.cmds.len()), (9, "ls", 1));
    }
}
