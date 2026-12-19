//! Claude Code side of the telemetry plane: hooks, per-session settings and a
//! transcript tailer, all producing the same bus [`Event`]s for the Opus half.
//!
//! Confirmed against the Claude Code docs (checked 2026-12-07):
//! - Hooks reference: <https://code.claude.com/docs/en/hooks>
//! - CLI reference (`--settings`): <https://code.claude.com/docs/en/cli-reference>
//!
//! What the docs say, as used here:
//! - A hook command gets one JSON object on stdin. Common fields: `session_id`,
//!   `transcript_path`, `cwd`, `permission_mode`, `hook_event_name`; inside a
//!   subagent also `agent_id` and `agent_type`.
//! - `UserPromptSubmit`: `prompt`. `PreToolUse`: `tool_name`, `tool_input`,
//!   `tool_use_id`. `PostToolUse`: the same plus `tool_response`, `duration_ms`.
//! - The subagent tool is named `Agent`; its `tool_input` has `prompt`,
//!   `description`, `subagent_type` and optionally `model`. `run_in_background`
//!   is not documented for it, so it is read defensively.
//! - `SubagentStart`/`SubagentStop`: `agent_id`, `agent_type` (Stop also
//!   `agent_transcript_path`, `last_assistant_message`). They carry NO
//!   `tool_use_id`, so a background agent cannot be matched to its `LimbStart`
//!   directly. We bridge this with a small `<session>.agents` map file in the
//!   spool dir (written when the async `PostToolUse` response names an agent id).
//!   Without it, `SubagentStop` emits `LimbEnd` for the agent id, which the
//!   reducer ignores; the limb then ages out. This is a known limitation.
//! - `Notification`: `message`, optional `title`, `notification_type`
//!   (`permission_prompt`, `idle_prompt`, ...). `Stop`: `stop_hook_active`,
//!   `last_assistant_message`.
//! - `claude --settings <file-or-inline-json>` overrides settings for that
//!   session only, and list-type keys (such as hooks) merge with the user's own
//!   files. So no global settings file is ever touched.
//!
//! Hook stdout can be injected into Claude's context, so the hook command
//! prints nothing, and only short sanitised gists leave this module.

use super::pending::{PendingCall, PendingCmd, update_pending_in};
use super::{Envelope, Event, Half, SpoolWriter, now_ms, sanitize_summary, spool_dir};
use crate::brain::Pool;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type BoxErr = Box<dyn std::error::Error + Send + Sync>;

/// Hook events we subscribe to.
pub const HOOK_EVENTS: [&str; 9] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "SubagentStart",
    "SubagentStop",
    "Notification",
    "Stop",
    "SessionStart",
];

const GIST_LEN: usize = 80;
/// Cap on stdin read by the hook command.
const MAX_STDIN: u64 = 4 << 20;

// ---------------------------------------------------------------------------
// Shared mapping (hooks and transcript)
// ---------------------------------------------------------------------------

fn is_agent_tool(name: &str) -> bool {
    matches!(name, "Agent" | "Task")
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// Final path component, restricted to filename-safe characters.
fn basename(p: &str) -> String {
    let name = p.rsplit('/').next().unwrap_or(p);
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
        .take(40)
        .collect();
    if clean.is_empty() {
        "a file".into()
    } else {
        clean
    }
}

/// One or two harmless leading words of a shell command (never arguments).
fn command_head(cmd: &str) -> String {
    let mut words = cmd
        .split_whitespace()
        .skip_while(|w| w.contains('=') || matches!(*w, "sudo" | "env" | "time" | "nohup"));
    let simple = |w: &str| {
        w.len() <= 24
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let Some(first) = words.next() else {
        return "a command".into();
    };
    let first = first.rsplit('/').next().unwrap_or(first);
    if !simple(first) {
        return "a command".into();
    }
    match words.next() {
        Some(second) if simple(second) && !second.starts_with('-') && second.len() < 16 => {
            format!("{first} {second}")
        }
        _ => first.to_string(),
    }
}

/// Short human status line for a tool call.
pub fn tool_line(name: &str, input: &Value) -> String {
    let path = || {
        str_of(input, "file_path")
            .or_else(|| str_of(input, "notebook_path"))
            .or_else(|| str_of(input, "path"))
            .map_or_else(|| "a file".to_string(), basename)
    };
    let line = match name {
        "Edit" | "MultiEdit" | "NotebookEdit" => format!("editing {}", path()),
        "Write" => format!("writing {}", path()),
        "Read" => format!("reading {}", path()),
        "Bash" | "PowerShell" => {
            let cmd = str_of(input, "command").unwrap_or("");
            if partner_ask_gist(cmd).is_some() {
                "messaging Neon".to_string()
            } else if checks_partner(cmd, super::partner_id_from_env().as_deref()) {
                "checking Neon".to_string()
            } else {
                format!("running {}", command_head(cmd))
            }
        }
        "Grep" | "Glob" => "searching the code".into(),
        "WebSearch" => "searching the web".into(),
        "WebFetch" => "reading a web page".into(),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => "updating the plan".into(),
        n if is_agent_tool(n) => "briefing a helper".into(),
        n if n.starts_with("mcp__") => {
            let server = n.split("__").nth(1).unwrap_or("a tool");
            format!("using {server}")
        }
        n => format!("using {}", basename(n)),
    };
    sanitize_summary(&line, GIST_LEN)
}

fn is_background(input: &Value) -> bool {
    input
        .get("run_in_background")
        .is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"))
}

/// `LimbEnd` for a `<task-notification>` (the harness's completion note for a
/// background agent); it names the launching call's `tool_use_id`.
fn task_notification_end(text: &str) -> Option<Event> {
    let t = text.trim_start();
    if !t.starts_with("<task-notification>") {
        return None;
    }
    let tag = |name: &str| {
        let open = format!("<{name}>");
        let i = t.find(&open)? + open.len();
        let j = t[i..].find(&format!("</{name}>"))?;
        Some(t[i..i + j].trim())
    };
    let id = tag("tool-use-id").filter(|s| !s.is_empty())?;
    let ok = tag("status").is_none_or(|s| s == "completed");
    Some(Event::LimbEnd {
        id: id.to_string(),
        ok,
    })
}

/// `hc read|get|wait <partner id>`: Opus looking at Neon's pane.
fn checks_partner(cmd: &str, partner: Option<&str>) -> bool {
    let Some(id) = partner.map(str::trim).filter(|p| !p.is_empty()) else {
        return false;
    };
    let mut w = cmd.split_whitespace();
    w.next() == Some("hc")
        && matches!(w.next(), Some("read" | "get" | "wait"))
        && w.any(|a| a.trim_matches(['"', '\'']) == id)
}

/// If a shell command is `<partner wrapper> ask <message>`, the message gist.
/// The wrapper is any program named `*-neon` (so `bigbrain-neon` and private
/// wrappers match) or the one named by `BIGBRAIN_NEON_CMD`. Only the leading
/// command counts: a mention inside other text is not a send.
pub fn partner_ask_gist(cmd: &str) -> Option<String> {
    let custom = std::env::var("BIGBRAIN_NEON_CMD").ok();
    partner_ask_gist_with(cmd, custom.as_deref())
}

fn partner_ask_gist_with(cmd: &str, custom: Option<&str>) -> Option<String> {
    let mut rest = cmd.trim_start();
    // Skip VAR=value prefixes.
    while let Some((w, tail)) = rest.split_once(char::is_whitespace) {
        if w.contains('=') && !w.starts_with(['"', '\'']) {
            rest = tail.trim_start();
        } else {
            break;
        }
    }
    let (prog, tail) = rest.split_once(char::is_whitespace)?;
    let base = prog.trim_matches(['"', '\'']).rsplit('/').next()?;
    let custom = custom.map(str::trim).filter(|c| !c.is_empty());
    let custom_base = custom.map(|c| c.rsplit('/').next().unwrap_or(c));
    if !(base.ends_with("-neon") || custom_base == Some(base)) {
        return None;
    }
    let msg = tail.trim_start().strip_prefix("ask")?;
    if !msg.is_empty() && !msg.starts_with(char::is_whitespace) {
        return None;
    }
    let msg = msg.trim().trim_matches(['"', '\'']);
    Some(sanitize_summary(msg, PARTNER_GIST_LEN))
}

fn pre_tool(name: &str, input: &Value, tool_use_id: &str) -> Vec<Event> {
    let mut out = vec![
        Event::ApprovalCleared { half: Half::Opus },
        Event::Working { half: Half::Opus },
        Event::HalfStatus {
            half: Half::Opus,
            line: tool_line(name, input),
        },
    ];
    if matches!(name, "Bash" | "PowerShell")
        && let Some(gist) = str_of(input, "command").and_then(partner_ask_gist)
    {
        out.push(Event::PartnerMsg {
            from: Half::Opus,
            to: Half::Neon,
            gist,
        });
    }
    if is_agent_tool(name) {
        let model = str_of(input, "model")
            .or_else(|| str_of(input, "subagent_type"))
            .unwrap_or("claude");
        let job = str_of(input, "description")
            .or_else(|| str_of(input, "subagent_type"))
            .unwrap_or("helper");
        out.push(Event::LimbStart {
            id: tool_use_id.to_string(),
            half: Half::Opus,
            pool: Pool::Claude,
            model: model.to_string(),
            job: job.to_string(),
        });
    }
    out
}

/// Does a tool response say the agent was launched asynchronously?
fn response_async(resp: &Value) -> bool {
    let text = match resp {
        Value::String(s) => s.to_ascii_lowercase(),
        other => other.to_string().to_ascii_lowercase(),
    };
    resp.get("isAsync").and_then(Value::as_bool) == Some(true)
        || resp.get("status").and_then(Value::as_str) == Some("async_launched")
        || text.contains("async_launched")
        || text.contains("async agent launched")
        || text.contains("working in the background")
        || text.contains("launched in the background")
        || text.contains("running in the background")
}

/// Agent id named in an async launch response, if any.
fn response_agent_id(resp: &Value) -> Option<String> {
    for k in ["agentId", "agent_id"] {
        if let Some(s) = str_of(resp, k) {
            return Some(s.to_string());
        }
    }
    let text = match resp {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let i = text.find("agentId")?;
    let rest = &text[i + "agentId".len()..];
    let id: String = rest
        .trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    (!id.is_empty()).then_some(id)
}

fn post_tool(name: &str, input: &Value, resp: &Value, tool_use_id: &str) -> Vec<Event> {
    let mut out = vec![
        Event::ApprovalCleared { half: Half::Opus },
        Event::Working { half: Half::Opus },
    ];
    if is_agent_tool(name) && !is_background(input) && !response_async(resp) {
        out.push(Event::LimbEnd {
            id: tool_use_id.to_string(),
            ok: true,
        });
    }
    out
}

/// Max characters of a partner message shown as its gist.
const PARTNER_GIST_LEN: usize = 60;

fn prompt_events(prompt: &str, partner: Option<&str>) -> Vec<Event> {
    // Only text sent from the TUI (footer) or genuinely typed text is a user
    // turn; harness wrappers (hand-backs, notifications, hook output) are not.
    let has_footer = prompt.contains(super::footer::SENTINEL_PREFIX);
    let (from, body) = super::footer::split_hc(&super::footer::clean_prompt_keep_hc(prompt));
    let prompt = body.as_str();
    if prompt.trim().is_empty() || (!has_footer && super::footer::is_harness_text(prompt)) {
        return vec![];
    }
    let mut out = vec![Event::Working { half: Half::Opus }];
    let from = from.as_deref();
    match (from, partner) {
        (Some(f), Some(p)) if !p.is_empty() && f == p => out.push(Event::PartnerMsg {
            from: Half::Neon,
            to: Half::Opus,
            gist: sanitize_summary(prompt, PARTNER_GIST_LEN),
        }),
        // A relayed `<hc from=..>` message is never the user's own prompt.
        (Some(_), _) => {}
        _ => out.push(Event::UserPrompt {
            gist: sanitize_summary(prompt, GIST_LEN),
        }),
    }
    out
}

/// Id of the discovered partner (Neon) terminal, via the Herdr pair discovery.
/// Shells out to `hc`, so call it off the UI thread.
pub fn discover_partner_id(session: &str) -> Option<String> {
    super::herdr::discover_live_pair(session).map(|(_, neon)| neon)
}

/// Id of the discovered Opus terminal (the mirror of [`discover_partner_id`]).
pub fn discover_opus_id(session: &str) -> Option<String> {
    super::herdr::discover_live_pair(session).map(|(opus, _)| opus)
}

// ---------------------------------------------------------------------------
// Hook entry point
// ---------------------------------------------------------------------------

/// Translate one hook payload (`input`, the JSON on the hook's stdin) for
/// `session` into bus events. Unknown or malformed payloads yield an empty
/// list so a CLI update fails soft.
pub fn handle_hook(input: &str, session: &str) -> Result<Vec<Event>, BoxErr> {
    let partner = super::partner_id_from_env();
    Ok(handle_hook_in(
        input,
        session,
        &spool_dir(),
        partner.as_deref(),
    ))
}

/// [`handle_hook`] with explicit spool dir and partner id (tests).
pub fn handle_hook_in(input: &str, session: &str, dir: &Path, partner: Option<&str>) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<Value>(input) else {
        return vec![];
    };
    let Some(event) = str_of(&v, "hook_event_name") else {
        return vec![];
    };
    let in_subagent = str_of(&v, "agent_id").is_some_and(|s| !s.is_empty());
    let name = str_of(&v, "tool_name").unwrap_or("");
    let input_v = v.get("tool_input").cloned().unwrap_or(Value::Null);
    let tuid = str_of(&v, "tool_use_id").unwrap_or("");
    // The session id becomes part of file names: never build a path from an
    // id that is not plain (no `/`, `..`). Only the side files depend on it.
    let session_ok = super::valid_session(session);
    let map_path = dir.join(format!("{session}.agents"));
    if session_ok {
        track_pending(dir, session, event, name, &input_v, tuid, in_subagent);
    }
    match event {
        "UserPromptSubmit" => str_of(&v, "prompt").map_or(vec![], |p| prompt_events(p, partner)),
        // Tool calls made inside a subagent are not Opus's own activity.
        "PreToolUse" | "PostToolUse" if in_subagent || name.is_empty() => vec![],
        "PreToolUse" => pre_tool(name, &input_v, tuid),
        "PostToolUse" => {
            let resp = v.get("tool_response").cloned().unwrap_or(Value::Null);
            if session_ok
                && is_agent_tool(name)
                && !tuid.is_empty()
                && (is_background(&input_v) || response_async(&resp))
                && let Some(aid) = response_agent_id(&resp)
            {
                remember_agent(&map_path, &aid, tuid);
            }
            post_tool(name, &input_v, &resp, tuid)
        }
        "SubagentStop" => str_of(&v, "agent_id").map_or(vec![], |aid| {
            let id = session_ok
                .then(|| lookup_agent(&map_path, aid))
                .flatten()
                .unwrap_or_else(|| aid.to_string());
            vec![Event::LimbEnd { id, ok: true }]
        }),
        "Notification" => notification_events(&v),
        "Stop" => vec![
            Event::ApprovalCleared { half: Half::Opus },
            Event::Idle { half: Half::Opus },
        ],
        _ => vec![],
    }
}

/// Calls of the main thread within this window of each other are siblings of
/// one assistant message (their hooks fire together); an older main-thread
/// call that never reported back (denied in the pane) is dropped.
const SIBLING_MS: u64 = 3000;

/// The authoritative text of a tool call: the FULL command for a shell tool,
/// `Tool: path` for file tools, the tool name plus its compact input otherwise.
fn pending_text(name: &str, input: &Value) -> String {
    let path = || {
        str_of(input, "file_path")
            .or_else(|| str_of(input, "notebook_path"))
            .or_else(|| str_of(input, "path"))
    };
    match name {
        "Bash" | "PowerShell" if str_of(input, "command").is_some() => {
            str_of(input, "command").unwrap_or_default().to_string()
        }
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" if path().is_some() => {
            format!("{name}: {}", path().unwrap_or_default())
        }
        _ if input.is_null() => name.to_string(),
        _ => format!("{name} {input}"),
    }
}

/// Keep `<session>.opus.pending` in step with the tool calls that may be
/// asked about: a call is added by its PreToolUse and removed by its
/// PostToolUse (or PostToolUseFailure); the turn ending (or a new prompt) clears all. Calls made by
/// subagents are tracked too, so a prompt that belongs to one of several
/// outstanding calls is never matched to the wrong command.
fn track_pending(
    dir: &Path,
    session: &str,
    event: &str,
    name: &str,
    input: &Value,
    tuid: &str,
    sub: bool,
) {
    let opus = Half::Opus;
    let clear = || {
        let _ = update_pending_in(dir, session, opus, |_| None);
    };
    match event {
        "Stop" | "UserPromptSubmit" | "SessionStart" => clear(),
        "PreToolUse" if !name.is_empty() && !is_agent_tool(name) => {
            let now = now_ms();
            let call = PendingCall {
                id: tuid.to_string(),
                sub,
                ts_ms: now,
                tool: name.to_string(),
                cmd: pending_text(name, input),
            };
            let _ = update_pending_in(dir, session, opus, |old| {
                let old = old.unwrap_or_default();
                let mut calls: Vec<PendingCall> = old
                    .calls
                    .into_iter()
                    .filter(|c| {
                        (tuid.is_empty() || c.id != tuid)
                            && (sub || c.sub || now.saturating_sub(c.ts_ms) < SIBLING_MS)
                    })
                    .collect();
                if tuid.is_empty() {
                    calls.clear();
                }
                calls.push(call);
                Some(build_pending(calls, old.too_long))
            });
        }
        "PostToolUse" | "PostToolUseFailure" if !name.is_empty() && !is_agent_tool(name) => {
            if tuid.is_empty() {
                return clear();
            }
            let _ = update_pending_in(dir, session, opus, |old| {
                let old = old?;
                let calls: Vec<PendingCall> =
                    old.calls.into_iter().filter(|c| c.id != tuid).collect();
                (!calls.is_empty()).then(|| build_pending(calls, old.too_long))
            });
        }
        _ => {}
    }
}

fn build_pending(calls: Vec<PendingCall>, too_long: bool) -> PendingCmd {
    let newest = calls.last().cloned().unwrap_or_default();
    PendingCmd {
        ts_ms: calls.iter().map(|c| c.ts_ms).min().unwrap_or(0),
        seq: None,
        tool: newest.tool,
        cmd: newest.cmd,
        cmds: calls.iter().map(|c| c.cmd.clone()).collect(),
        too_long,
        calls,
    }
}

fn notification_events(v: &Value) -> Vec<Event> {
    let msg = str_of(v, "message").unwrap_or("");
    let kind = str_of(v, "notification_type").unwrap_or("");
    let permission = kind == "permission_prompt"
        || (kind.is_empty() && msg.to_ascii_lowercase().contains("permission"));
    if !permission {
        return vec![];
    }
    vec![
        Event::ApprovalNeeded {
            half: Half::Opus,
            cmd: sanitize_summary(msg, GIST_LEN),
        },
        Event::Blocked {
            half: Half::Opus,
            reason: "waiting for approval".into(),
        },
    ]
}

fn remember_agent(map: &Path, agent_id: &str, tool_use_id: &str) {
    let ok = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    };
    if !ok(agent_id) || !ok(tool_use_id) {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(map) {
        let _ = writeln!(f, "{agent_id}\t{tool_use_id}");
    }
}

fn lookup_agent(map: &Path, agent_id: &str) -> Option<String> {
    let text = fs::read_to_string(map).ok()?;
    text.lines().rev().find_map(|l| {
        let (a, t) = l.split_once('\t')?;
        (a == agent_id).then(|| t.to_string())
    })
}

/// `bigbrain-tui hook <session>`: read stdin, append events, exit quietly.
/// Never prints to stdout and never fails; errors go to stderr only with
/// `BIGBRAIN_DEBUG=1`.
pub fn run_hook(session: &str) {
    let debug = std::env::var("BIGBRAIN_DEBUG").is_ok_and(|v| v == "1");
    let res = (|| -> Result<(), BoxErr> {
        let mut buf = String::new();
        io::stdin().take(MAX_STDIN).read_to_string(&mut buf)?;
        let events = handle_hook(&buf, session)?;
        if events.is_empty() {
            return Ok(());
        }
        let mut w = SpoolWriter::open(session)?;
        for e in &events {
            w.append(e)?;
        }
        Ok(())
    })();
    if let (Err(e), true) = (res, debug) {
        eprintln!("bigbrain hook: {e}");
    }
}

/// JSON for `claude --settings`: hooks for every event, each running this
/// binary's `hook` subcommand for `session`.
pub fn settings_json(exe: &Path, session: &str) -> Value {
    let q = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let cmd = format!("{} hook {}", q(&exe.to_string_lossy()), q(session));
    let mut hooks = serde_json::Map::new();
    for ev in HOOK_EVENTS {
        hooks.insert(
            ev.to_string(),
            json!([{ "hooks": [{ "type": "command", "command": cmd, "timeout": 5 }] }]),
        );
    }
    json!({ "hooks": hooks })
}

/// `bigbrain-tui claude-settings <session>`: print the settings JSON.
pub fn print_settings(session: &str) -> Result<(), String> {
    if !super::valid_session(session) {
        return Err("invalid session id (use 1-64 of A-Z a-z 0-9 _ -)".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let s =
        serde_json::to_string_pretty(&settings_json(&exe, session)).map_err(|e| e.to_string())?;
    println!("{s}");
    Ok(())
}

// ---------------------------------------------------------------------------
// Transcript tailer
// ---------------------------------------------------------------------------

/// Consecutive unparseable lines before we report a format change.
const DEGRADE_AFTER: usize = 20;

/// Parse an ISO-8601 UTC timestamp like `2026-12-07T20:24:50.973Z` to epoch ms.
pub fn parse_iso_ms(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let frac = s
        .get(19..)
        .and_then(|r| r.strip_prefix('.'))
        .map(|r| {
            r.chars()
                .take_while(char::is_ascii_digit)
                .take(3)
                .collect::<String>()
        })
        .filter(|f| !f.is_empty())
        .map_or(0, |f| {
            f.parse::<i64>().unwrap_or(0) * 10_i64.pow(3 - f.len() as u32)
        });
    let (y2, m2) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + se;
    u64::try_from(secs * 1000 + frac).ok()
}

/// Context window of a model: 1M for `[1m]`/`-1m` models, else 200k. A window
/// the transcript has already outgrown is taken to be 1M.
pub fn context_window(model: &str, used_tokens: u64) -> u64 {
    let m = model.to_ascii_lowercase();
    if m.contains("[1m]") || m.contains("-1m") || used_tokens > 200_000 {
        1_000_000
    } else {
        200_000
    }
}

/// Context used (percent of the window) from an assistant line's `usage`:
/// input plus cache tokens (the output of the same turn is not yet context).
fn context_pct(line: &Value) -> Option<u8> {
    let msg = line.get("message")?;
    let model = str_of(msg, "model").unwrap_or("");
    if model.starts_with('<') {
        return None; // "<synthetic>" harness lines
    }
    let u = msg.get("usage")?;
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    let used = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
    if used == 0 {
        return None;
    }
    let pct = used.saturating_mul(100) / context_window(model, used);
    Some(u8::try_from(pct.min(100)).unwrap_or(100))
}

/// Where the Claude usage snapshot lives: `$BIGBRAIN_CLAUDE_USAGE_FILE`, else
/// `$XDG_STATE_HOME/omarchy/agents/usage/claude.json`, else the same under
/// `~/.local/state`.
pub fn usage_path() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(p) = env("BIGBRAIN_CLAUDE_USAGE_FILE") {
        return PathBuf::from(p);
    }
    let base = env("XDG_STATE_HOME").map_or_else(
        || {
            env("HOME")
                .map_or_else(|| PathBuf::from("."), PathBuf::from)
                .join(".local/state")
        },
        PathBuf::from,
    );
    base.join("omarchy/agents/usage/claude.json")
}

/// A usage snapshot older than this is stale.
pub const USAGE_STALE_MS: u64 = 6 * 3600 * 1000;

/// A usage snapshot older than this is abandoned: nothing is shown at all
/// (not even "quota ?"), because nothing is updating it.
pub const USAGE_DROP_MS: u64 = 24 * 3600 * 1000;

/// Turn a usage snapshot into the Claude pool's [`Event::Quota`]. The snapshot
/// has `limits: [{label, title, percent (0..1 used), resetsAt}]`, `updatedAt`,
/// `limitsFetchedAt` (epoch ms) and `limitsStale`. The weekly limit wins, else
/// the first. Stale when the file's mtime or `updatedAt` is over 6 hours old,
/// the producer says so, the reset time has passed, or there is no percent.
/// Older than 24 hours (mtime or `updatedAt`) yields `None`: show nothing.
pub fn parse_usage(raw: &str, mtime_ms: Option<u64>, now: u64) -> Option<Envelope> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let limits = v.get("limits")?.as_array()?;
    let pick = limits
        .iter()
        .find(|l| {
            ["label", "title"]
                .iter()
                .filter_map(|k| str_of(l, k))
                .any(|t| t.to_ascii_lowercase().contains("week"))
        })
        .or_else(|| limits.first());
    let old = |t: Option<u64>| t.is_none_or(|t| now.saturating_sub(t) > USAGE_STALE_MS);
    let updated = str_of(&v, "updatedAt").and_then(parse_iso_ms);
    let abandoned = |t: Option<u64>| t.is_some_and(|t| now.saturating_sub(t) > USAGE_DROP_MS);
    if abandoned(mtime_ms) || abandoned(updated) {
        return None;
    }
    let fetched = v.get("limitsFetchedAt").and_then(Value::as_u64);
    let resets = pick.and_then(|l| str_of(l, "resetsAt"));
    let reset_past = resets.and_then(parse_iso_ms).is_some_and(|r| r <= now);
    let used = pick.and_then(|l| l.get("percent")).and_then(Value::as_f64);
    let stale = old(mtime_ms)
        || old(updated)
        || fetched.is_some_and(|f| old(Some(f)))
        || v.get("limitsStale").and_then(Value::as_bool) == Some(true)
        || reset_past
        || used.is_none();
    let remaining_pct = if stale {
        None
    } else {
        used.map(|u| ((1.0 - u).clamp(0.0, 1.0) * 100.0).round() as u8)
    };
    Some(Envelope {
        ts_ms: now,
        event: Event::Quota {
            pool: Pool::Claude,
            remaining_pct,
            stale,
            resets_at: resets.map(|r| sanitize_summary(r, 40)),
        },
    })
}

/// Read the usage file now and parse it. `None` when it does not exist.
pub fn read_usage(path: &Path, now: u64) -> Option<Envelope> {
    let raw = fs::read_to_string(path).ok()?;
    let mtime = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    parse_usage(&raw, mtime, now)
}

/// How often the usage snapshot is re-read.
const USAGE_POLL: Duration = Duration::from_secs(30);

/// Follow the Claude usage snapshot on a background thread: one Quota event
/// now, then again whenever it changes (checked every 30 s). Never blocks the UI.
pub fn spawn_usage(tx: Sender<Envelope>) -> io::Result<()> {
    let path = usage_path();
    std::thread::Builder::new()
        .name("bigbrain-claude-usage".into())
        .spawn(move || {
            let mut last: Option<Event> = None;
            loop {
                if let Some(env) = read_usage(&path, now_ms())
                    && last.as_ref() != Some(&env.event)
                {
                    last = Some(env.event.clone());
                    if tx.send(env).is_err() {
                        return;
                    }
                }
                std::thread::sleep(USAGE_POLL);
            }
        })?;
    Ok(())
}

/// Per-tailer state: which tool_use ids are agents and whether they are async.
#[derive(Default)]
struct TranscriptState {
    last_ctx: Option<u8>,
    tools: HashMap<String, (String, Value)>,
    bad_run: usize,
    degraded: bool,
}

impl TranscriptState {
    /// Map one transcript line to events. `None` means the line was not valid JSON.
    fn line(&mut self, raw: &str, partner: Option<&str>) -> Option<Vec<Event>> {
        let v: Value = serde_json::from_str(raw).ok()?;
        let obj = v.as_object()?;
        let flag = |k: &str| obj.get(k).and_then(Value::as_bool) == Some(true);
        if flag("isSidechain") {
            return Some(vec![]);
        }
        // isMeta / isCompactSummary lines are harness-written, not typed.
        let not_typed = flag("isMeta") || flag("isCompactSummary");
        let content = v.pointer("/message/content");
        let mut out = Vec::new();
        match str_of(&v, "type") {
            Some("user") => match content {
                Some(Value::String(s)) if !not_typed => {
                    out.extend(task_notification_end(s));
                    out.extend(prompt_events(s, partner));
                }
                Some(Value::Array(blocks)) => {
                    // Only the first real text block counts as the prompt.
                    let mut prompted = not_typed;
                    for b in blocks {
                        match str_of(b, "type") {
                            Some("text") if !prompted => {
                                if let Some(t) = str_of(b, "text") {
                                    out.extend(task_notification_end(t));
                                    let ev = prompt_events(t, partner);
                                    prompted = !ev.is_empty();
                                    out.extend(ev);
                                }
                            }
                            Some("tool_result") => {
                                let id = str_of(b, "tool_use_id").unwrap_or("");
                                let resp = b.get("content").cloned().unwrap_or(Value::Null);
                                if let Some((name, inp)) = self.tools.remove(id) {
                                    out.extend(post_tool(&name, &inp, &resp, id));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            },
            // A message sent while Claude is mid-turn (e.g. the partner's reply)
            // is not a `user` line: it is queued (`queue-operation`) and then
            // injected as an `attachment` of type `queued_command` whose text
            // is in `attachment.prompt`.
            Some("attachment") => {
                if let Some(a) = v.get("attachment")
                    && str_of(a, "type") == Some("queued_command")
                    && !not_typed
                    && let Some(p) = str_of(a, "prompt")
                {
                    out.extend(task_notification_end(p));
                    out.extend(prompt_events(p, partner));
                }
            }
            Some("assistant") => {
                if let Some(Value::Array(blocks)) = content {
                    for b in blocks {
                        if str_of(b, "type") == Some("tool_use") {
                            let name = str_of(b, "name").unwrap_or("");
                            let id = str_of(b, "id").unwrap_or("");
                            let inp = b.get("input").cloned().unwrap_or(Value::Null);
                            out.extend(pre_tool(name, &inp, id));
                            if self.tools.len() > 256 {
                                self.tools.clear();
                            }
                            self.tools.insert(id.to_string(), (name.to_string(), inp));
                        }
                    }
                }
                if let Some(pct) = context_pct(&v)
                    && self.last_ctx != Some(pct)
                {
                    self.last_ctx = Some(pct);
                    out.push(Event::Context {
                        half: Half::Opus,
                        used_pct: pct,
                    });
                }
                if v.pointer("/message/stop_reason").and_then(Value::as_str) == Some("end_turn") {
                    out.push(Event::Idle { half: Half::Opus });
                }
            }
            _ => {}
        }
        Some(out)
    }

    /// Process lines, returning `(events)` and tracking the unparseable run.
    fn feed(&mut self, raw: &str, partner: Option<&str>, fallback_ts: u64) -> Vec<Envelope> {
        match self.line(raw, partner) {
            Some(events) => {
                self.bad_run = 0;
                let ts = serde_json::from_str::<Value>(raw)
                    .ok()
                    .and_then(|v| str_of(&v, "timestamp").and_then(parse_iso_ms))
                    .unwrap_or(fallback_ts);
                events
                    .into_iter()
                    .map(|event| Envelope { ts_ms: ts, event })
                    .collect()
            }
            None => {
                self.bad_run += 1;
                if self.bad_run >= DEGRADE_AFTER && !self.degraded {
                    self.degraded = true;
                    return vec![Envelope {
                        ts_ms: fallback_ts,
                        event: Event::TelemetryDegraded {
                            half: Half::Opus,
                            reason: "transcript format changed".into(),
                        },
                    }];
                }
                vec![]
            }
        }
    }
}

/// Map transcript lines (as text) to envelopes. Used by tests.
pub fn transcript_events(text: &str, partner: Option<&str>) -> Vec<Envelope> {
    let mut st = TranscriptState::default();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .flat_map(|l| st.feed(l, partner, now_ms()))
        .collect()
}

/// Tail a Claude Code session JSONL from its END (no replay) on a background
/// thread, sending the same events the hooks would.
pub fn spawn_transcript(path: PathBuf, tx: Sender<Envelope>) -> io::Result<()> {
    spawn_transcript_with(path, tx, None, None)
}

/// [`spawn_transcript`] with an explicit partner (Neon) terminal id. With no
/// id and no `BIGBRAIN_PARTNER_ID`, `session` is used to discover the partner
/// through Herdr on the tailer thread (retried a few times, never blocks the UI).
pub fn spawn_transcript_with(
    path: PathBuf,
    tx: Sender<Envelope>,
    partner: Option<String>,
    session: Option<String>,
) -> io::Result<()> {
    spawn_transcript_follow(path, None, tx, partner, session, None)
}

/// How long the followed transcript must be silent before the tailer may
/// move to a newer one in the same project directory.
pub const STALE_MS: u64 = 120_000;
/// How often the project directory is re-scanned.
const RESCAN: Duration = Duration::from_secs(5);

/// `parent-dir/basename` of a path, for debug notes (never the full path).
fn short_path(p: &Path) -> String {
    let base = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
    let parent = p
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .unwrap_or("?");
    format!("{parent}/{base}")
}

/// The full tailer. `follow_dir` is the Claude project directory the file
/// lives in: with it, the tailer stays locked to `path` and only moves to the
/// newest top-level transcript there once `path` has been silent for
/// [`STALE_MS`] (hysteresis: a busy helper or second session never steals it).
pub fn spawn_transcript_follow(
    path: PathBuf,
    follow_dir: Option<PathBuf>,
    tx: Sender<Envelope>,
    partner: Option<String>,
    session: Option<String>,
    tap: Option<super::DebugTap>,
) -> io::Result<()> {
    let mut offset = fs::metadata(&path)?.len();
    let mut path = path;
    let mut partner = partner
        .or_else(super::partner_id_from_env)
        .filter(|p| !p.is_empty());
    let mut tries = 0u32;
    let mut last_try: Option<std::time::Instant> = None;
    let mut last_scan = std::time::Instant::now();
    if let Some(t) = &tap {
        t.note(
            "claude_transcript",
            json!({ "transcript": short_path(&path), "partner": partner }),
        );
    }
    std::thread::Builder::new()
        .name("bigbrain-claude-transcript".into())
        .spawn(move || {
            let mut st = TranscriptState::default();
            let mut pending: Vec<u8> = Vec::new();
            loop {
                std::thread::sleep(Duration::from_millis(200));
                if partner.is_none()
                    && tries < 30
                    && let Some(sess) = &session
                    && last_try.is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
                {
                    tries += 1;
                    last_try = Some(std::time::Instant::now());
                    partner = discover_partner_id(sess);
                    if let (Some(t), Some(p)) = (&tap, &partner) {
                        t.note("claude_partner", json!({ "partner": p }));
                    }
                }
                if let Some(dir) = &follow_dir
                    && last_scan.elapsed() >= RESCAN
                {
                    last_scan = std::time::Instant::now();
                    if let Some(next) = retarget(dir, &path, SystemTime::now()) {
                        if let Some(t) = &tap {
                            t.note(
                                "claude_transcript_switch",
                                json!({ "from": short_path(&path), "to": short_path(&next) }),
                            );
                        }
                        offset = fs::metadata(&next).map_or(0, |m| m.len());
                        path = next;
                        pending.clear();
                        st = TranscriptState::default();
                    }
                }
                let Ok(mut f) = fs::File::open(&path) else {
                    continue;
                };
                let Ok(len) = f.metadata().map(|m| m.len()) else {
                    continue;
                };
                if len < offset {
                    offset = 0;
                    pending.clear();
                }
                if len == offset || f.seek(SeekFrom::Start(offset)).is_err() {
                    continue;
                }
                let mut buf = Vec::new();
                if f.take(len - offset).read_to_end(&mut buf).is_err() {
                    continue;
                }
                offset += buf.len() as u64;
                pending.extend_from_slice(&buf);
                let Some(last_nl) = pending.iter().rposition(|&b| b == b'\n') else {
                    continue;
                };
                let rest = pending.split_off(last_nl + 1);
                let chunk = std::mem::replace(&mut pending, rest);
                for raw in chunk.split(|&b| b == b'\n') {
                    let Ok(line) = std::str::from_utf8(raw) else {
                        continue;
                    };
                    if line.trim().is_empty() {
                        continue;
                    }
                    for env in st.feed(line, partner.as_deref(), now_ms()) {
                        if tx.send(env).is_err() {
                            return;
                        }
                    }
                }
            }
        })?;
    Ok(())
}

/// Should the tailer leave `current` for another transcript in `dir`? Only when
/// `current` has been silent for [`STALE_MS`] and a different top-level
/// transcript is newer.
pub fn retarget(dir: &Path, current: &Path, now: SystemTime) -> Option<PathBuf> {
    let cur_m = fs::metadata(current).and_then(|m| m.modified()).ok();
    let stale = cur_m.is_none_or(|m| {
        now.duration_since(m)
            .is_ok_and(|d| d >= Duration::from_millis(STALE_MS))
    });
    if !stale {
        return None;
    }
    let (m, p) = newest_jsonl(dir)?;
    (p != current && cur_m.is_none_or(|c| m > c)).then_some(p)
}

/// True when the file's first JSON line is a subagent (sidechain) line, i.e.
/// it is a helper's transcript, not a main session. Unreadable or unparseable
/// files count as main so odd layouts still work.
fn sidechain_only(p: &Path) -> bool {
    let Ok(f) = fs::File::open(p) else {
        return false;
    };
    let mut buf = Vec::new();
    if f.take(64 * 1024).read_to_end(&mut buf).is_err() {
        return false;
    }
    String::from_utf8_lossy(&buf)
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|v| v.get("isSidechain").and_then(Value::as_bool))
        == Some(true)
}

/// Newest top-level `*.jsonl` directly inside `dir` (never subdirectories such
/// as `<session>/subagents/`), skipping sidechain-only files.
fn newest_jsonl(dir: &Path) -> Option<(SystemTime, PathBuf)> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .filter(|(_, p)| !sidechain_only(p))
        .max_by_key(|(t, _)| *t)
}

/// Claude's project directory name for a working directory: every character
/// that is not an ASCII letter or digit becomes `-`.
fn project_dir_name(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Working directory of the Opus Herdr terminal (asks `hc`, so call it off the
/// UI thread when possible). `None` when no pair is found or `hc` fails.
pub fn discover_opus_cwd(session: &str) -> Option<PathBuf> {
    let (opus, _) = super::herdr::discover_live_pair(session)?;
    let out = std::process::Command::new("hc")
        .args(["get", &opus, "--json"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    str_of(&v, "cwd").map(PathBuf::from)
}

/// The project directory and newest top-level transcript for the Claude
/// session in the Opus terminal's working directory `cwd`.
pub fn find_opus_transcript_in(root: &Path, cwd: &Path) -> Option<(PathBuf, PathBuf)> {
    let dir = root.join(project_dir_name(cwd));
    newest_jsonl(&dir).map(|(_, p)| (dir, p))
}

/// [`find_opus_transcript_in`] under `~/.claude/projects`.
pub fn find_opus_transcript(cwd: &Path) -> Option<(PathBuf, PathBuf)> {
    let home = std::env::var_os("HOME")?;
    find_opus_transcript_in(&PathBuf::from(home).join(".claude/projects"), cwd)
}

/// Most recently modified `*.jsonl` under `~/.claude/projects/<dir>/`, where
/// `<dir>` is `project_dir_hint` with `/` (and `.`) replaced by `-`, else the
/// most recent across all projects.
pub fn find_latest_transcript(project_dir_hint: Option<&Path>) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    find_latest_in(
        &PathBuf::from(home).join(".claude/projects"),
        project_dir_hint,
    )
}

/// [`find_latest_transcript`] with an explicit projects root (tests).
pub fn find_latest_in(root: &Path, hint: Option<&Path>) -> Option<PathBuf> {
    if let Some(h) = hint
        && let Some((_, p)) = newest_jsonl(&root.join(project_dir_name(h)))
    {
        return Some(p);
    }
    fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| newest_jsonl(&e.path()))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

#[cfg(test)]
mod footer_tests {
    use super::*;

    fn has_user_prompt(evs: &[Event]) -> bool {
        evs.iter().any(|e| matches!(e, Event::UserPrompt { .. }))
    }

    #[test]
    fn harness_wrappers_are_not_user_turns() {
        for raw in [
            "<agent-message from=\"a94\">[Subagent hand-back] The text below is the report</agent-message>",
            "<task-notification>\n<task-id>a1</task-id>\n</task-notification>",
            "<system-reminder>\nnote\n</system-reminder>",
            "<user-prompt-submit-hook>blocked</user-prompt-submit-hook>",
            "<local-command-stdout>ok</local-command-stdout>",
            "<command-name>/clear</command-name>",
            "<bash-input>ls</bash-input>",
            "<teammate-message teammate_id=\"x\">hi</teammate-message>",
            "[SYSTEM NOTIFICATION] something happened",
            "[Request interrupted by user]",
            "Caveat: The messages below were generated by the user",
            "[Image #1]",
            "<hc from=\"someone\">relayed text</hc>",
        ] {
            assert!(!has_user_prompt(&prompt_events(raw, Some("t1a"))), "{raw}");
        }
        // Even a wrapper that was never footered, inside a transcript line.
        let mut st = TranscriptState::default();
        let line = json!({"type":"user","message":{"content":"<agent-message from=\"a94\">[Subagent hand-back] x</agent-message>"}});
        assert!(!has_user_prompt(&st.line(&line.to_string(), None).unwrap()));
    }

    #[test]
    fn footer_message_is_a_user_turn_with_clean_text() {
        let msg = crate::telemetry::footer::with_footer("<system-reminder> keep going", "s1");
        let evs = prompt_events(&msg, None);
        assert!(evs.contains(&Event::UserPrompt {
            gist: "<system-reminder> keep going".into()
        }));
        let plain = prompt_events("fix the bug", None);
        assert!(has_user_prompt(&plain));
    }

    #[test]
    fn tui_footer_never_reaches_the_user_prompt_gist() {
        let msg = crate::telemetry::footer::with_footer("fix the login bug", "s1");
        let evs = prompt_events(&msg, None);
        assert!(evs.contains(&Event::UserPrompt {
            gist: "fix the login bug".into()
        }));
        for e in &evs {
            if let Event::UserPrompt { gist } = e {
                assert!(!gist.contains("bigbrain-tui"));
            }
        }
    }
}

#[cfg(test)]
mod background_agent_tests {
    use super::*;

    fn feed(st: &mut TranscriptState, v: Value) -> Vec<Event> {
        st.line(&v.to_string(), None).unwrap()
    }

    #[test]
    fn async_agent_limb_lives_until_task_notification() {
        let mut st = TranscriptState::default();
        let start = feed(
            &mut st,
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Agent",
                "input":{"description":"job","run_in_background":"true"}}]}}),
        );
        assert!(
            start
                .iter()
                .any(|e| matches!(e, Event::LimbStart { id, .. } if id == "tu1"))
        );
        let result = feed(
            &mut st,
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1",
                "content":[{"type":"text","text":"Async agent launched successfully.\nThe agent is working in the background."}]}]}}),
        );
        assert!(!result.iter().any(|e| matches!(e, Event::LimbEnd { .. })));
        let done = feed(
            &mut st,
            json!({"type":"user","message":{"content":"<task-notification>\n<task-id>a1</task-id>\n<tool-use-id>tu1</tool-use-id>\n<status>completed</status>\n</task-notification>"}}),
        );
        assert!(done.contains(&Event::LimbEnd {
            id: "tu1".into(),
            ok: true
        }));
    }
}

#[cfg(test)]
mod partner_ask_tests {
    use super::*;

    #[test]
    fn recognises_generic_and_private_wrappers() {
        let g = |c| partner_ask_gist_with(c, None);
        assert_eq!(
            g("bigbrain-neon ask \"check the plan\"").as_deref(),
            Some("check the plan")
        );
        assert_eq!(
            g("acme-neon ask hello there").as_deref(),
            Some("hello there")
        );
        assert_eq!(
            g("FOO=1 ~/.local/bin/bigbrain-neon ask 'x'").as_deref(),
            Some("x")
        );
        assert_eq!(g("bigbrain-neon partner"), None);
        assert_eq!(g("echo bigbrain-neon ask hi"), None);
        assert_eq!(g("bigbrain-neon asking x"), None);
        assert_eq!(
            partner_ask_gist_with("myrelay ask hi", Some("myrelay")).as_deref(),
            Some("hi")
        );
    }

    #[test]
    fn tool_lines_mirror_the_neon_wing() {
        let l = |c: &str| tool_line("Bash", &json!({ "command": c }));
        assert_eq!(l("acme-neon ask \"hi\""), "messaging Neon");
        assert_eq!(l("bigbrain-neon ask hi"), "messaging Neon");
        assert!(checks_partner("hc read t9 --lines 5", Some("t9")));
        assert!(!checks_partner("hc read t8", Some("t9")));
        assert!(!checks_partner("hc read t9", None));
        assert_eq!(l("ls -la"), "running ls");
    }

    #[test]
    fn bash_pre_tool_emits_a_spark_to_neon() {
        let input = json!({"command": "acme-neon ask \"look at this\""});
        let ev = pre_tool("Bash", &input, "t1");
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::PartnerMsg { from: Half::Opus, to: Half::Neon, gist } if gist == "look at this"
        )));
        let plain = pre_tool("Bash", &json!({"command": "ls"}), "t2");
        assert!(plain.iter().all(|e| !matches!(e, Event::PartnerMsg { .. })));
    }
}
