//! Clipboard image paste and drag-and-drop file attachments.
//!
//! Pasted clipboard images and converted images (HEIC/HEIF/TIFF/BMP) are
//! always saved as PNGs under `<spool_dir>/pastes/<session>/`. The folder
//! survives plain TUI detach (so running agent panes can still read the file),
//! is removed on pair stop (`Q Q`), and stale folders (>24h) are pruned on
//! startup.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// Paste folders older than this are removed on TUI startup.
pub const STALE_PASTE_AGE: Duration = Duration::from_secs(24 * 3600);

/// Maximum time to wait for a clipboard or image-conversion command.
const CMD_TIMEOUT: Duration = Duration::from_secs(5);

/// A single attached file represented as a chip in the input box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub label: String,
    pub path: PathBuf,
    pub is_image: bool,
}

/// Background job for clipboard image paste or drag-drop batch with conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentJob {
    Clipboard {
        dir: PathBuf,
        seq: usize,
    },
    DropBatch {
        dir: PathBuf,
        start_seq: usize,
        paths: Vec<PathBuf>,
    },
}

/// One resolved attachment ready to be inserted into `InputBuf`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachedItem {
    pub path: PathBuf,
    pub is_image: bool,
    pub seq: usize,
}

/// Result of a background [`AttachmentJob`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentResult {
    Clipboard(Result<AttachedItem, String>),
    DropBatch {
        items: Vec<AttachedItem>,
        failed_conv: bool,
    },
}

/// Execute a background attachment job off the UI thread.
pub fn run_attachment_job(job: AttachmentJob) -> AttachmentResult {
    match job {
        AttachmentJob::Clipboard { dir, seq } => {
            AttachmentResult::Clipboard(save_clipboard_image(&dir, seq).map(|path| AttachedItem {
                path,
                is_image: true,
                seq,
            }))
        }
        AttachmentJob::DropBatch {
            dir,
            start_seq,
            paths,
        } => {
            let mut items = Vec::with_capacity(paths.len());
            let mut seq = start_seq;
            let mut failed_conv = false;
            for path in paths {
                let is_image = is_image_ext(&path);
                let final_path = if needs_png_conversion(&path) {
                    match convert_to_png(&path, &dir, seq) {
                        Ok(png) => png,
                        Err(_) => {
                            failed_conv = true;
                            continue;
                        }
                    }
                } else {
                    path
                };
                items.push(AttachedItem {
                    path: final_path,
                    is_image,
                    seq,
                });
                if is_image {
                    seq += 1;
                }
            }
            AttachmentResult::DropBatch { items, failed_conv }
        }
    }
}

/// A real chip inside [`crate::input::InputBuf`]: char range `[start, end)`.
///
/// Hand-typed text like `[Image #1]` has no `ChipSpan`, so it is never treated
/// as a chip or expanded to a file path on send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChipSpan {
    pub start: usize,
    pub end: usize,
    pub path: PathBuf,
    pub is_image: bool,
}

/// FNV-1a 32-bit hash for deterministic collision-free session directory suffixes.
fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn safe_session(session: &str) -> String {
    if session.is_empty() {
        return "default".to_string();
    }
    let s: String = session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let hash = fnv1a_32(session.as_bytes());
    format!("{s}-{hash:08x}")
}

/// Update a `.touch` stamp file inside `dir` so recent activity is visible.
fn touch_paste_dir(dir: &Path) {
    let _ = fs::write(dir.join(".touch"), b"");
}

/// Newest modification time across `dir` itself and all entries directly inside it.
fn newest_mtime(dir: &Path) -> Option<SystemTime> {
    let mut newest = fs::metadata(dir).ok()?.modified().ok()?;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(m) = entry.metadata().and_then(|meta| meta.modified())
                && m > newest
            {
                newest = m;
            }
        }
    }
    Some(newest)
}

/// Root folder holding per-session paste directories.
pub fn pastes_root(spool_dir: &Path) -> PathBuf {
    spool_dir.join("pastes")
}

/// Per-session folder where pasted and converted PNGs live.
pub fn paste_dir(spool_dir: &Path, session: &str) -> PathBuf {
    pastes_root(spool_dir).join(safe_session(session))
}

/// Remove a session's paste folder (called on pair stop, not plain detach).
pub fn remove_session_pastes(spool_dir: &Path, session: &str) {
    let dir = paste_dir(spool_dir, session);
    let _ = fs::remove_dir_all(dir);
}

/// Remove any paste session directory whose newest activity is older than `max_age`.
/// Skips `active_session` (if provided) so a live >24h pair is never pruned.
pub fn prune_stale_pastes(spool_dir: &Path, max_age: Duration, active_session: Option<&str>) {
    prune_stale_pastes_at(spool_dir, max_age, SystemTime::now(), active_session);
}

/// [`prune_stale_pastes`] with an explicit clock (for tests).
pub fn prune_stale_pastes_at(
    spool_dir: &Path,
    max_age: Duration,
    now: SystemTime,
    active_session: Option<&str>,
) {
    let root = pastes_root(spool_dir);
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    let active_dir = active_session.map(safe_session);
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if let Some(active) = active_dir.as_deref()
            && entry.file_name().to_str() == Some(active)
        {
            continue;
        }
        let Some(modified) = newest_mtime(&path) else {
            continue;
        };
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        if age > max_age {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Format an attachment path for the outgoing message (double-quoted if needed).
pub fn format_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    if s.chars()
        .any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\')
    {
        let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        s.into_owned()
    }
}

/// Build the chip label for an attachment.
pub fn chip_label(path: &Path, is_image: bool, image_seq: usize) -> String {
    if is_image {
        format!("[Image #{image_seq}]")
    } else {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("file");
        format!("[File: {name}]")
    }
}

/// True for image extensions that Claude models reject and must be converted to PNG.
pub fn needs_png_conversion(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "heic" | "heif" | "tiff" | "tif" | "bmp"
    )
}

/// True for common image file extensions.
pub fn is_image_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "heic" | "heif" | "tiff" | "tif" | "bmp"
    )
}

/// Run a child process with a wall-clock timeout; kills it if it hangs.
fn wait_with_timeout(cmd: &mut Command, timeout: Duration) -> Result<bool, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to run command: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("clipboard timed out".to_string());
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("wait failed: {e}"));
            }
        }
    }
}

fn non_empty_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Atomically claim the first unused `<prefix>-N.png` in `dir`, starting at
/// `start`. The empty file is created with `create_new`, so an existing file
/// (from an earlier TUI run) is never overwritten and two claims never collide.
fn claim_free_png(dir: &Path, prefix: &str, start: usize) -> Result<PathBuf, String> {
    for n in start.max(1)..start.max(1).saturating_add(100_000) {
        let path = dir.join(format!("{prefix}-{n}.png"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("cannot create paste file: {e}")),
        }
    }
    Err("no free paste file name".to_string())
}

/// Convert an image file (HEIC/HEIF/TIFF/BMP) to PNG inside `dir`.
pub fn convert_to_png(src: &Path, dir: &Path, seq: usize) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create paste dir: {e}"))?;
    let dest = claim_free_png(dir, "image", seq)?;
    let ok = run_convert_cmd(src, &dest)?;
    if ok && non_empty_file(&dest) {
        touch_paste_dir(dir);
        Ok(dest)
    } else {
        let _ = fs::remove_file(&dest);
        Err("image conversion failed".to_string())
    }
}

#[cfg(target_os = "macos")]
fn run_convert_cmd(src: &Path, dest: &Path) -> Result<bool, String> {
    let mut cmd = Command::new("sips");
    cmd.args(["-s", "format", "png"])
        .arg(src)
        .arg("--out")
        .arg(dest)
        .stdout(Stdio::null());
    wait_with_timeout(&mut cmd, CMD_TIMEOUT)
}

#[cfg(not(target_os = "macos"))]
fn run_convert_cmd(src: &Path, dest: &Path) -> Result<bool, String> {
    for bin in ["magick", "convert"] {
        let mut cmd = Command::new(bin);
        cmd.arg(src).arg(dest).stdout(Stdio::null());
        match wait_with_timeout(&mut cmd, CMD_TIMEOUT) {
            Ok(true) => return Ok(true),
            Ok(false) => continue,
            Err(_) => continue,
        }
    }
    Err("image converter not found".to_string())
}

/// Read an image from the system clipboard and save it as a PNG in `dir`.
pub fn save_clipboard_image(dir: &Path, seq: usize) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create paste dir: {e}"))?;
    let dest = claim_free_png(dir, "paste", seq)?;
    let res = save_clipboard_image_to(&dest, dir, seq);
    if res.is_ok() && non_empty_file(&dest) {
        touch_paste_dir(dir);
        Ok(dest)
    } else {
        let _ = fs::remove_file(&dest);
        Err(res.err().unwrap_or_else(|| "no image on clipboard".into()))
    }
}

#[cfg(target_os = "macos")]
fn save_clipboard_image_to(dest: &Path, dir: &Path, _seq: usize) -> Result<(), String> {
    let png_path = dest
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let png_script = format!(
        "set f to open for access (POSIX file \"{png_path}\") with write permission\n\
         set eof f to 0\n\
         try\n\
             write (the clipboard as «class PNGf») to f\n\
             close access f\n\
         on error errMsg\n\
             close access f\n\
             error errMsg\n\
         end try"
    );
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &png_script]).stdout(Stdio::null());
    if wait_with_timeout(&mut cmd, CMD_TIMEOUT).is_ok_and(|ok| ok) && non_empty_file(dest) {
        return Ok(());
    }
    let _ = fs::remove_file(dest);

    // Fallback: TIFF clipboard data converted to PNG via sips.
    let tiff = dir.join(format!(
        "{}.tiff",
        dest.file_stem().and_then(|n| n.to_str()).unwrap_or("paste")
    ));
    let tiff_path = tiff
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let tiff_script = format!(
        "set f to open for access (POSIX file \"{tiff_path}\") with write permission\n\
         set eof f to 0\n\
         try\n\
             write (the clipboard as «class TIFF») to f\n\
             close access f\n\
         on error errMsg\n\
             close access f\n\
             error errMsg\n\
         end try"
    );
    let mut cmd = Command::new("osascript");
    cmd.args(["-e", &tiff_script]).stdout(Stdio::null());
    let got_tiff =
        wait_with_timeout(&mut cmd, CMD_TIMEOUT).is_ok_and(|ok| ok) && non_empty_file(&tiff);
    if !got_tiff {
        let _ = fs::remove_file(&tiff);
        return Err("no image on clipboard".to_string());
    }
    let conv = run_convert_cmd(&tiff, dest);
    let _ = fs::remove_file(&tiff);
    match conv {
        Ok(true) if non_empty_file(dest) => Ok(()),
        _ => Err("failed to convert clipboard image".to_string()),
    }
}

#[cfg(not(target_os = "macos"))]
fn save_clipboard_image_to(dest: &Path, _dir: &Path, _seq: usize) -> Result<(), String> {
    let attempts: [(&str, &[&str]); 2] = [
        ("wl-paste", &["--no-newline", "--type", "image/png"]),
        (
            "xclip",
            &["-selection", "clipboard", "-t", "image/png", "-o"],
        ),
    ];
    let mut saw_tool = false;
    for (bin, args) in attempts {
        let file = fs::File::create(dest).map_err(|e| format!("cannot create paste file: {e}"))?;
        let mut cmd = Command::new(bin);
        cmd.args(args).stdout(Stdio::from(file));
        match wait_with_timeout(&mut cmd, CMD_TIMEOUT) {
            Ok(true) if non_empty_file(dest) => return Ok(()),
            Ok(_) => {
                saw_tool = true;
                let _ = fs::remove_file(dest);
            }
            Err(e) if e.contains("timed out") => {
                let _ = fs::remove_file(dest);
                return Err(e);
            }
            Err(_) => {
                let _ = fs::remove_file(dest);
            }
        }
    }
    if saw_tool {
        Err("no image on clipboard".to_string())
    } else {
        Err("clipboard tool not found".to_string())
    }
}

/// Percent-decode a UTF-8 URL path segment.
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Split a bracketed paste string into shell-style path tokens.
/// Handles single quotes, double quotes, and backslash-escaped characters.
pub fn tokenize_paths(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                in_token = true;
                if let Some(next) = chars.next() {
                    cur.push(next);
                } else {
                    cur.push('\\');
                }
            }
            '\'' => {
                in_token = true;
                for next in chars.by_ref() {
                    if next == '\'' {
                        break;
                    }
                    cur.push(next);
                }
            }
            '"' => {
                in_token = true;
                while let Some(next) = chars.next() {
                    if next == '"' {
                        break;
                    }
                    if next == '\\'
                        && let Some(esc) = chars.next()
                    {
                        cur.push(esc);
                        continue;
                    }
                    cur.push(next);
                }
            }
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            c => {
                in_token = true;
                cur.push(c);
            }
        }
    }
    if in_token {
        tokens.push(cur);
    }
    tokens
}

/// Parse a single token into a candidate `PathBuf`, expanding `file://` URLs
/// and leading `~/`. Returns `None` for non-path tokens (plain words/prose).
fn parse_path_token(tok: &str) -> Option<PathBuf> {
    if let Some(rest) = tok.strip_prefix("file://") {
        let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
        let decoded = percent_decode(path_part);
        let p = PathBuf::from(decoded);
        return p.is_absolute().then_some(p);
    }
    if let Some(rest) = tok.strip_prefix("~/") {
        let home = std::env::var_os("HOME")?;
        return Some(PathBuf::from(home).join(rest));
    }
    let p = PathBuf::from(tok);
    p.is_absolute().then_some(p)
}

/// Parse a bracketed paste consisting ONLY of one or more existing file paths.
/// Returns `None` if the paste is empty, contains non-path text, or any path
/// does not exist on disk.
pub fn parse_dropped_paths(text: &str) -> Option<Vec<PathBuf>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokenize_paths(trimmed);
    if tokens.is_empty() {
        return None;
    }
    let mut paths = Vec::with_capacity(tokens.len());
    for tok in tokens {
        let path = parse_path_token(&tok)?;
        if !path.exists() {
            return None;
        }
        paths.push(path);
    }
    Some(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claimed_paste_names_never_overwrite_earlier_images() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("paste-1.png");
        fs::write(&old, b"earlier image").unwrap();
        let a = claim_free_png(d.path(), "paste", 1).unwrap();
        let b = claim_free_png(d.path(), "paste", 1).unwrap();
        assert_eq!(a.file_name().unwrap(), "paste-2.png");
        assert_eq!(b.file_name().unwrap(), "paste-3.png");
        assert_eq!(fs::read(&old).unwrap(), b"earlier image");
    }

    #[test]
    fn tokenize_handles_escapes_and_quotes() {
        assert_eq!(
            tokenize_paths(r#"/tmp/My\ File.png '/tmp/a b.txt' "/tmp/c\"d.png""#),
            vec!["/tmp/My File.png", "/tmp/a b.txt", "/tmp/c\"d.png"]
        );
    }

    #[test]
    fn parse_dropped_paths_accepts_escaped_quoted_urls_unicode_and_newlines() {
        let dir = tempfile::tempdir().unwrap();
        let f1 = dir.path().join("My File.png");
        let f2 = dir.path().join("café shot.jpg");
        let f3 = dir.path().join("notes.txt");
        fs::write(&f1, b"png").unwrap();
        fs::write(&f2, b"jpg").unwrap();
        fs::write(&f3, b"txt").unwrap();

        let escaped = f1.to_string_lossy().replace(' ', "\\ ");
        let quoted = format!("'{}'", f2.to_string_lossy());
        let url = format!("file://{}", f3.to_string_lossy().replace(' ', "%20"));
        let paste = format!("{escaped}\n{quoted} {url}\n");

        let parsed = parse_dropped_paths(&paste).expect("should parse all existing paths");
        assert_eq!(parsed, vec![f1, f2, f3]);
    }

    #[test]
    fn parse_dropped_paths_rejects_missing_or_prose() {
        let dir = tempfile::tempdir().unwrap();
        let f1 = dir.path().join("real.png");
        fs::write(&f1, b"png").unwrap();
        let missing = dir.path().join("nope.png");

        assert!(parse_dropped_paths(&missing.to_string_lossy()).is_none());
        assert!(
            parse_dropped_paths(&format!(
                "{} {}",
                f1.to_string_lossy(),
                missing.to_string_lossy()
            ))
            .is_none()
        );
        assert!(parse_dropped_paths("just some normal prose").is_none());
        assert!(parse_dropped_paths("   \n  ").is_none());
    }

    #[test]
    fn extension_detection_for_conversion() {
        for name in ["a.heic", "A.HEIC", "b.heif", "c.tiff", "d.TIF", "e.bmp"] {
            assert!(needs_png_conversion(Path::new(name)), "{name}");
            assert!(is_image_ext(Path::new(name)), "{name}");
        }
        for name in ["a.png", "b.jpg", "c.jpeg", "d.webp", "e.gif"] {
            assert!(!needs_png_conversion(Path::new(name)), "{name}");
            assert!(is_image_ext(Path::new(name)), "{name}");
        }
        assert!(!is_image_ext(Path::new("notes.md")));
        assert!(!needs_png_conversion(Path::new("notes.md")));
    }

    #[test]
    fn format_path_quotes_spaces() {
        assert_eq!(format_path(Path::new("/tmp/a.png")), "/tmp/a.png");
        assert_eq!(
            format_path(Path::new("/tmp/my shot.png")),
            "\"/tmp/my shot.png\""
        );
    }

    #[test]
    fn safe_session_hash_avoids_collisions() {
        assert_ne!(safe_session("a/b"), safe_session("a_b"));
        assert_eq!(safe_session("a/b"), safe_session("a/b"));
        assert_eq!(safe_session(""), "default");
    }

    #[test]
    fn prune_stale_pastes_removes_only_old_dirs() {
        let spool = tempfile::tempdir().unwrap();
        let root = pastes_root(spool.path());
        let old_dir = root.join("old-session");
        let active_dir = root.join(safe_session("live-session"));
        let fresh_file_dir = root.join("old-dir-fresh-file");
        fs::create_dir_all(&old_dir).unwrap();
        fs::create_dir_all(&active_dir).unwrap();
        fs::create_dir_all(&fresh_file_dir).unwrap();

        // Advance `now` by 25h so old_dir looks stale, while active_dir is skipped.
        let future = SystemTime::now() + Duration::from_secs(25 * 3600);
        prune_stale_pastes_at(spool.path(), STALE_PASTE_AGE, future, Some("live-session"));
        assert!(!old_dir.exists());
        assert!(active_dir.exists());

        // A dir with an old directory mtime but a fresh file inside must NOT be pruned.
        fs::create_dir_all(&fresh_file_dir).unwrap();
        fs::write(fresh_file_dir.join("recent.png"), b"png").unwrap();
        let _ = Command::new("touch")
            .args(["-t", "202001010000"])
            .arg(&fresh_file_dir)
            .status();
        prune_stale_pastes_at(spool.path(), STALE_PASTE_AGE, SystemTime::now(), None);
        assert!(fresh_file_dir.exists());
    }
}
