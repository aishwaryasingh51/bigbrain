//! Herdr side of the telemetry plane.
//!
//! Discovers the live Opus/Neon terminal pair, seeds initial state from
//! `hc get` / `hc ls`, and streams `hc events --json` for both halves and
//! their child limbs into the telemetry bus.

use super::{DEFAULT_GIST_LEN, Envelope, Event, Half, now_ms, sanitize_summary};
use crate::brain::Pool;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;

const MALFORMED_THRESHOLD: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
enum HalfStatusKind {
    Working,
    Idle,
    Blocked(String),
    Finished,
}

#[derive(Clone, Debug, Default)]
struct HalfTrack {
    last_kind: Option<HalfStatusKind>,
    awaiting_approval: bool,
}

/// Pure, unit-testable parser for `hc get` / `hc events --json` payloads.
#[derive(Debug)]
pub struct HerdrParser {
    opus_addr: String,
    neon_addr: String,
    halves: [HalfTrack; 2],
    children: HashSet<String>,
    malformed_streak: usize,
    degraded_emitted: bool,
    /// Last Claude stand-in state read from the `neon.fallback` label.
    stand_in: Option<bool>,
}

impl HerdrParser {
    pub fn new(opus_addr: String, neon_addr: String) -> Self {
        Self {
            opus_addr,
            neon_addr,
            halves: [HalfTrack::default(), HalfTrack::default()],
            children: HashSet::new(),
            malformed_streak: 0,
            degraded_emitted: false,
            stand_in: None,
        }
    }

    /// Parse one JSON line from `hc events --json` or `hc get --json`.
    pub fn parse_line(&mut self, line: &str, ts_ms: u64) -> Vec<Envelope> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return vec![];
        }

        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            return self.record_malformed(ts_ms);
        };
        if !val.is_object() {
            return self.record_malformed(ts_ms);
        }
        self.malformed_streak = 0;

        self.parse_value(&val, ts_ms)
    }

    fn parse_value(&mut self, val: &Value, ts_ms: u64) -> Vec<Envelope> {
        let mut out = Vec::new();

        if let Some(terms) = val.get("terminals").and_then(Value::as_array) {
            for term in terms {
                if let Some(view) = extract_terminal_view(term, None) {
                    self.apply_view(&view, ts_ms, &mut out);
                }
            }
            return out;
        }

        if val.get("jsonrpc").is_some() {
            let method = val.get("method").and_then(Value::as_str).unwrap_or("");
            if method != "event" {
                return out;
            }
            let Some(params) = val.get("params") else {
                return out;
            };
            let param_addr = params.get("terminal").and_then(Value::as_str);
            let ev_type = params.get("type").and_then(Value::as_str).unwrap_or("");
            let data = params.get("data");

            match ev_type {
                "finished" | "removed" => {
                    let Some(addr) = param_addr
                        .or_else(|| data.and_then(|d| d.get("address")).and_then(Value::as_str))
                    else {
                        return out;
                    };
                    if addr == self.opus_addr {
                        self.finish_half(Half::Opus, ts_ms, &mut out);
                    } else if addr == self.neon_addr {
                        self.finish_half(Half::Neon, ts_ms, &mut out);
                    } else if self.children.remove(addr) {
                        let exit_code = data
                            .and_then(|d| d.get("exit_code"))
                            .and_then(Value::as_i64);
                        out.push(Envelope {
                            ts_ms,
                            event: Event::LimbEnd {
                                id: format!("hc:{addr}"),
                                ok: exit_code.unwrap_or(0) == 0,
                            },
                        });
                    }
                }
                "status" | "status_changed" | "updated" => {
                    let Some(data_obj) = data else {
                        return out;
                    };
                    let resolved_addr =
                        param_addr.or_else(|| data_obj.get("address").and_then(Value::as_str));
                    if resolved_addr == Some(self.opus_addr.as_str()) {
                        self.apply_jsonrpc_half_status(Half::Opus, data_obj, ts_ms, &mut out);
                    } else if resolved_addr == Some(self.neon_addr.as_str()) {
                        self.apply_jsonrpc_half_status(Half::Neon, data_obj, ts_ms, &mut out);
                    } else if ev_type == "updated"
                        && let Some(view) = extract_terminal_view(data_obj, param_addr)
                    {
                        self.apply_view(&view, ts_ms, &mut out);
                    }
                }
                "created" => {
                    if let Some(data_obj) = data
                        && let Some(view) = extract_terminal_view(data_obj, param_addr)
                    {
                        self.apply_view(&view, ts_ms, &mut out);
                    }
                }
                _ => {}
            }
            return out;
        }

        if let Some(view) = extract_terminal_view(val, None) {
            self.apply_view(&view, ts_ms, &mut out);
        }
        out
    }

    fn apply_view(&mut self, view: &TerminalView<'_>, ts_ms: u64, out: &mut Vec<Envelope>) {
        if view.address == self.neon_addr
            && let Some(active) = view.fallback
            && self.stand_in.unwrap_or(false) != active
        {
            self.stand_in = Some(active);
            out.push(Envelope {
                ts_ms,
                event: Event::StandIn {
                    active,
                    model: active.then(|| "sonnet-5.6".to_string()),
                },
            });
        }
        if view.address == self.opus_addr {
            self.apply_half(Half::Opus, view, ts_ms, out);
        } else if view.address == self.neon_addr {
            self.apply_half(Half::Neon, view, ts_ms, out);
        } else if let Some(parent) = view.parent {
            let parent_half = if parent == self.opus_addr {
                Some(Half::Opus)
            } else if parent == self.neon_addr {
                Some(Half::Neon)
            } else {
                None
            };
            if let Some(half) = parent_half {
                self.apply_child(half, view, ts_ms, out);
            }
        }
    }

    fn apply_jsonrpc_half_status(
        &mut self,
        half: Half,
        data_obj: &Value,
        ts_ms: u64,
        out: &mut Vec<Envelope>,
    ) {
        if data_obj.get("status").is_some() {
            if data_obj.get("state").and_then(Value::as_str) == Some("finished") {
                self.finish_half(half, ts_ms, out);
                return;
            }
            let status = extract_status_from_obj(data_obj);
            self.apply_half_status(half, &status, ts_ms, out);
        } else {
            let status = StatusInfo {
                state: data_obj.get("state").and_then(Value::as_str),
                kind: data_obj.get("kind").and_then(Value::as_str),
                msg: data_obj.get("msg").and_then(Value::as_str),
            };
            self.apply_half_status(half, &status, ts_ms, out);
        }
    }

    fn record_malformed(&mut self, ts_ms: u64) -> Vec<Envelope> {
        self.malformed_streak += 1;
        if self.malformed_streak >= MALFORMED_THRESHOLD && !self.degraded_emitted {
            self.degraded_emitted = true;
            return vec![
                Envelope {
                    ts_ms,
                    event: Event::TelemetryDegraded {
                        half: Half::Opus,
                        reason: "herdr stream".into(),
                    },
                },
                Envelope {
                    ts_ms,
                    event: Event::TelemetryDegraded {
                        half: Half::Neon,
                        reason: "herdr stream".into(),
                    },
                },
            ];
        }
        vec![]
    }

    fn finish_half(&mut self, half: Half, ts_ms: u64, out: &mut Vec<Envelope>) {
        let idx = match half {
            Half::Opus => 0,
            Half::Neon => 1,
        };
        let track = &mut self.halves[idx];
        if track.awaiting_approval {
            track.awaiting_approval = false;
            out.push(Envelope {
                ts_ms,
                event: Event::ApprovalCleared { half },
            });
        }
        if track.last_kind != Some(HalfStatusKind::Finished) {
            track.last_kind = Some(HalfStatusKind::Finished);
            out.push(Envelope {
                ts_ms,
                event: Event::Idle { half },
            });
            out.push(Envelope {
                ts_ms,
                event: Event::HalfLeft { half },
            });
        }
    }

    fn apply_half(
        &mut self,
        half: Half,
        view: &TerminalView<'_>,
        ts_ms: u64,
        out: &mut Vec<Envelope>,
    ) {
        if view.term_state == Some("finished") {
            self.finish_half(half, ts_ms, out);
            return;
        }
        self.apply_half_status(half, &view.status, ts_ms, out);
    }

    fn apply_half_status(
        &mut self,
        half: Half,
        status: &StatusInfo<'_>,
        ts_ms: u64,
        out: &mut Vec<Envelope>,
    ) {
        let idx = match half {
            Half::Opus => 0,
            Half::Neon => 1,
        };
        let track = &mut self.halves[idx];

        let Some(st) = status.state else {
            return;
        };

        match st {
            "working" => {
                if track.awaiting_approval {
                    track.awaiting_approval = false;
                    out.push(Envelope {
                        ts_ms,
                        event: Event::ApprovalCleared { half },
                    });
                }
                if track.last_kind != Some(HalfStatusKind::Working) {
                    track.last_kind = Some(HalfStatusKind::Working);
                    out.push(Envelope {
                        ts_ms,
                        event: Event::Working { half },
                    });
                }
            }
            "done" | "idle" => {
                if track.awaiting_approval {
                    track.awaiting_approval = false;
                    out.push(Envelope {
                        ts_ms,
                        event: Event::ApprovalCleared { half },
                    });
                }
                if track.last_kind != Some(HalfStatusKind::Idle) {
                    track.last_kind = Some(HalfStatusKind::Idle);
                    out.push(Envelope {
                        ts_ms,
                        event: Event::Idle { half },
                    });
                }
            }
            "blocked" => {
                // Folder-trust and sign-in prompts are not approvable commands:
                // surface the wording (honest.rs) and keep the approvals bar out.
                let attention = status.msg.filter(|m| {
                    let m = m.to_ascii_lowercase();
                    ["trust", "sign-in", "sign in", "login", "auth"]
                        .iter()
                        .any(|k| m.contains(k))
                });
                if let (Some(msg), true) = (attention, status.kind == Some("permission")) {
                    let reason = sanitize_summary(msg, DEFAULT_GIST_LEN);
                    if track.last_kind.as_ref() != Some(&HalfStatusKind::Blocked(reason.clone())) {
                        track.last_kind = Some(HalfStatusKind::Blocked(reason.clone()));
                        out.push(Envelope {
                            ts_ms,
                            event: Event::Blocked { half, reason },
                        });
                    }
                } else if status.kind == Some("permission") {
                    let cmd = sanitize_summary(status.msg.unwrap_or("approval"), DEFAULT_GIST_LEN);
                    let key = format!("permission:{cmd}");
                    if track.last_kind.as_ref() != Some(&HalfStatusKind::Blocked(key.clone())) {
                        track.last_kind = Some(HalfStatusKind::Blocked(key));
                        track.awaiting_approval = true;
                        out.push(Envelope {
                            ts_ms,
                            event: Event::ApprovalNeeded { half, cmd },
                        });
                        out.push(Envelope {
                            ts_ms,
                            event: Event::Blocked {
                                half,
                                reason: "permission".into(),
                            },
                        });
                    }
                } else {
                    let reason = sanitize_summary(
                        status.kind.or(status.msg).unwrap_or("blocked"),
                        DEFAULT_GIST_LEN,
                    );
                    if track.last_kind.as_ref() != Some(&HalfStatusKind::Blocked(reason.clone())) {
                        track.last_kind = Some(HalfStatusKind::Blocked(reason.clone()));
                        out.push(Envelope {
                            ts_ms,
                            event: Event::Blocked { half, reason },
                        });
                    }
                }
            }
            "error" => {
                let reason = sanitize_summary(
                    status.msg.or(status.kind).unwrap_or("error"),
                    DEFAULT_GIST_LEN,
                );
                if track.last_kind.as_ref() != Some(&HalfStatusKind::Blocked(reason.clone())) {
                    track.last_kind = Some(HalfStatusKind::Blocked(reason.clone()));
                    out.push(Envelope {
                        ts_ms,
                        event: Event::Blocked { half, reason },
                    });
                }
            }
            _ => {}
        }
    }

    fn apply_child(
        &mut self,
        parent_half: Half,
        view: &TerminalView<'_>,
        ts_ms: u64,
        out: &mut Vec<Envelope>,
    ) {
        let is_finished = view.term_state == Some("finished") || view.exit_code.is_some();
        if is_finished {
            if self.children.remove(view.address) {
                out.push(Envelope {
                    ts_ms,
                    event: Event::LimbEnd {
                        id: format!("hc:{}", view.address),
                        ok: view.exit_code.unwrap_or(0) == 0,
                    },
                });
            }
            return;
        }

        if self.children.insert(view.address.to_string()) {
            let (pool, model, job) = classify_child(parent_half, view);
            out.push(Envelope {
                ts_ms,
                event: Event::LimbStart {
                    id: format!("hc:{}", view.address),
                    half: parent_half,
                    pool,
                    model,
                    job,
                },
            });
        }
    }
}

/// Start following Herdr events for `session`, sending them to `tx`.
/// Returns once the follower thread is started.
pub fn spawn(session: &str, tx: Sender<Envelope>) -> io::Result<()> {
    let session = session.to_string();
    std::thread::Builder::new()
        .name("bigbrain-herdr".into())
        .spawn(move || follow_herdr(&session, tx))?;
    Ok(())
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn follow_herdr(session: &str, tx: Sender<Envelope>) {
    let Ok(mut child) = Command::new("hc")
        .args(["events", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        emit_degraded_both(&tx, "no herdr");
        return;
    };

    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        emit_degraded_both(&tx, "herdr stream");
        return;
    };

    let _guard = ChildGuard(child);
    let reader = BufReader::new(stdout);
    let mut parser: Option<HerdrParser> = env_opus_neon_pair().map(|(o, n)| HerdrParser::new(o, n));

    for line_res in reader.lines() {
        let Ok(line) = line_res else {
            break;
        };
        let ts = now_ms();
        if let Some(p) = parser.as_mut() {
            for env in p.parse_line(&line, ts) {
                if tx.send(env).is_err() {
                    return;
                }
            }
            continue;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parsed_val = serde_json::from_str::<Value>(trimmed).ok();
        let pair = parsed_val
            .as_ref()
            .and_then(|v| v.get("terminals").and_then(Value::as_array))
            .and_then(|terms| {
                let space = discover_current_space_from_terminals(terms);
                let hint = super::partner_id_from_env();
                discover_pair_from_terminals(terms, space.as_deref(), session, hint.as_deref())
            })
            .or_else(|| discover_live_pair(session));

        let Some((opus_addr, neon_addr)) = pair else {
            emit_degraded_both(&tx, "no pair");
            return;
        };

        let mut p = HerdrParser::new(opus_addr, neon_addr);
        let envs = if let Some(val) = parsed_val.as_ref().filter(|v| v.is_object()) {
            p.parse_value(val, ts)
        } else {
            p.parse_line(&line, ts)
        };
        for env in envs {
            if tx.send(env).is_err() {
                return;
            }
        }
        parser = Some(p);
    }

    if parser.is_none() && discover_live_pair(session).is_none() {
        emit_degraded_both(&tx, "no pair");
    } else {
        emit_degraded_both(&tx, "herdr stream");
    }
}

fn emit_degraded_both(tx: &Sender<Envelope>, reason: &str) {
    let ts_ms = now_ms();
    let _ = tx.send(Envelope {
        ts_ms,
        event: Event::TelemetryDegraded {
            half: Half::Opus,
            reason: reason.into(),
        },
    });
    let _ = tx.send(Envelope {
        ts_ms,
        event: Event::TelemetryDegraded {
            half: Half::Neon,
            reason: reason.into(),
        },
    });
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_opus_neon_pair() -> Option<(String, String)> {
    match (
        env_non_empty("BIGBRAIN_OPUS_TERM"),
        env_non_empty("BIGBRAIN_NEON_TERM"),
    ) {
        (Some(o), Some(n)) => Some((o, n)),
        _ => None,
    }
}

fn discover_current_space_from_terminals(terminals: &[Value]) -> Option<String> {
    let term_id = env_non_empty("HC_TERMINAL_ID")?;
    if let Some(found) = terminals
        .iter()
        .find(|t| t.get("address").and_then(Value::as_str) == Some(term_id.as_str()))
    {
        return terminal_space(found).map(str::to_string);
    }
    let detail = hc_get_value(&term_id)?;
    terminal_space(&detail).map(str::to_string)
}

/// A pair found by [`unique_live_pair`], or why none was chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PairLookup {
    Found((String, String)),
    /// More than one candidate pair and nothing explicit to tell them apart.
    Several,
    None,
}

/// Like [`discover_live_pair`] but built for sending keys: it only answers
/// when the pair is unambiguous. `explicit` is a terminal the user named
/// (`--relay`, `BIGBRAIN_OPUS_TERM`): the pair containing it is the one.
pub(crate) fn unique_live_pair(session: &str, explicit: Option<&str>) -> PairLookup {
    if let Some(pair) = env_opus_neon_pair() {
        return PairLookup::Found(pair);
    }
    let Some(details) = live_details() else {
        return PairLookup::None;
    };
    let current_space = discover_current_space_from_terminals(&details);
    let partner_hint = super::partner_id_from_env();
    unique_pair_from_terminals(
        &details,
        current_space.as_deref(),
        session,
        partner_hint.as_deref(),
        explicit,
    )
}

/// Pure core of [`unique_live_pair`].
pub(crate) fn unique_pair_from_terminals(
    terminals: &[Value],
    current_space: Option<&str>,
    session: &str,
    partner_hint: Option<&str>,
    explicit: Option<&str>,
) -> PairLookup {
    let mut cands = pair_candidates(terminals, current_space, session, partner_hint);
    if let Some(e) = explicit.map(str::trim).filter(|e| !e.is_empty()) {
        cands.retain(|(_, (o, n))| o == e || n == e);
    } else if cands.len() > 1 {
        // Several pairs: only one the user configured (the partner hint or
        // the session id naming a terminal) may win. Never "newest wins".
        let primary = cands.iter().filter(|(k, _)| k.primary).count();
        if primary != 1 {
            return PairLookup::Several;
        }
        cands.retain(|(k, _)| k.primary);
    }
    match cands.len() {
        0 => PairLookup::None,
        1 => PairLookup::Found(cands.remove(0).1),
        _ => PairLookup::Several,
    }
}

fn live_details() -> Option<Vec<Value>> {
    let ls_raw = run_hc_json(&["ls", "--json"])?;
    let ls: Value = serde_json::from_str(&ls_raw).ok()?;
    let terms = ls.get("terminals").and_then(Value::as_array)?;
    let mut details = Vec::new();
    for t in terms {
        if t.get("state").and_then(Value::as_str) != Some("live") {
            continue;
        }
        let Some(addr) = t.get("address").and_then(Value::as_str) else {
            continue;
        };
        details.push(hc_get_value(addr).unwrap_or_else(|| t.clone()));
    }
    Some(details)
}

pub(crate) fn discover_live_pair(session: &str) -> Option<(String, String)> {
    if let Some(pair) = env_opus_neon_pair() {
        return Some(pair);
    }

    let ls_raw = run_hc_json(&["ls", "--json"])?;
    let ls: Value = serde_json::from_str(&ls_raw).ok()?;
    let terms = ls.get("terminals").and_then(Value::as_array)?;

    let mut details = Vec::new();
    for t in terms {
        if t.get("state").and_then(Value::as_str) != Some("live") {
            continue;
        }
        let Some(addr) = t.get("address").and_then(Value::as_str) else {
            continue;
        };
        details.push(hc_get_value(addr).unwrap_or_else(|| t.clone()));
    }

    let current_space = discover_current_space_from_terminals(&details);
    let partner_hint = super::partner_id_from_env();
    discover_pair_from_terminals(
        &details,
        current_space.as_deref(),
        session,
        partner_hint.as_deref(),
    )
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct PairRank {
    primary: bool,
    hint: bool,
    space: bool,
    created_ms: u64,
}

pub(crate) fn discover_pair_from_terminals(
    terminals: &[Value],
    current_space: Option<&str>,
    session: &str,
    partner_hint: Option<&str>,
) -> Option<(String, String)> {
    let mut best: Option<(PairRank, (String, String))> = None;
    for (key, candidate) in pair_candidates(terminals, current_space, session, partner_hint) {
        let replace = match &best {
            None => true,
            Some((best_key, best_pair)) => {
                key > *best_key || (key == *best_key && candidate < *best_pair)
            }
        };
        if replace {
            best = Some((key, candidate));
        }
    }
    best.map(|(_, pair)| pair)
}

/// Every symmetric live Opus/Neon pair among `terminals`, ranked.
fn pair_candidates(
    terminals: &[Value],
    current_space: Option<&str>,
    session: &str,
    partner_hint: Option<&str>,
) -> Vec<(PairRank, (String, String))> {
    let live: HashMap<&str, &Value> = terminals
        .iter()
        .filter(|t| t.get("state").and_then(Value::as_str) == Some("live"))
        .filter_map(|t| {
            t.get("address")
                .and_then(Value::as_str)
                .filter(|a| !a.is_empty())
                .map(|a| (a, t))
        })
        .collect();

    let hint = partner_hint.map(str::trim).filter(|s| !s.is_empty());
    let sess = session.trim();
    let cur_space = current_space.map(str::trim).filter(|s| !s.is_empty());

    let mut out: Vec<(PairRank, (String, String))> = vec![];

    for (&addr_a, &term_a) in &live {
        let Some(partner_a) = neon_partner_label(term_a) else {
            continue;
        };
        if partner_a == addr_a || addr_a >= partner_a {
            continue;
        }
        let Some(&term_b) = live.get(partner_a) else {
            continue;
        };
        if neon_partner_label(term_b) != Some(addr_a) {
            continue;
        }

        let (opus_term, neon_term) = orient_pair(term_a, term_b);
        let opus_addr = opus_term
            .get("address")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let neon_addr = neon_term
            .get("address")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let hint_match = hint.is_some_and(|h| opus_addr == h || neon_addr == h);
        let session_match = !sess.is_empty() && (opus_addr == sess || neon_addr == sess);
        let space_match = cur_space.is_some_and(|sp| {
            terminal_space(opus_term) == Some(sp) || terminal_space(neon_term) == Some(sp)
        });
        let created = terminal_created_ms(opus_term).max(terminal_created_ms(neon_term));

        let key = PairRank {
            primary: hint_match || session_match,
            hint: hint_match,
            space: space_match,
            created_ms: created,
        };
        out.push((key, (opus_addr, neon_addr)));
    }
    out
}

fn orient_pair<'a>(a: &'a Value, b: &'a Value) -> (&'a Value, &'a Value) {
    match (detect_half_role(a), detect_half_role(b)) {
        (Some(Half::Neon), _) => (b, a),
        (_, Some(Half::Neon)) => (a, b),
        (Some(Half::Opus), _) => (a, b),
        (_, Some(Half::Opus)) => (b, a),
        (None, None) => (a, b),
    }
}

fn detect_half_role(term: &Value) -> Option<Half> {
    let is_neon_str = |s: &str| {
        let low = s.trim().to_ascii_lowercase();
        let base = basename(&low);
        base == "agy"
            || base == "antigravity"
            || low.contains("antigravity")
            || low.contains("neon-look")
    };
    let is_opus_str = |s: &str| {
        let low = s.trim().to_ascii_lowercase();
        let base = basename(&low);
        base == "claude" || base == "claude-code" || low == "claude" || low == "claude-code"
    };

    let mut candidates: Vec<&str> = Vec::new();
    if let Some(app) = term
        .get("status")
        .and_then(|s| s.get("app"))
        .and_then(Value::as_str)
    {
        candidates.push(app);
    }
    if let Some(agent) = term.get("agent").and_then(Value::as_str) {
        candidates.push(agent);
    }
    if let Some(fg_name) = term
        .get("foreground")
        .and_then(|f| f.get("name"))
        .and_then(Value::as_str)
    {
        candidates.push(fg_name);
    }
    if let Some(fg_argv) = term
        .get("foreground")
        .and_then(|f| f.get("argv"))
        .and_then(as_str_vec)
    {
        candidates.extend(fg_argv);
    }
    if let Some(argv) = term.get("argv").and_then(as_str_vec) {
        candidates.extend(argv);
    }

    if candidates.iter().any(|s| is_neon_str(s)) {
        return Some(Half::Neon);
    }
    if candidates.iter().any(|s| is_opus_str(s))
        || term
            .get("labels")
            .and_then(|l| l.get("bigbrain"))
            .and_then(Value::as_str)
            == Some("1")
    {
        return Some(Half::Opus);
    }
    None
}

fn terminal_space(detail: &Value) -> Option<&str> {
    detail
        .get("labels")
        .and_then(|l| l.get("herdr.space"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn terminal_created_ms(detail: &Value) -> u64 {
    detail
        .get("created_ms")
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

fn hc_get_value(addr: &str) -> Option<Value> {
    let raw = run_hc_json(&["get", addr, "--json"])?;
    serde_json::from_str(&raw).ok()
}

fn neon_partner_label(detail: &Value) -> Option<&str> {
    detail
        .get("labels")
        .and_then(|l| l.get("neon.partner"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn run_hc_json(args: &[&str]) -> Option<String> {
    let out = Command::new("hc")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

struct StatusInfo<'a> {
    state: Option<&'a str>,
    kind: Option<&'a str>,
    msg: Option<&'a str>,
}

struct TerminalView<'a> {
    address: &'a str,
    parent: Option<&'a str>,
    name: Option<&'a str>,
    term_state: Option<&'a str>,
    exit_code: Option<i64>,
    status: StatusInfo<'a>,
    argv: Vec<&'a str>,
    fg_name: Option<&'a str>,
    /// Whether the `neon.fallback` label is set; `None` when the payload has no labels.
    fallback: Option<bool>,
}

fn extract_status_from_obj(obj: &Value) -> StatusInfo<'_> {
    match obj.get("status") {
        Some(Value::String(s)) => StatusInfo {
            state: Some(s.as_str()),
            kind: obj.get("kind").and_then(Value::as_str),
            msg: obj.get("msg").and_then(Value::as_str),
        },
        Some(Value::Object(map)) => StatusInfo {
            state: map.get("state").and_then(Value::as_str),
            kind: map.get("kind").and_then(Value::as_str),
            msg: map.get("msg").and_then(Value::as_str),
        },
        _ => StatusInfo {
            state: None,
            kind: obj.get("kind").and_then(Value::as_str),
            msg: obj.get("msg").and_then(Value::as_str),
        },
    }
}

fn extract_terminal_view<'a>(
    val: &'a Value,
    fallback_addr: Option<&'a str>,
) -> Option<TerminalView<'a>> {
    let obj = val
        .get("terminal")
        .filter(|v| v.is_object())
        .or_else(|| val.get("value").filter(|v| v.is_object()))
        .or_else(|| val.get("data").filter(|v| v.is_object()))
        .unwrap_or(val);

    let address = obj
        .get("address")
        .and_then(Value::as_str)
        .or_else(|| obj.get("terminal").and_then(Value::as_str))
        .or(fallback_addr)?;

    let parent = obj.get("parent").and_then(Value::as_str);
    let name = obj.get("name").and_then(Value::as_str);
    let term_state = obj.get("state").and_then(Value::as_str);
    let exit_code = obj.get("exit_code").and_then(Value::as_i64);

    let status = extract_status_from_obj(obj);

    let fg = obj.get("foreground");
    let argv = fg
        .and_then(|f| f.get("argv"))
        .and_then(as_str_vec)
        .or_else(|| obj.get("argv").and_then(as_str_vec))
        .unwrap_or_default();
    let fg_name = fg.and_then(|f| f.get("name")).and_then(Value::as_str);
    let fallback = obj.get("labels").filter(|l| l.is_object()).map(|l| {
        l.get("neon.fallback")
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty())
    });

    Some(TerminalView {
        address,
        parent,
        name,
        term_state,
        exit_code,
        status,
        argv,
        fg_name,
        fallback,
    })
}

fn as_str_vec(val: &Value) -> Option<Vec<&str>> {
    let arr = val.as_array()?;
    Some(arr.iter().filter_map(Value::as_str).collect())
}

fn classify_child(parent_half: Half, view: &TerminalView<'_>) -> (Pool, String, String) {
    let exe = view
        .argv
        .first()
        .map(|s| basename(s))
        .or(view.fg_name)
        .unwrap_or("");
    let exe_low = exe.to_ascii_lowercase();
    let model_flag = find_flag_value(&view.argv, "--model");

    let pool = if exe_low == "claude" || exe_low.starts_with("claude-") || exe_low == "claude-code"
    {
        Pool::Claude
    } else if exe_low == "agy" || exe_low == "antigravity" {
        if model_flag.is_some_and(|m| {
            let ml = m.to_ascii_lowercase();
            ml.contains("claude")
                || ml.contains("sonnet")
                || ml.contains("opus")
                || ml.contains("gpt")
        }) {
            Pool::AgyClaude
        } else {
            Pool::Gemini
        }
    } else if parent_half == Half::Opus {
        Pool::Claude
    } else {
        Pool::Gemini
    };

    let model = model_flag
        .map(short_model)
        .unwrap_or_else(|| "agent".to_string());

    let job_raw = view
        .name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| find_flag_value(&view.argv, "-i"))
        .or_else(|| find_flag_value(&view.argv, "-p"))
        .unwrap_or(if exe.is_empty() { "task" } else { exe });
    let job = sanitize_summary(job_raw, DEFAULT_GIST_LEN);

    (pool, model, job)
}

fn find_flag_value<'a>(argv: &[&'a str], flag: &str) -> Option<&'a str> {
    let prefix = format!("{flag}=");
    for (i, arg) in argv.iter().enumerate() {
        if let Some(val) = arg.strip_prefix(&prefix) {
            return Some(val);
        }
        if *arg == flag {
            return argv.get(i + 1).copied();
        }
    }
    None
}

fn basename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
}

fn short_model(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    if low.contains("sonnet-5-6") || low.contains("sonnet-5.6") {
        return "sonnet-5.6".to_string();
    }
    if low.contains("sonnet-5-5") || low.contains("sonnet-5.5") {
        return "sonnet-5.5".to_string();
    }
    if low.contains("opus-5-6") || low.contains("opus-5.6") {
        return "opus-5.6".to_string();
    }
    if low.contains("opus-4-6") || low.contains("opus-4.6") {
        return "opus-4.6".to_string();
    }
    if low.contains("haiku-4-5") || low.contains("haiku-4.5") {
        return "haiku-4.5".to_string();
    }
    if let Some(rest) = low.strip_prefix("gemini-4-") {
        return rest.to_string();
    }
    if let Some(rest) = low.strip_prefix("claude-") {
        return rest.to_string();
    }
    sanitize_summary(&low, 24)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_model_labels_current_and_previous_claude() {
        assert_eq!(short_model("claude-opus-5-6[1m]"), "opus-5.6");
        assert_eq!(short_model("claude-sonnet-5-6-medium"), "sonnet-5.6");
        assert_eq!(short_model("claude-sonnet-5-5-medium"), "sonnet-5.5");
    }

    #[test]
    fn trust_prompt_is_blocked_not_an_approval() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());
        let line = serde_json::json!({
            "address": "t1b",
            "state": "live",
            "status": {"state": "blocked", "kind": "permission", "msg": "Trust this folder?"}
        })
        .to_string();
        let ev: Vec<Event> = p
            .parse_line(&line, 5)
            .into_iter()
            .map(|e| e.event)
            .collect();
        assert_eq!(
            ev,
            vec![Event::Blocked {
                half: Half::Neon,
                reason: "Trust this folder?".into()
            }]
        );
        assert!(crate::honest::needs_attention(Half::Neon, "Trust this folder?").is_some());
    }

    #[test]
    fn half_transitions_approval_and_dedup() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());

        let working = serde_json::json!({
            "address": "t1a",
            "state": "live",
            "status": {"state": "working"}
        })
        .to_string();
        assert_eq!(
            p.parse_line(&working, 10)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![Event::Working { half: Half::Opus }]
        );
        // Repeated working event is deduplicated.
        assert!(p.parse_line(&working, 11).is_empty());

        let perm = serde_json::json!({
            "address": "t1a",
            "state": "live",
            "status": {"state": "blocked", "kind": "permission", "msg": "git push origin main"}
        })
        .to_string();
        assert_eq!(
            p.parse_line(&perm, 20)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![
                Event::ApprovalNeeded {
                    half: Half::Opus,
                    cmd: "git push origin main".into()
                },
                Event::Blocked {
                    half: Half::Opus,
                    reason: "permission".into()
                }
            ]
        );

        // Returning to working clears approval.
        assert_eq!(
            p.parse_line(&working, 30)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![
                Event::ApprovalCleared { half: Half::Opus },
                Event::Working { half: Half::Opus }
            ]
        );

        // Neon error -> Blocked.
        let err = serde_json::json!({
            "address": "t1b",
            "state": "live",
            "status": {"state": "error", "msg": "quota exhausted"}
        })
        .to_string();
        assert_eq!(
            p.parse_line(&err, 40)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![Event::Blocked {
                half: Half::Neon,
                reason: "quota exhausted".into()
            }]
        );

        let idle = serde_json::json!({
            "address": "t1b",
            "state": "live",
            "status": "done"
        })
        .to_string();
        assert_eq!(
            p.parse_line(&idle, 50)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![Event::Idle { half: Half::Neon }]
        );
    }

    #[test]
    fn child_limb_pool_classification_and_exit() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());

        let claude_child = serde_json::json!({
            "address": "t1c",
            "parent": "t1a",
            "name": "audit-tests",
            "state": "live",
            "foreground": {"argv": ["claude", "--model", "haiku", "-p", "check"]}
        })
        .to_string();
        assert_eq!(
            p.parse_line(&claude_child, 100)[0].event,
            Event::LimbStart {
                id: "hc:t1c".into(),
                half: Half::Opus,
                pool: Pool::Claude,
                model: "haiku".into(),
                job: "audit-tests".into()
            }
        );

        let agy_gemini_child = serde_json::json!({
            "address": "t1d",
            "parent": "t1b",
            "state": "live",
            "foreground": {"argv": ["agy", "--model", "gemini-4-hydrogen-low", "-i", "scan docs"]}
        })
        .to_string();
        assert_eq!(
            p.parse_line(&agy_gemini_child, 110)[0].event,
            Event::LimbStart {
                id: "hc:t1d".into(),
                half: Half::Neon,
                pool: Pool::Gemini,
                model: "hydrogen-low".into(),
                job: "scan docs".into()
            }
        );

        let agy_claude_child = serde_json::json!({
            "address": "t1e",
            "parent": "t1b",
            "state": "live",
            "foreground": {"argv": ["agy", "--model", "claude-sonnet-5-6-medium", "-i", "fix bug"]}
        })
        .to_string();
        assert_eq!(
            p.parse_line(&agy_claude_child, 120)[0].event,
            Event::LimbStart {
                id: "hc:t1e".into(),
                half: Half::Neon,
                pool: Pool::AgyClaude,
                model: "sonnet-5.6".into(),
                job: "fix bug".into()
            }
        );

        // Finish ok and non-zero.
        let end_ok = serde_json::json!({
            "address": "t1c",
            "parent": "t1a",
            "state": "finished",
            "exit_code": 0
        })
        .to_string();
        assert_eq!(
            p.parse_line(&end_ok, 200)[0].event,
            Event::LimbEnd {
                id: "hc:t1c".into(),
                ok: true
            }
        );

        let end_fail = serde_json::json!({
            "address": "t1d",
            "parent": "t1b",
            "state": "finished",
            "exit_code": 1
        })
        .to_string();
        assert_eq!(
            p.parse_line(&end_fail, 210)[0].event,
            Event::LimbEnd {
                id: "hc:t1d".into(),
                ok: false
            }
        );
    }

    #[test]
    fn finished_or_removed_half_emits_half_left_once() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());
        let fin = |addr: &str, ty: &str| {
            serde_json::json!({"jsonrpc":"2.0","method":"event",
                "params":{"terminal":addr,"type":ty,"data":{"exit_code":0}}})
            .to_string()
        };
        let evs: Vec<Event> = p
            .parse_line(&fin("t1b", "removed"), 1)
            .into_iter()
            .map(|e| e.event)
            .collect();
        assert_eq!(
            evs,
            vec![
                Event::Idle { half: Half::Neon },
                Event::HalfLeft { half: Half::Neon }
            ]
        );
        assert!(p.parse_line(&fin("t1b", "finished"), 2).is_empty());
        let evs = p.parse_line(&fin("t1a", "finished"), 3);
        assert!(
            evs.iter()
                .any(|e| e.event == Event::HalfLeft { half: Half::Opus })
        );
    }

    #[test]
    fn neon_fallback_label_toggles_stand_in() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());
        let snap = |label: &str| {
            serde_json::json!({"terminals":[
                {"address":"t1a","state":"running","labels":{"bigbrain":"1"}},
                {"address":"t1b","state":"running","labels":{"neon.fallback":label}}
            ]})
            .to_string()
        };
        let stand = |evs: Vec<Envelope>| {
            evs.into_iter()
                .map(|e| e.event)
                .filter(|e| matches!(e, Event::StandIn { .. }))
                .collect::<Vec<_>>()
        };
        assert!(stand(p.parse_line(&snap(""), 1)).is_empty());
        assert_eq!(
            stand(p.parse_line(&snap("claude"), 2)),
            vec![Event::StandIn {
                active: true,
                model: Some("sonnet-5.6".into())
            }]
        );
        assert!(stand(p.parse_line(&snap("manual"), 3)).is_empty());
        assert_eq!(
            stand(p.parse_line(&snap(""), 4)),
            vec![Event::StandIn {
                active: false,
                model: None
            }]
        );
    }

    #[test]
    fn wrapped_events_and_malformed_lines_fail_soft() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());
        let wrapped = serde_json::json!({
            "type": "status",
            "terminal": {
                "address": "t1b",
                "state": "live",
                "status": {"state": "working"}
            }
        })
        .to_string();
        assert_eq!(
            p.parse_line(&wrapped, 10)[0].event,
            Event::Working { half: Half::Neon }
        );

        assert!(p.parse_line("bad1", 20).is_empty());
        assert!(p.parse_line("bad2", 21).is_empty());
        let deg = p.parse_line("bad3", 22);
        assert_eq!(deg.len(), 2);
        assert!(matches!(
            deg[0].event,
            Event::TelemetryDegraded {
                half: Half::Opus,
                ..
            }
        ));
        assert!(matches!(
            deg[1].event,
            Event::TelemetryDegraded {
                half: Half::Neon,
                ..
            }
        ));
    }

    #[test]
    fn real_hc_events_jsonrpc_sequence_and_snapshot() {
        let mut p = HerdrParser::new("t1a".into(), "t1b".into());
        let no_degraded = |evs: &[Envelope]| {
            evs.iter()
                .all(|e| !matches!(e.event, Event::TelemetryDegraded { .. }))
        };

        // 1) Initial snapshot line.
        let snapshot = serde_json::json!({
            "channel": null,
            "seq": 100,
            "terminals": [
                {
                    "address": "t1a",
                    "parent": null,
                    "name": "opus",
                    "state": "live",
                    "status": {"app": "claude-code", "state": "done"},
                    "labels": {"neon.partner": "t1b", "bigbrain": "1"},
                    "created_ms": 1000
                },
                {
                    "address": "t1b",
                    "parent": null,
                    "name": "neon",
                    "state": "live",
                    "status": {"app": "neon-look", "state": "working"},
                    "labels": {"neon.partner": "t1a"},
                    "created_ms": 1001
                },
                {
                    "address": "t0a",
                    "parent": null,
                    "state": "finished",
                    "exit_code": 0,
                    "status": {"state": "done"},
                    "labels": {"neon.partner": "t0b"}
                },
                {
                    "address": "t1c",
                    "parent": "t1a",
                    "name": "initial-worker",
                    "state": "live",
                    "foreground": {"argv": ["claude", "--model", "haiku-4-5"]},
                    "status": null
                }
            ]
        })
        .to_string();
        let evs1 = p.parse_line(&snapshot, 100);
        assert!(no_degraded(&evs1));
        assert!(
            evs1.iter()
                .any(|e| e.event == Event::Idle { half: Half::Opus })
        );
        assert!(
            evs1.iter()
                .any(|e| e.event == Event::Working { half: Half::Neon })
        );
        assert!(evs1.iter().any(|e| e.event
            == Event::LimbStart {
                id: "hc:t1c".into(),
                half: Half::Opus,
                pool: Pool::Claude,
                model: "haiku-4.5".into(),
                job: "initial-worker".into(),
            }));

        // 2) Heartbeat -> ignored cleanly, zero degraded.
        let hb = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "heartbeat",
            "params": {"seq": 101}
        })
        .to_string();
        assert!(p.parse_line(&hb, 101).is_empty());

        // 3) JSON-RPC created child limb -> LimbStart with exact Pool.
        let created = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "terminal": "t1d",
                "type": "created",
                "seq": 102,
                "data": {
                    "address": "t1d",
                    "parent": "t1b",
                    "name": "worker",
                    "argv": ["agy", "--model", "gemini-4-hydrogen-low"],
                    "state": "live",
                    "status": null
                }
            }
        })
        .to_string();
        let evs3 = p.parse_line(&created, 102);
        assert_eq!(evs3.len(), 1);
        assert_eq!(
            evs3[0].event,
            Event::LimbStart {
                id: "hc:t1d".into(),
                half: Half::Neon,
                pool: Pool::Gemini,
                model: "hydrogen-low".into(),
                job: "worker".into(),
            }
        );

        // 4) JSON-RPC finished (no address/parent in data) -> LimbEnd ok: true.
        let finished = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "terminal": "t1d",
                "type": "finished",
                "seq": 103,
                "data": {"exit_code": 0, "finished_ms": 123456, "reason": "exited", "signal": null}
            }
        })
        .to_string();
        let evs4 = p.parse_line(&finished, 103);
        assert_eq!(
            evs4.into_iter().map(|e| e.event).collect::<Vec<_>>(),
            vec![Event::LimbEnd {
                id: "hc:t1d".into(),
                ok: true
            }]
        );

        // 5) JSON-RPC removed -> clean no-op.
        let removed = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "terminal": "t1d",
                "type": "removed",
                "seq": 104,
                "data": {}
            }
        })
        .to_string();
        assert!(p.parse_line(&removed, 104).is_empty());

        // 6) JSON-RPC status with direct status object in params.data.
        let st_work = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "terminal": "t1a",
                "type": "status",
                "seq": 105,
                "data": {"app": "claude-code", "state": "working"}
            }
        })
        .to_string();
        assert_eq!(
            p.parse_line(&st_work, 105)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![Event::Working { half: Half::Opus }]
        );

        let st_perm = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "terminal": "t1a",
                "type": "status",
                "seq": 106,
                "data": {
                    "app": "claude-code",
                    "state": "blocked",
                    "kind": "permission",
                    "msg": "cargo test"
                }
            }
        })
        .to_string();
        assert_eq!(
            p.parse_line(&st_perm, 106)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![
                Event::ApprovalNeeded {
                    half: Half::Opus,
                    cmd: "cargo test".into()
                },
                Event::Blocked {
                    half: Half::Opus,
                    reason: "permission".into()
                }
            ]
        );

        let st_done = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "terminal": "t1a",
                "type": "status",
                "seq": 107,
                "data": {"app": "claude-code", "state": "done"}
            }
        })
        .to_string();
        assert_eq!(
            p.parse_line(&st_done, 107)
                .into_iter()
                .map(|e| e.event)
                .collect::<Vec<_>>(),
            vec![
                Event::ApprovalCleared { half: Half::Opus },
                Event::Idle { half: Half::Opus }
            ]
        );

        // 7) Unknown JSON-RPC method / unknown params.type -> ignored cleanly, zero degraded.
        let unknown_method = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "pong",
            "params": {"seq": 108}
        })
        .to_string();
        let unknown_type = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {"terminal": "t1a", "type": "title", "seq": 109, "data": {"title": "x"}}
        })
        .to_string();
        let fg_ev = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {"terminal": "t1c", "type": "foreground", "seq": 110, "data": {"name": "claude"}}
        })
        .to_string();
        assert!(p.parse_line(&unknown_method, 108).is_empty());
        assert!(p.parse_line(&unknown_type, 109).is_empty());
        assert!(p.parse_line(&fg_ev, 110).is_empty());
        assert!(!p.degraded_emitted);
    }

    fn mk_term(
        addr: &str,
        state: &str,
        partner: Option<&str>,
        space: Option<&str>,
        created_ms: u64,
        app: &str,
    ) -> Value {
        let mut labels = serde_json::Map::new();
        if let Some(p) = partner {
            labels.insert("neon.partner".into(), Value::String(p.into()));
        }
        if let Some(s) = space {
            labels.insert("herdr.space".into(), Value::String(s.into()));
        }
        serde_json::json!({
            "address": addr,
            "state": state,
            "created_ms": created_ms,
            "labels": Value::Object(labels),
            "status": {"app": app, "state": "working"},
            "argv": [app]
        })
    }

    #[test]
    fn pair_discovery_ignores_dead_and_asymmetric_pairs() {
        let terms = vec![
            mk_term(
                "t0a",
                "finished",
                Some("t0b"),
                Some("sp-main"),
                5000,
                "claude",
            ),
            mk_term("t0b", "finished", Some("t0a"), Some("sp-main"), 5001, "agy"),
            mk_term("t9a", "live", Some("t9b"), Some("sp-main"), 4000, "claude"),
            mk_term("t9b", "live", None, Some("sp-main"), 4001, "agy"),
            mk_term("t1b", "live", Some("t1a"), Some("sp-main"), 2000, "agy"),
            mk_term("t1a", "live", Some("t1b"), Some("sp-main"), 2001, "claude"),
        ];
        assert_eq!(
            discover_pair_from_terminals(&terms, Some("sp-main"), "", None),
            Some(("t1a".into(), "t1b".into()))
        );

        let asymmetric_only = vec![
            mk_term("t9a", "live", Some("t9b"), Some("sp-main"), 4000, "claude"),
            mk_term("t9b", "live", None, Some("sp-main"), 4001, "agy"),
        ];
        assert_eq!(
            discover_pair_from_terminals(&asymmetric_only, Some("sp-main"), "", None),
            None
        );
    }

    #[test]
    fn pair_discovery_prefers_space_then_newest_then_hint() {
        let terms = vec![
            mk_term("t1a", "live", Some("t1b"), Some("sp-main"), 1000, "claude"),
            mk_term("t1b", "live", Some("t1a"), Some("sp-main"), 1001, "agy"),
            mk_term("t2a", "live", Some("t2b"), Some("sp-other"), 3000, "claude"),
            mk_term("t2b", "live", Some("t2a"), Some("sp-other"), 3001, "agy"),
        ];
        // Same space wins over newer pair in another space.
        assert_eq!(
            discover_pair_from_terminals(&terms, Some("sp-main"), "", None),
            Some(("t1a".into(), "t1b".into()))
        );
        // Unknown space picks newest pair.
        assert_eq!(
            discover_pair_from_terminals(&terms, None, "", None),
            Some(("t2a".into(), "t2b".into()))
        );
        // Explicit partner_hint overrides space and age.
        assert_eq!(
            discover_pair_from_terminals(&terms, Some("sp-main"), "", Some("t2b")),
            Some(("t2a".into(), "t2b".into()))
        );
    }

    #[test]
    fn unique_pair_fails_closed_on_several_pairs() {
        let two = vec![
            mk_term("t1a", "live", Some("t1b"), Some("sp"), 2001, "claude"),
            mk_term("t1b", "live", Some("t1a"), Some("sp"), 2000, "agy"),
            mk_term("t2a", "live", Some("t2b"), Some("sp"), 9001, "claude"),
            mk_term("t2b", "live", Some("t2a"), Some("sp"), 9000, "agy"),
        ];
        // Discovery would pick the newest; the strict lookup must not.
        assert!(discover_pair_from_terminals(&two, Some("sp"), "", None).is_some());
        assert_eq!(
            unique_pair_from_terminals(&two, Some("sp"), "", None, None),
            PairLookup::Several
        );
        // Naming a terminal, the session or the partner hint picks one.
        let found = |sess: &str, hint: Option<&str>, explicit: Option<&str>| {
            unique_pair_from_terminals(&two, Some("sp"), sess, hint, explicit)
        };
        assert_eq!(
            found("", None, Some("t1a")),
            PairLookup::Found(("t1a".into(), "t1b".into()))
        );
        assert_eq!(
            found("t2a", None, None),
            PairLookup::Found(("t2a".into(), "t2b".into()))
        );
        assert_eq!(
            found("", Some("t1b"), None),
            PairLookup::Found(("t1a".into(), "t1b".into()))
        );
        // An explicit terminal that belongs to no pair is not guessed around.
        assert_eq!(found("", None, Some("t7")), PairLookup::None);
        // One pair is fine; none is none.
        assert_eq!(
            unique_pair_from_terminals(&two[..2], None, "", None, None),
            PairLookup::Found(("t1a".into(), "t1b".into()))
        );
        assert_eq!(
            unique_pair_from_terminals(&[], None, "", None, None),
            PairLookup::None
        );
    }
}
