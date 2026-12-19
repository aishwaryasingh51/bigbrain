//! Sending a chat message to the relay half's terminal with the `hc` CLI.
//!
//! `hc send <terminal> <text>` pastes the text and then presses Enter, so a
//! multi-line message arrives as one paste and is submitted once. Set
//! `BIGBRAIN_SEND_ONELINE=1` to join the message onto one line instead, for a
//! terminal whose paste does not keep newlines inside the input.
//!
//! Everything here blocks, so callers run [`send`] on a background thread.

use crate::telemetry::{Half, claude, footer};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `hc send` may run before it is killed.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Error shown when no relay terminal can be found.
pub const NO_RELAY: &str = "no relay pane found";

/// The relay terminal: the explicit override, else `BIGBRAIN_OPUS_TERM`, else
/// the discovered Opus terminal of the Herdr pair.
pub fn resolve_relay(override_term: Option<&str>, session: &str) -> Option<String> {
    let clean = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    override_term
        .and_then(clean)
        .or_else(|| {
            std::env::var("BIGBRAIN_OPUS_TERM")
                .ok()
                .and_then(|s| clean(&s))
        })
        .or_else(|| claude::discover_opus_id(session))
}

/// The exact text sent: the message plus the footer.
pub fn compose(text: &str, session: &str) -> String {
    if std::env::var("BIGBRAIN_SEND_ONELINE").is_ok_and(|v| v == "1") {
        footer::with_footer_oneline(text, session)
    } else {
        footer::with_footer(text, session)
    }
}

/// Resolve the relay and send `text` (with footer) to it. Blocking.
pub fn send(override_term: Option<&str>, session: &str, text: &str) -> Result<(), String> {
    let term = resolve_relay(override_term, session).ok_or_else(|| NO_RELAY.to_string())?;
    run_hc_send("hc", &term, &compose(text, session), SEND_TIMEOUT)
}

/// Key that interrupts a working Claude Code (`hc keys <term> <key>`).
pub const CLAUDE_INTERRUPT_KEY: &str = "esc";
/// Key that interrupts a working agy. Pending verification on agy 1.5.32.
pub const AGY_INTERRUPT_KEY: &str = "esc";

/// The Neon (agy) terminal: `BIGBRAIN_PARTNER_ID` / `BIGBRAIN_NEON_TERM`, else
/// the discovered partner of the Herdr pair.
pub fn resolve_neon(session: &str) -> Option<String> {
    crate::telemetry::partner_id_from_env().or_else(|| claude::discover_partner_id(session))
}

/// Send `text` as typed (no relay footer) to one half's terminal. Blocking.
pub fn send_raw(half: Half, relay: Option<&str>, session: &str, text: &str) -> Result<(), String> {
    let term = match half {
        Half::Opus => resolve_relay(relay, session),
        Half::Neon => resolve_neon(session),
    }
    .ok_or_else(|| match half {
        Half::Opus => NO_RELAY.to_string(),
        Half::Neon => "no agy pane found".to_string(),
    })?;
    run_hc_send("hc", &term, text, SEND_TIMEOUT)
}

/// Press each half's interrupt key. Never touches the TUI. Returns the errors.
pub fn interrupt(relay: Option<&str>, session: &str) -> Vec<String> {
    let mut errs = Vec::new();
    for (half, key) in [
        (Half::Opus, CLAUDE_INTERRUPT_KEY),
        (Half::Neon, AGY_INTERRUPT_KEY),
    ] {
        let term = match half {
            Half::Opus => resolve_relay(relay, session),
            Half::Neon => resolve_neon(session),
        };
        match term {
            Some(t) => {
                if let Err(e) = run_hc("hc", &["keys", &t, key], SEND_TIMEOUT) {
                    errs.push(e);
                }
            }
            None if half == Half::Opus => errs.push(NO_RELAY.to_string()),
            None => {}
        }
    }
    errs
}

/// Run `<program> send -- <term> <text>` with a timeout.
fn run_hc_send(program: &str, term: &str, text: &str, timeout: Duration) -> Result<(), String> {
    run_hc(program, &["send", "--", term, text], timeout)
}

/// Run `<program> <args>` with a timeout; stderr becomes the error.
fn run_hc(program: &str, args: &[&str], timeout: Duration) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run hc: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let mut err = String::new();
                if let Some(s) = child.stderr.take() {
                    let _ = s.take(2000).read_to_string(&mut err);
                }
                let err = crate::telemetry::sanitize_summary(&err, 80);
                return Err(if err.is_empty() {
                    "send failed".to_string()
                } else {
                    format!("send failed: {err}")
                });
            }
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("send timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(format!("send failed: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_relay_wins() {
        assert_eq!(resolve_relay(Some(" t9 "), "s").as_deref(), Some("t9"));
    }

    #[test]
    fn missing_program_is_an_error_not_a_panic() {
        let r = run_hc_send(
            "definitely-not-a-program",
            "t1",
            "x",
            Duration::from_secs(1),
        );
        assert!(r.unwrap_err().contains("cannot run hc"));
    }

    #[test]
    fn failing_command_reports_an_error() {
        assert!(run_hc_send("false", "t1", "x", Duration::from_secs(2)).is_err());
    }
}
