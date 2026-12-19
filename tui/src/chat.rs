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
    run_hc_cmd(
        hc_command("hc", &["send", "--", &term, text], true),
        SEND_TIMEOUT,
    )
}

/// Interrupt both halves with `hc interrupt <term>` (presses each pane's own
/// stop key; esc for Claude Code and agy 1.5.32). Never touches the TUI.
/// Returns the errors.
pub fn interrupt(relay: Option<&str>, session: &str) -> Vec<String> {
    let mut errs = Vec::new();
    for half in [Half::Opus, Half::Neon] {
        let term = match half {
            Half::Opus => resolve_relay(relay, session),
            Half::Neon => resolve_neon(session),
        };
        match term {
            Some(t) => {
                if let Err(e) =
                    run_hc_cmd(hc_command("hc", &["interrupt", &t], false), SEND_TIMEOUT)
                {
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
    run_hc_cmd(
        hc_command(program, &["send", "--", term, text], false),
        timeout,
    )
}

/// The `hc` command line. With `bare` the Herdr terminal id is removed from its
/// environment: otherwise Herdr wraps the text as `<hc from="..">..</hc>`, and
/// the receiving agent reads a slash command as an ordinary prompt.
fn hc_command(program: &str, args: &[&str], bare: bool) -> Command {
    let mut c = Command::new(program);
    c.args(args);
    if bare {
        c.env_remove("HC_TERMINAL_ID");
    }
    c
}

/// Run an `hc` command with a timeout; stderr becomes the error.
fn run_hc_cmd(mut cmd: Command, timeout: Duration) -> Result<(), String> {
    let mut child = cmd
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
    fn slash_dispatch_removes_the_terminal_id_but_chat_keeps_it() {
        let bare = hc_command("hc", &["send", "--", "t1", "/clear"], true);
        assert!(
            bare.get_envs()
                .any(|(k, v)| k == "HC_TERMINAL_ID" && v.is_none())
        );
        let chat = hc_command("hc", &["send", "--", "t1", "hello"], false);
        assert!(chat.get_envs().all(|(k, _)| k != "HC_TERMINAL_ID"));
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
