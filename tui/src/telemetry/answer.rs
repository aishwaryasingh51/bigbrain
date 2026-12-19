//! Answer documents: the joint answer the relay delivers with
//! `bigbrain-tui answer`, stored beside the spool as
//! `<spool_dir>/<session>.answers/<id>.json` (file 0600, directory 0700,
//! written atomically). The spool event [`super::Event::AnswerReady`] only
//! carries the id and a gist; the TUI loads the document by id.

use super::{
    Event, FIELD_MAX, SpoolWriter, ensure_dir, now_ms, sanitize_summary, spool_dir, valid_session,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Largest markdown body accepted (bytes).
pub const MAX_MARKDOWN_BYTES: usize = 256 * 1024;
/// Largest text field of a disagreement or the prompt (bytes).
pub const MAX_FIELD_BYTES: usize = 4000;
/// Most disagreements kept per answer.
pub const MAX_DISAGREEMENTS: usize = 8;
/// Documents bigger than this on disk are refused.
const MAX_DOC_BYTES: u64 = (MAX_MARKDOWN_BYTES as u64) * 2 + 64 * 1024;

/// One point the halves disagreed on, with both views and reasons.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disagreement {
    pub topic: String,
    pub opus_view: String,
    pub opus_reason: String,
    pub neon_view: String,
    pub neon_reason: String,
}

/// The joint answer to one prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerDoc {
    pub id: String,
    pub ts_ms: u64,
    pub prompt: String,
    pub markdown: String,
    pub disagreements: Vec<Disagreement>,
}

/// Answer ids are `^[A-Za-z0-9_-]{1,64}$`, so they cannot escape the answers dir.
pub fn valid_answer_id(id: &str) -> bool {
    valid_session(id)
}

/// Remove ANSI/terminal escape sequences (CSI, OSC, other ESC pairs) and all
/// control characters except `\n` and `\t`. Use for anything drawn from a
/// document, since a document could otherwise drive the terminal.
pub fn strip_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x1b' => match it.next() {
                Some('[') => {
                    // CSI: parameters/intermediates, then a final byte 0x40..=0x7E.
                    for n in it.by_ref() {
                        if ('\x40'..='\x7e').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '^' | '_' | 'X') => {
                    // OSC/DCS/PM/APC/SOS: until BEL or ST (ESC \).
                    while let Some(n) = it.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' {
                            it.next();
                            break;
                        }
                    }
                }
                // Two-byte escape (ESC c, ESC 7 ...) or a dangling ESC: dropped.
                Some(_) | None => {}
            },
            '\n' | '\t' => out.push(c),
            c if c.is_control() || super::is_bidi(c) => {}
            c => out.push(c),
        }
    }
    out
}

impl Disagreement {
    fn clean(&mut self) {
        for f in [
            &mut self.topic,
            &mut self.opus_view,
            &mut self.opus_reason,
            &mut self.neon_view,
            &mut self.neon_reason,
        ] {
            *f = strip_escapes(f);
        }
    }
}

impl AnswerDoc {
    /// Strip escape sequences from every text field (applied on load).
    pub fn clean(&mut self) {
        // Transport wrappers (hc, pasted_content, footer) never reach the screen.
        self.prompt = super::footer::clean_prompt(&strip_escapes(&self.prompt));
        self.markdown = strip_escapes(&self.markdown);
        self.disagreements.iter_mut().for_each(Disagreement::clean);
    }
}

/// `<spool_dir>/<session>.answers`.
pub fn answers_dir(dir: &Path, session: &str) -> io::Result<PathBuf> {
    if !valid_session(session) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid session id (use 1-64 of A-Z a-z 0-9 _ -)",
        ));
    }
    Ok(dir.join(format!("{session}.answers")))
}

fn answer_path(dir: &Path, session: &str, id: &str) -> io::Result<PathBuf> {
    if !valid_answer_id(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid answer id (use 1-64 of A-Z a-z 0-9 _ -)",
        ));
    }
    Ok(answers_dir(dir, session)?.join(format!("{id}.json")))
}

/// Write `doc` atomically (temp file then rename), mode 0600.
pub fn save_answer(dir: &Path, session: &str, doc: &AnswerDoc) -> io::Result<()> {
    if doc.markdown.len() > MAX_MARKDOWN_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("answer is larger than {} KB", MAX_MARKDOWN_BYTES / 1024),
        ));
    }
    let path = answer_path(dir, session, &doc.id)?;
    let adir = answers_dir(dir, session)?;
    ensure_dir(&adir)?;
    let tmp = adir.join(format!(".{}.{}.tmp", doc.id, std::process::id()));
    let bytes = serde_json::to_vec(doc).map_err(io::Error::other)?;
    let res = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, &path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// Load answer `id`. Rejects ids with anything but `[A-Za-z0-9_-]`, refuses
/// oversize files and strips escape sequences from every text field.
pub fn load_answer(dir: &Path, session: &str, id: &str) -> io::Result<AnswerDoc> {
    let path = answer_path(dir, session, id)?;
    if fs::metadata(&path)?.len() > MAX_DOC_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "answer document too large",
        ));
    }
    let mut doc: AnswerDoc = serde_json::from_slice(&fs::read(&path)?).map_err(io::Error::other)?;
    doc.clean();
    Ok(doc)
}

/// Most answers replayed into the chat when a TUI attaches to a session.
pub const HISTORY_MAX: usize = 5;

/// The `n` most recent answers of `session`, oldest first. The directory is
/// untrusted: only plain files named `<valid id>.json` are read (never
/// symlinks), size-capped and escape-stripped by [`load_answer`]; anything
/// unreadable or unparsable is skipped.
pub fn load_recent_answers(dir: &Path, session: &str, n: usize) -> Vec<AnswerDoc> {
    let Ok(adir) = answers_dir(dir, session) else {
        return vec![];
    };
    let Ok(rd) = fs::read_dir(&adir) else {
        return vec![];
    };
    let mut files: Vec<(std::time::SystemTime, String)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?.to_string();
            let md = fs::symlink_metadata(e.path()).ok()?;
            (valid_answer_id(&id) && md.is_file())
                .then(|| (md.modified().ok().unwrap_or(std::time::UNIX_EPOCH), id))
        })
        .collect();
    files.sort();
    let mut docs: Vec<AnswerDoc> = files
        .iter()
        .rev()
        .filter_map(|(_, id)| load_answer(dir, session, id).ok())
        .take(n)
        .collect();
    docs.sort_by_key(|d| d.ts_ms);
    docs
}

// ---------------------------------------------------------------------------
// Input parsing (`bigbrain-tui answer`)
// ---------------------------------------------------------------------------

/// Help text for the front matter format (shown by `answer --help`).
pub const FRONT_MATTER_HELP: &str = "\
Markdown answer on stdin. Optional front matter at the very top, between two
lines that are exactly '---', lists disagreements as repeated blocks:

  ---
  disagree: <topic>
  opus: <view> | <reason>
  neon: <view> | <reason>
  disagree: <next topic>
  opus: <view>
  neon: <view> | <reason>
  ---
  # The answer, in markdown...

Each 'opus:' / 'neon:' line follows its 'disagree:' line; the '| reason' part is
optional. Blank lines and lines starting with '#' inside the front matter are
ignored; any other line is an error. Up to 8 disagreements are kept.
Without front matter the whole input is the answer.";

/// Split stdin into disagreements and the markdown body.
pub fn parse_input(input: &str) -> Result<(Vec<Disagreement>, String), String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let lines: Vec<&str> = input.lines().collect();
    let first = lines.iter().position(|l| !l.trim().is_empty());
    let (disagreements, body_start) = match first {
        Some(0) if lines[0].trim_end() == "---" => {
            match lines[1..].iter().position(|l| l.trim_end() == "---") {
                Some(rel) => (parse_front_matter(&lines[1..=rel])?, rel + 2),
                // No closing line: a leading horizontal rule, not front matter.
                None => (vec![], 0),
            }
        }
        _ => (vec![], 0),
    };
    let body = lines[body_start..].join("\n").trim().to_string();
    if body.is_empty() {
        return Err("empty answer: no markdown after the front matter".into());
    }
    if body.len() > MAX_MARKDOWN_BYTES {
        return Err(format!(
            "answer is larger than {} KB",
            MAX_MARKDOWN_BYTES / 1024
        ));
    }
    Ok((disagreements, body))
}

fn split_view(rest: &str) -> (String, String) {
    match rest.split_once('|') {
        Some((v, r)) => (v.trim().to_string(), r.trim().to_string()),
        None => (rest.trim().to_string(), String::new()),
    }
}

fn parse_front_matter(lines: &[&str]) -> Result<Vec<Disagreement>, String> {
    let mut out: Vec<Disagreement> = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || {
            format!(
                "front matter line {}: cannot parse '{}'",
                i + 2,
                cap(line, 60)
            )
        };
        let (key, rest) = line.split_once(':').ok_or_else(bad)?;
        match key.trim().to_ascii_lowercase().as_str() {
            "disagree" => {
                if rest.trim().is_empty() {
                    return Err(format!("front matter line {}: empty topic", i + 2));
                }
                out.push(Disagreement {
                    topic: cap(rest.trim(), MAX_FIELD_BYTES),
                    ..Disagreement::default()
                });
            }
            k @ ("opus" | "neon") => {
                let d = out.last_mut().ok_or_else(|| {
                    format!("front matter line {}: '{k}:' before any 'disagree:'", i + 2)
                })?;
                let (v, r) = split_view(rest);
                let (v, r) = (cap(&v, MAX_FIELD_BYTES), cap(&r, MAX_FIELD_BYTES));
                if k == "opus" {
                    (d.opus_view, d.opus_reason) = (v, r);
                } else {
                    (d.neon_view, d.neon_reason) = (v, r);
                }
            }
            _ => return Err(bad()),
        }
    }
    out.truncate(MAX_DISAGREEMENTS);
    Ok(out)
}

fn cap(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// First non-empty line of the body, minus leading markdown markers.
fn gist_of(body: &str) -> String {
    let line = body
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>', '-', '*', ' ']))
        .find(|l| !l.is_empty())
        .unwrap_or("");
    sanitize_summary(&strip_escapes(line), FIELD_MAX.min(160))
}

/// Parse `input`, write the answer document and append `AnswerReady` to the
/// spool. Returns the new answer id.
pub fn publish(
    dir: &Path,
    session: &str,
    prompt: &str,
    input: &str,
    ts_ms: u64,
) -> Result<String, String> {
    if !valid_session(session) {
        return Err("invalid session id (use 1-64 of A-Z a-z 0-9 _ -)".into());
    }
    let (disagreements, markdown) = parse_input(input)?;
    let id = format!("a{ts_ms}-{}", std::process::id());
    let doc = AnswerDoc {
        id: id.clone(),
        ts_ms,
        prompt: cap(prompt, MAX_FIELD_BYTES),
        markdown,
        disagreements,
    };
    save_answer(dir, session, &doc).map_err(|e| e.to_string())?;
    let ev = Event::AnswerReady {
        id: id.clone(),
        gist: gist_of(&doc.markdown),
        disagreement_count: u32::try_from(doc.disagreements.len()).unwrap_or(u32::MAX),
        top_topic: doc.disagreements.first().map(|d| d.topic.clone()),
    };
    let mut w = SpoolWriter::open_in(dir, session).map_err(|e| e.to_string())?;
    w.append_at(ts_ms, &ev).map_err(|e| e.to_string())?;
    Ok(id)
}

/// [`publish`] into the default spool directory, stamped now.
pub fn publish_now(session: &str, prompt: &str, input: &str) -> Result<String, String> {
    publish(&spool_dir(), session, prompt, input, now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::{Envelope, SpoolReader, spool_path};

    #[test]
    fn recent_answers_are_capped_ordered_and_skip_junk() {
        let dir = tempfile::tempdir().unwrap();
        for i in 1..=7u64 {
            let d = AnswerDoc {
                id: format!("a{i}"),
                ts_ms: i,
                prompt: format!("q{i}"),
                markdown: "m".into(),
                disagreements: vec![],
            };
            save_answer(dir.path(), "s", &d).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let ad = answers_dir(dir.path(), "s").unwrap();
        fs::write(ad.join("bad.json"), "{nope").unwrap();
        fs::write(ad.join("notes.txt"), "x").unwrap();
        let ids: Vec<String> = load_recent_answers(dir.path(), "s", 5)
            .into_iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, ["a3", "a4", "a5", "a6", "a7"]);
        assert!(load_recent_answers(dir.path(), "nosuch", 5).is_empty());
    }

    #[test]
    fn no_front_matter_is_all_body() {
        let (d, b) = parse_input("# Title\n\ntext\n").unwrap();
        assert!(d.is_empty());
        assert_eq!(b, "# Title\n\ntext");
    }

    #[test]
    fn one_and_two_disagreements() {
        let src = "---\ndisagree: Stack\nopus: Ratatui | faster\nneon: OpenTUI\n---\n\nBody\n";
        let (d, b) = parse_input(src).unwrap();
        assert_eq!(b, "Body");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].topic, "Stack");
        assert_eq!(
            (d[0].opus_view.as_str(), d[0].opus_reason.as_str()),
            ("Ratatui", "faster")
        );
        assert_eq!(
            (d[0].neon_view.as_str(), d[0].neon_reason.as_str()),
            ("OpenTUI", "")
        );

        let src =
            "---\ndisagree: A\nopus: x | y\nneon: p | q\ndisagree: B\nNEON: only neon\n---\nHi";
        let (d, _) = parse_input(src).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].topic, "B");
        assert_eq!(d[1].neon_view, "only neon");
        assert_eq!(d[1].opus_view, "");
    }

    #[test]
    fn malformed_front_matter_is_an_error() {
        assert!(parse_input("---\nopus: x\n---\nbody").is_err());
        assert!(parse_input("---\nbogus line\n---\nbody").is_err());
        assert!(parse_input("---\nfoo: bar\n---\nbody").is_err());
        assert!(parse_input("---\ndisagree:\n---\nbody").is_err());
        assert!(parse_input("---\ndisagree: A\n---\n").is_err());
        assert!(parse_input("   \n").is_err());
    }

    #[test]
    fn unterminated_leading_rule_is_body() {
        let (d, b) = parse_input("---\nnot closed").unwrap();
        assert!(d.is_empty());
        assert_eq!(b, "---\nnot closed");
    }

    #[test]
    fn oversize_markdown_rejected() {
        let big = "x".repeat(MAX_MARKDOWN_BYTES + 1);
        assert!(parse_input(&big).is_err());
    }

    #[test]
    fn id_validation_and_traversal() {
        assert!(valid_answer_id("a123-x_Y"));
        for bad in ["", "../x", "a/b", "a.b", "a b", "..", &"x".repeat(65)] {
            assert!(!valid_answer_id(bad), "{bad}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(load_answer(dir.path(), "s1", "../../etc/passwd").is_err());
        assert!(load_answer(dir.path(), "../s", "a1").is_err());
        let doc = AnswerDoc {
            id: "../evil".into(),
            ..AnswerDoc::default()
        };
        assert!(save_answer(dir.path(), "s1", &doc).is_err());
    }

    #[test]
    fn ansi_is_stripped() {
        let s = "a\x1b[31mred\x1b[0m\x1b]0;title\x07 b\x1b]8;;http://x\x1b\\link\tc\nd\x07\x08\r";
        assert_eq!(strip_escapes(s), "ared blink\tc\nd");
        assert_eq!(strip_escapes("tail\x1b"), "tail");
    }

    #[test]
    fn save_load_round_trip_modes_and_cleaning() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let doc = AnswerDoc {
            id: "a1".into(),
            ts_ms: 5,
            prompt: "p\x1b[2J".into(),
            markdown: "# hi\x1b[31m".into(),
            disagreements: vec![Disagreement {
                topic: "t\x1b[0m".into(),
                ..Disagreement::default()
            }],
        };
        save_answer(dir.path(), "s1", &doc).unwrap();
        let adir = answers_dir(dir.path(), "s1").unwrap();
        let file = adir.join("a1.json");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&adir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let got = load_answer(dir.path(), "s1", "a1").unwrap();
        assert_eq!(got.prompt, "p");
        let mut d = got.clone();
        d.prompt = "<hc from=\"t8z\">hello</hc>".into();
        d.clean();
        assert_eq!(d.prompt, "hello");
        assert_eq!(got.markdown, "# hi");
        assert_eq!(got.disagreements[0].topic, "t");
        // No temp files left behind.
        assert_eq!(fs::read_dir(&adir).unwrap().count(), 1);
    }

    #[test]
    fn answer_ready_round_trips_through_the_spool() {
        let dir = tempfile::tempdir().unwrap();
        let input = "---\ndisagree: Stack\nopus: A | a\nneon: B | b\n---\n## Final answer\nmore";
        let id = publish(dir.path(), "s1", "what stack?", input, 1000).unwrap();
        let path = spool_path(dir.path(), "s1").unwrap();
        let mut r = SpoolReader::new(&path, false);
        let evs: Vec<Envelope> = r.poll();
        assert_eq!(evs.len(), 1);
        match &evs[0].event {
            Event::AnswerReady {
                id: i,
                gist,
                disagreement_count,
                top_topic,
            } => {
                assert_eq!(i, &id);
                assert_eq!(gist, "Final answer");
                assert_eq!(*disagreement_count, 1);
                assert_eq!(top_topic.as_deref(), Some("Stack"));
            }
            other => panic!("unexpected {other:?}"),
        }
        let doc = load_answer(dir.path(), "s1", &id).unwrap();
        assert_eq!(doc.prompt, "what stack?");
        assert_eq!(doc.disagreements[0].neon_reason, "b");
    }

    #[test]
    fn publish_rejects_bad_input() {
        let dir = tempfile::tempdir().unwrap();
        assert!(publish(dir.path(), "bad/session", "", "x", 1).is_err());
        assert!(publish(dir.path(), "s1", "", "", 1).is_err());
    }

    #[test]
    fn emit_json_accepts_new_events() {
        let e: Event =
            serde_json::from_str(r#"{"type":"disagree","half":"opus","topic":"x"}"#).unwrap();
        assert_eq!(
            e,
            Event::Disagree {
                half: crate::telemetry::Half::Opus,
                topic: "x".into()
            }
        );
        let e: Event = serde_json::from_str(r#"{"type":"disagree_clear","half":"neon"}"#).unwrap();
        assert!(matches!(e, Event::DisagreeClear { .. }));
        let dir = tempfile::tempdir().unwrap();
        let mut w = SpoolWriter::open_in(dir.path(), "s1").unwrap();
        w.append(&Event::Disagree {
            half: crate::telemetry::Half::Neon,
            topic: "t".into(),
        })
        .unwrap();
    }
}
