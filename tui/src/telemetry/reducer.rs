//! Folds the event stream into what the screens draw.
//!
//! [`Reducer::apply`] consumes events, [`Reducer::tick`] moves the clock
//! (expiring sparks and finished limbs), and [`Reducer::brain_state`] /
//! [`Reducer::wing_lines`] produce the frame inputs. Everything animated is
//! derived from timestamps, so a reducer never needs per-frame updates.

use super::{Envelope, Event, Half};
use crate::brain::{BrainState, Limb, Pool, Spark, SparkDir};

/// How long a partner spark takes to cross.
pub const SPARK_MS: u64 = 2500;
/// How long a finished limb stays drawn.
pub const LIMB_LINGER_MS: u64 = 3000;
/// A limb that never reports an end is dropped after this long.
pub const LIMB_MAX_AGE_MS: u64 = 15 * 60 * 1000;
/// Lines of fading trace kept per half.
pub const TRACE_LINES: usize = 2;
/// A running limb grows from 0 to 1 over this long after its start.
pub const LIMB_GROW_MS: u64 = 600;
/// Activity of a working half when nothing else happens.
pub const ACTIVITY_WORKING: f32 = 0.35;
/// Activity of an idle half when nothing else happens.
pub const ACTIVITY_IDLE: f32 = 0.05;
/// Each event for a half lifts its activity by this much (capped at 1.0).
pub const ACTIVITY_BUMP: f32 = 0.25;
/// Activity decays toward its baseline with this half-life.
pub const ACTIVITY_HALF_LIFE_MS: u64 = 3000;
/// A trace line fresher than this keeps the second wing line to itself.
pub const TRACE_FRESH_MS: u64 = 10_000;
/// Longest spark whisper, in characters.
pub const WHISPER_LEN: usize = 32;
/// Baseline activity for a half that is working or idle.
pub fn activity_baseline(working: bool) -> f32 {
    if working {
        ACTIVITY_WORKING
    } else {
        ACTIVITY_IDLE
    }
}

/// Activity `dt_ms` after it was `value`, decaying toward `baseline` with
/// [`ACTIVITY_HALF_LIFE_MS`]. A pure function of its inputs.
pub fn decay_activity(value: f32, baseline: f32, dt_ms: u64) -> f32 {
    let k = 0.5_f32.powf(dt_ms as f32 / ACTIVITY_HALF_LIFE_MS as f32);
    baseline + (value - baseline) * k
}

/// Progress of a limb for the renderer: it ramps 0..1 (ease-out) over
/// [`LIMB_GROW_MS`] while running, and after the end falls linearly back to
/// 0..1 "retraction" progress over [`LIMB_LINGER_MS`] (1.0 = gone).
pub fn limb_progress(start_ms: u64, end_ms: Option<u64>, now_ms: u64) -> f32 {
    match end_ms {
        None => {
            let x = (now_ms.saturating_sub(start_ms) as f32 / LIMB_GROW_MS as f32).clamp(0.0, 1.0);
            1.0 - (1.0 - x) * (1.0 - x)
        }
        Some(e) => (now_ms.saturating_sub(e) as f32 / LIMB_LINGER_MS as f32).clamp(0.0, 1.0),
    }
}

/// True for a terminal id such as `t5g` or `t12`.
fn is_term_id(w: &str) -> bool {
    let rest = w.strip_prefix('t').unwrap_or("");
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && rest.len() - digits <= 1 && rest[digits..].chars().all(|c| c.is_ascii_lowercase())
}

/// Remove `<tag ...>` / `</tag>` wrappers (only `<` followed by a letter or `/`).
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        let after = &rest[i + 1..];
        let looks_tag = after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match (looks_tag, after.find('>')) {
            (true, Some(j)) => {
                out.push_str(&rest[..i]);
                out.push(' ');
                rest = &after[j + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A leading `WORD WORD (note):` label written in capitals (parenthesised
/// parts do not count). Returns the text after it.
fn drop_caps_label(s: &str) -> &str {
    let Some(i) = s.find(':').filter(|&i| i <= 40) else {
        return s;
    };
    let mut head = String::new();
    let mut depth = 0u32;
    for c in s[..i].chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => head.push(c),
            _ => {}
        }
    }
    let has_upper = head.chars().any(char::is_uppercase);
    let has_lower = head.chars().any(char::is_lowercase);
    if has_upper && !has_lower {
        s[i + 1..].trim_start()
    } else {
        s
    }
}

/// Humanise a raw partner message into a quiet whisper of at most
/// [`WHISPER_LEN`] characters: markup and terminal ids removed (ids become
/// the recipient's name first, then the sender's), a shouted `LABEL:` dropped,
/// only the first clause kept. `from` is the sending half. May be empty.
pub fn whisper(gist: &str, from: Half) -> String {
    let text = strip_tags(gist);
    let (first, second) = (name(other(from)), name(from));
    let mut seen: Vec<String> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    for line in text.split(['\n', '\r']) {
        for w in line.split(' ').filter(|w| !w.is_empty()) {
            let core = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if is_term_id(core) {
                let idx = match seen.iter().position(|x| x == core) {
                    Some(i) => i,
                    None => {
                        seen.push(core.to_string());
                        seen.len() - 1
                    }
                };
                let who = if idx == 0 { first } else { second };
                words.push(w.replacen(core, who, 1));
            } else {
                words.push(w.to_string());
            }
        }
        words.push("\n".into());
    }
    let joined = words.join(" ");
    let mut clause = String::new();
    for part in joined.split('\n') {
        let part = part.trim();
        let part = drop_caps_label(part);
        clause = first_clause(part);
        if !clause.is_empty() {
            break;
        }
    }
    let clause = clause.split_whitespace().collect::<Vec<_>>().join(" ");
    cap_chars(&clause, WHISPER_LEN)
}

/// Text up to the first `. ` `; ` `: ` ` — ` boundary (a `.` or `:` only counts
/// before whitespace or at the end, so `a.rs` and `10:30` survive).
fn first_clause(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let next_ws = chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        let cut = match c {
            ';' | '—' => true,
            '.' | ':' => next_ws,
            _ => false,
        };
        if cut {
            break;
        }
        out.push(c);
    }
    out.trim().to_string()
}

fn cap_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.truncate(t.trim_end().len());
    t.push('…');
    t
}

fn other(h: Half) -> Half {
    match h {
        Half::Opus => Half::Neon,
        Half::Neon => Half::Opus,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct HalfView {
    status: String,
    trace: Vec<String>, // newest first, at most TRACE_LINES
    working: bool,
    blocked: Option<String>,
    approval: Option<String>,
    context_pct: Option<u8>,
    degraded: Option<String>,
    /// The half's terminal ended while attached.
    left: bool,
    /// Activity at `act_ms`, decaying toward the baseline afterwards.
    act: f32,
    act_ms: u64,
    /// When the status line last changed.
    status_ms: u64,
}

impl Default for HalfView {
    fn default() -> Self {
        Self {
            status: String::new(),
            trace: Vec::new(),
            working: false,
            blocked: None,
            approval: None,
            context_pct: None,
            degraded: None,
            left: false,
            act: ACTIVITY_IDLE,
            act_ms: 0,
            status_ms: 0,
        }
    }
}

impl HalfView {
    fn activity_at(&self, now: u64) -> f32 {
        decay_activity(
            self.act,
            activity_baseline(self.working),
            now.saturating_sub(self.act_ms),
        )
    }

    /// Fold decay up to `ts` into `act` (call before changing the baseline or bumping).
    fn settle(&mut self, ts: u64) {
        let ts = ts.max(self.act_ms);
        self.act = self.activity_at(ts);
        self.act_ms = ts;
    }

    fn bump(&mut self, ts: u64) {
        self.settle(ts);
        self.act = (self.act + ACTIVITY_BUMP).min(1.0);
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SparkRec {
    from: Half,
    gist: String,
    start_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct LimbRec {
    id: String,
    half: Half,
    pool: Pool,
    model: String,
    job: String,
    start_ms: u64,
    end_ms: Option<u64>,
}

/// Last known quota for a pool.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaView {
    pub remaining_pct: Option<u8>,
    pub stale: bool,
    pub resets_at: Option<String>,
}

/// Event-stream state. Cheap to clone.
#[derive(Clone, Debug, Default)]
pub struct Reducer {
    now_ms: u64,
    halves: [HalfView; 2],
    spark: Option<SparkRec>,
    limbs: Vec<LimbRec>,
    quota: [Option<QuotaView>; 3],
    stand_in: bool,
    stand_in_model: Option<String>,
    last_prompt: Option<String>,
    /// Live disagreements flagged per half (topics), cleared by `DisagreeClear`,
    /// `AnswerReady` and a new prompt.
    open_disagree: [Vec<String>; 2],
    /// Disagreement count of the latest delivered answer.
    residual_disagreements: u32,
    /// The current turn has a delivered answer. Set by `AnswerReady`; cleared
    /// only by a genuinely new prompt (see `begin_turn`), never by half activity.
    answered: bool,
    /// The prompt that was answered, so a replay of it does not start a new turn.
    answered_prompt: Option<String>,
}

fn hi(h: Half) -> usize {
    match h {
        Half::Opus => 0,
        Half::Neon => 1,
    }
}

fn pi(p: Pool) -> usize {
    match p {
        Pool::Claude => 0,
        Pool::Gemini => 1,
        Pool::AgyClaude => 2,
    }
}

fn name(h: Half) -> &'static str {
    match h {
        Half::Opus => "Opus",
        Half::Neon => "Neon",
    }
}

impl Reducer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply one event. The clock moves forward to the event's timestamp.
    pub fn apply(&mut self, env: &Envelope) {
        self.now_ms = self.now_ms.max(env.ts_ms);
        // A fresh event from a half means it is back (or never really left): drop "left".
        if let Event::HalfStatus { half, .. }
        | Event::Working { half }
        | Event::Idle { half }
        | Event::Blocked { half, .. }
        | Event::ApprovalNeeded { half, .. }
        | Event::Context { half, .. }
        | Event::LimbStart { half, .. }
        | Event::Disagree { half, .. } = &env.event
        {
            self.halves[hi(*half)].left = false;
        }
        match &env.event {
            Event::HalfStatus { half, line } => {
                let v = &mut self.halves[hi(*half)];
                v.bump(env.ts_ms);
                v.status_ms = env.ts_ms;
                if !v.status.is_empty() && v.status != *line {
                    let old = std::mem::replace(&mut v.status, line.clone());
                    v.trace.insert(0, old);
                    v.trace.truncate(TRACE_LINES);
                } else {
                    v.status.clone_from(line);
                }
            }
            Event::Working { half } => {
                let v = &mut self.halves[hi(*half)];
                v.settle(env.ts_ms);
                v.working = true;
                v.blocked = None;
            }
            Event::Idle { half } => {
                let v = &mut self.halves[hi(*half)];
                v.settle(env.ts_ms);
                v.working = false;
            }
            Event::Blocked { half, reason } => {
                let v = &mut self.halves[hi(*half)];
                v.settle(env.ts_ms);
                v.working = false;
                v.blocked = Some(reason.clone());
            }
            Event::PartnerMsg { from, to, gist } => {
                self.halves[hi(*from)].bump(env.ts_ms);
                self.halves[hi(*to)].bump(env.ts_ms);
                if from != to {
                    self.spark = Some(SparkRec {
                        from: *from,
                        gist: gist.clone(),
                        start_ms: env.ts_ms,
                    });
                }
            }
            Event::LimbStart {
                id,
                half,
                pool,
                model,
                job,
            } => {
                self.halves[hi(*half)].bump(env.ts_ms);
                self.limbs.retain(|l| l.id != *id);
                self.limbs.push(LimbRec {
                    id: id.clone(),
                    half: *half,
                    pool: *pool,
                    model: model.clone(),
                    job: job.clone(),
                    start_ms: env.ts_ms,
                    end_ms: None,
                });
            }
            Event::LimbEnd { id, .. } => {
                if let Some(l) = self.limbs.iter_mut().find(|l| l.id == *id) {
                    l.end_ms.get_or_insert(env.ts_ms);
                    let half = l.half;
                    self.halves[hi(half)].bump(env.ts_ms);
                }
            }
            Event::ApprovalNeeded { half, cmd } => {
                self.halves[hi(*half)].approval = Some(cmd.clone());
            }
            Event::ApprovalCleared { half } => self.halves[hi(*half)].approval = None,
            Event::Quota {
                pool,
                remaining_pct,
                stale,
                resets_at,
            } => {
                self.quota[pi(*pool)] = Some(QuotaView {
                    remaining_pct: *remaining_pct,
                    stale: *stale,
                    resets_at: resets_at.clone(),
                });
            }
            Event::Context { half, used_pct } => {
                self.halves[hi(*half)].context_pct = Some(*used_pct);
            }
            Event::StandIn { active, model } => {
                self.stand_in = *active;
                self.stand_in_model.clone_from(model);
            }
            Event::HalfLeft { half } => {
                let v = &mut self.halves[hi(*half)];
                v.settle(env.ts_ms);
                v.working = false;
                v.left = true;
            }
            Event::TelemetryDegraded { half, reason } => {
                self.halves[hi(*half)].degraded = Some(reason.clone());
            }
            Event::UserPrompt { gist } => {
                self.halves[hi(Half::Opus)].bump(env.ts_ms);
                if self.answered && self.answered_prompt.as_deref() != Some(gist.as_str()) {
                    self.answered = false;
                    self.answered_prompt = None;
                }
                self.last_prompt = Some(gist.clone());
                self.open_disagree = Default::default();
                self.residual_disagreements = 0;
            }
            Event::Disagree { half, topic } => {
                let open = &mut self.open_disagree[hi(*half)];
                if !open.contains(topic) {
                    open.push(topic.clone());
                }
            }
            Event::DisagreeClear { half } => self.open_disagree[hi(*half)].clear(),
            Event::AnswerReady {
                disagreement_count, ..
            } => {
                self.open_disagree = Default::default();
                self.residual_disagreements = *disagreement_count;
                self.answered = true;
                self.answered_prompt = self.last_prompt.clone();
                // The joint answer is final: both halves are done with this turn.
                for half in [Half::Opus, Half::Neon] {
                    // This synthetic Idle must not revive a half that has left.
                    let left = self.halves[hi(half)].left;
                    self.apply(&Envelope {
                        ts_ms: env.ts_ms,
                        event: Event::Idle { half },
                    });
                    self.halves[hi(half)].left = left;
                    // The last status line ("running bigbrain-tui answer",
                    // "checking Opus") describes work that just finished; a
                    // later HalfStatus sets it again.
                    let v = &mut self.halves[hi(half)];
                    v.status.clear();
                    v.status_ms = 0;
                }
            }
        }
    }

    /// Move the clock to `now_ms` (never backwards) and drop expired things.
    pub fn tick(&mut self, now_ms: u64) {
        self.now_ms = self.now_ms.max(now_ms);
        let now = self.now_ms;
        if self
            .spark
            .as_ref()
            .is_some_and(|s| now.saturating_sub(s.start_ms) >= SPARK_MS)
        {
            self.spark = None;
        }
        self.limbs.retain(|l| match l.end_ms {
            Some(e) => now.saturating_sub(e) < LIMB_LINGER_MS,
            None => now.saturating_sub(l.start_ms) < LIMB_MAX_AGE_MS,
        });
    }

    pub fn is_working(&self, half: Half) -> bool {
        self.halves[hi(half)].working
    }

    /// True from `AnswerReady` until the next real prompt. Half activity after
    /// the answer (the relay keeps running tools) does not change it.
    pub fn answered(&self) -> bool {
        self.answered
    }

    /// Start a new turn explicitly (a local send), even with identical text.
    pub fn begin_turn(&mut self) {
        self.answered = false;
        self.answered_prompt = None;
    }

    pub fn any_working(&self) -> bool {
        self.halves.iter().any(|h| h.working)
    }

    /// Number of live disagreements flagged by either half.
    pub fn open_disagreements(&self) -> usize {
        self.open_disagree.iter().map(Vec::len).sum()
    }

    /// Disagreements recorded in the latest delivered answer.
    pub fn residual_disagreements(&self) -> u32 {
        self.residual_disagreements
    }

    pub fn is_degraded(&self, half: Half) -> bool {
        self.halves[hi(half)].degraded.is_some()
    }

    pub fn approval(&self, half: Half) -> Option<&str> {
        self.halves[hi(half)].approval.as_deref()
    }

    pub fn context_pct(&self, half: Half) -> Option<u8> {
        self.halves[hi(half)].context_pct
    }

    pub fn quota(&self, pool: Pool) -> Option<&QuotaView> {
        self.quota[pi(pool)].as_ref()
    }

    pub fn stand_in(&self) -> bool {
        self.stand_in
    }

    pub fn last_prompt(&self) -> Option<&str> {
        self.last_prompt.as_deref()
    }

    /// Fading trace for a half, newest first (at most [`TRACE_LINES`]).
    pub fn trace(&self, half: Half) -> &[String] {
        &self.halves[hi(half)].trace
    }

    /// Number of limbs currently held (running or lingering).
    pub fn limb_count(&self) -> usize {
        self.limbs.len()
    }

    /// Two wing lines for a half: a headline (`"Opus · reading docs"`, no
    /// bullet glyph) and the newest trace line (or a degraded notice).
    pub fn wing_lines(&self, half: Half) -> (String, String) {
        let (a, b, _) = self.wing_note(half);
        (a, b)
    }

    /// True when the second wing line is an honest-state warning (drawn amber).
    pub fn wing_amber(&self, half: Half) -> bool {
        self.wing_note(half).2
    }

    /// Wing lines plus the warning flag. Wording comes from [`crate::honest`].
    fn wing_note(&self, half: Half) -> (String, String, bool) {
        use crate::honest;
        let v = &self.halves[hi(half)];
        let who = name(half);
        let no_pair = v.degraded.as_deref() == Some(honest::NO_PAIR_REASON);
        if no_pair {
            let n = if half == Half::Opus {
                honest::no_pair()
            } else {
                honest::no_pair_neon()
            };
            return (n.label, n.hint, true);
        }
        if v.left {
            let n = honest::left(half);
            return (n.label, n.hint, true);
        }
        let attention = v
            .blocked
            .as_deref()
            .and_then(|r| honest::needs_attention(half, r));
        if let Some(n) = attention {
            return (n.label, n.hint, true);
        }
        let plain =
            v.approval.is_none() && v.blocked.is_none() && v.status.is_empty() && !v.working;
        let stand = half == Half::Neon && self.stand_in;
        let head = if let Some(cmd) = &v.approval {
            format!("{who} · needs approval: {cmd}")
        } else if let Some(r) = &v.blocked {
            format!("{who} · blocked: {r}")
        } else if !v.status.is_empty() {
            format!("{who} · {}", v.status)
        } else if v.working {
            format!("{who} · working")
        } else if stand && plain {
            honest::stand_in().label
        } else {
            format!("{who} · ready")
        };
        let mut amber = false;
        let second = if let Some(reason) = &v.degraded {
            if reason.is_empty() {
                "telemetry limited".to_string()
            } else {
                format!("telemetry limited · {reason}")
            }
        } else if stand {
            honest::stand_in().hint
        } else if let Some((idle, warn)) = self.idle_line(half) {
            amber = warn;
            idle
        } else {
            v.trace.first().cloned().unwrap_or_default()
        };
        (head, second, amber)
    }

    /// Idle quota/context summary for line 2 (`None` unless the half is idle,
    /// no trace line is fresher than [`TRACE_FRESH_MS`], and some value is known).
    /// The flag is true when the quota is out. A stale snapshot shows
    /// `quota ?`, never a number; a missing one shows nothing.
    fn idle_line(&self, half: Half) -> Option<(String, bool)> {
        use crate::honest;
        let v = &self.halves[hi(half)];
        if v.working || self.now_ms.saturating_sub(v.status_ms) < TRACE_FRESH_MS && v.status_ms > 0
        {
            return None;
        }
        let fresh = |p: Pool| {
            self.quota(p)
                .filter(|q| !q.stale)
                .and_then(|q| q.remaining_pct)
        };
        let mut warn = false;
        let mut parts: Vec<String> = Vec::new();
        // Primary pool: shown as "<prefix> N%", out of quota, or "quota ?".
        let mut primary = |pool: Pool, prefix: &str, parts: &mut Vec<String>| {
            let Some(q) = self.quota(pool) else { return };
            match fresh(pool) {
                Some(0) => {
                    let t = q
                        .resets_at
                        .as_deref()
                        .and_then(|r| honest::resets_in(r, self.now_ms));
                    parts.push(honest::quota_out(t.as_deref()));
                    warn = true;
                }
                Some(p) => parts.push(format!("{prefix} {p}%")),
                None => parts.push(honest::QUOTA_UNKNOWN.to_string()),
            }
        };
        match half {
            Half::Opus => {
                if let Some(c) = v.context_pct {
                    parts.push(format!("ctx {c}%"));
                }
                primary(Pool::Claude, "week", &mut parts);
            }
            Half::Neon => {
                primary(Pool::Gemini, "gemini", &mut parts);
                if let Some(q) = fresh(Pool::AgyClaude) {
                    parts.push(format!("agy-claude {q}%"));
                }
            }
        }
        (!parts.is_empty()).then(|| (parts.join(" · "), warn))
    }

    /// Activity (0..1) of a half at the reducer's current clock.
    pub fn activity(&self, half: Half) -> f32 {
        self.halves[hi(half)].activity_at(self.now_ms)
    }

    /// True while something on screen moves with time: a spark, a limb
    /// growing or retracting, or a half's activity still above its baseline.
    pub fn motion_live(&self) -> bool {
        self.spark.is_some()
            || self.limbs.iter().any(|l| {
                l.end_ms.is_some() || self.now_ms.saturating_sub(l.start_ms) < LIMB_GROW_MS
            })
            || self
                .halves
                .iter()
                .any(|v| (v.activity_at(self.now_ms) - activity_baseline(v.working)).abs() > 0.02)
    }

    /// A hash of what the screen shows, coarse enough to stay equal while
    /// nothing visibly changes. Used to redraw on change only.
    pub fn visual_epoch(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for half in [Half::Opus, Half::Neon] {
            self.wing_lines(half).hash(&mut h);
            ((self.activity(half) * 20.0) as u32).hash(&mut h);
        }
        self.stand_in.hash(&mut h);
        if let Some(sp) = &self.spark {
            ((self.now_ms.saturating_sub(sp.start_ms) * 10 / SPARK_MS) + 1).hash(&mut h);
        }
        for l in &self.limbs {
            (
                &l.id,
                l.end_ms.is_some(),
                ((limb_progress(l.start_ms, l.end_ms, self.now_ms) * 10.0) as u32),
                (self.now_ms.saturating_sub(l.start_ms) / 1000),
            )
                .hash(&mut h);
        }
        self.last_prompt.hash(&mut h);
        self.open_disagreements().hash(&mut h);
        self.residual_disagreements.hash(&mut h);
        h.finish()
    }

    /// Build the renderer state from `base` (which supplies mode, time,
    /// wordmark and caps); activity, spark, limbs and stand-in come from here.
    pub fn brain_state(&self, base: &BrainState) -> BrainState {
        let mut s = base.clone();
        s.left_activity = self.activity(Half::Opus);
        s.right_activity = self.activity(Half::Neon);
        s.stand_in = self.stand_in;
        s.spark = self.spark.as_ref().and_then(|sp| {
            let progress = self.now_ms.saturating_sub(sp.start_ms) as f32 / SPARK_MS as f32;
            (progress < 1.0).then(|| Spark {
                dir: match sp.from {
                    Half::Opus => SparkDir::LeftToRight,
                    Half::Neon => SparkDir::RightToLeft,
                },
                progress,
                gist: Some(whisper(&sp.gist, sp.from)).filter(|g| !g.is_empty()),
            })
        });
        s.limbs = self
            .limbs
            .iter()
            .map(|l| {
                let end = l.end_ms.unwrap_or(self.now_ms);
                let elapsed = end.saturating_sub(l.start_ms) as f32 / 1000.0;
                let done = l.end_ms.is_some();
                let progress = limb_progress(l.start_ms, l.end_ms, self.now_ms);
                Limb {
                    pool: l.pool,
                    model: l.model.clone(),
                    job: l.job.clone(),
                    elapsed_secs: elapsed,
                    progress,
                    done,
                    featured: !done,
                }
            })
            .collect();
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{BrainMode, RenderCaps};
    use crate::theme::ColorTier;

    fn env(ts_ms: u64, event: Event) -> Envelope {
        Envelope { ts_ms, event }
    }

    fn base() -> BrainState {
        BrainState {
            mode: BrainMode::Hero,
            t: 0.0,
            left_activity: 0.0,
            right_activity: 0.0,
            spark: None,
            limbs: vec![],
            show_wordmark: true,
            stand_in: false,
            tension: 0.0,
            morph: None,
            wake_pulse: 0.0,
            caps: RenderCaps {
                color: ColorTier::TrueColor,
                ascii_only: false,
            },
        }
    }

    fn start(id: &str) -> Event {
        Event::LimbStart {
            id: id.into(),
            half: Half::Opus,
            pool: Pool::Claude,
            model: "haiku".into(),
            job: "scan".into(),
        }
    }

    #[test]
    fn limb_lifecycle() {
        let mut r = Reducer::new();
        r.apply(&env(1000, start("a")));
        r.tick(3000);
        let s = r.brain_state(&base());
        assert_eq!(s.limbs.len(), 1);
        assert!(!s.limbs[0].done);
        assert!((s.limbs[0].elapsed_secs - 2.0).abs() < 1e-3);
        assert_eq!(s.limbs[0].progress, 1.0); // grown: stays at 1.0 while running

        r.apply(&env(
            4000,
            Event::LimbEnd {
                id: "a".into(),
                ok: true,
            },
        ));
        let s = r.brain_state(&base());
        assert!(s.limbs[0].done);
        assert_eq!(s.limbs[0].progress, 0.0); // retraction starts at the end
        assert!((s.limbs[0].elapsed_secs - 3.0).abs() < 1e-3);

        r.tick(4000 + LIMB_LINGER_MS - 1);
        assert_eq!(r.limb_count(), 1);
        r.tick(4000 + LIMB_LINGER_MS);
        assert_eq!(r.limb_count(), 0);
    }

    #[test]
    fn end_for_unknown_limb_is_ignored() {
        let mut r = Reducer::new();
        r.apply(&env(
            1,
            Event::LimbEnd {
                id: "zz".into(),
                ok: false,
            },
        ));
        assert_eq!(r.limb_count(), 0);
    }

    #[test]
    fn restart_with_same_id_replaces() {
        let mut r = Reducer::new();
        r.apply(&env(1, start("a")));
        r.apply(&env(2, start("a")));
        assert_eq!(r.limb_count(), 1);
    }

    #[test]
    fn stuck_limb_is_dropped_eventually() {
        let mut r = Reducer::new();
        r.apply(&env(0, start("a")));
        r.tick(LIMB_MAX_AGE_MS);
        assert_eq!(r.limb_count(), 0);
    }

    #[test]
    fn every_running_limb_is_featured() {
        let mut r = Reducer::new();
        r.apply(&env(1000, start("a")));
        r.apply(&env(2000, start("b")));
        r.apply(&env(3000, start("c")));
        let f = |r: &Reducer| -> Vec<bool> {
            r.brain_state(&base())
                .limbs
                .iter()
                .map(|l| l.featured)
                .collect()
        };
        assert_eq!(f(&r), [true, true, true]);
        r.apply(&env(
            3500,
            Event::LimbEnd {
                id: "c".into(),
                ok: true,
            },
        ));
        assert_eq!(f(&r), [true, true, false]);
        r.apply(&env(
            3600,
            Event::LimbEnd {
                id: "b".into(),
                ok: true,
            },
        ));
        r.apply(&env(
            3700,
            Event::LimbEnd {
                id: "a".into(),
                ok: true,
            },
        ));
        assert_eq!(f(&r), [false, false, false]);
    }

    #[test]
    fn running_limbs_on_both_halves_featured_done_not() {
        let mut r = Reducer::new();
        r.apply(&env(1000, start("a")));
        r.apply(&env(2000, start("b")));
        r.apply(&env(
            3000,
            Event::LimbStart {
                id: "c".into(),
                half: Half::Neon,
                pool: Pool::Claude,
                model: "flash".into(),
                job: "scan".into(),
            },
        ));
        r.apply(&env(
            3500,
            Event::LimbEnd {
                id: "b".into(),
                ok: true,
            },
        ));
        let feat: Vec<bool> = r
            .brain_state(&base())
            .limbs
            .iter()
            .map(|l| l.featured)
            .collect();
        assert_eq!(feat, [true, false, true]);
    }

    #[test]
    fn spark_progresses_and_expires() {
        let mut r = Reducer::new();
        r.apply(&env(
            1000,
            Event::PartnerMsg {
                from: Half::Neon,
                to: Half::Opus,
                gist: "hi".into(),
            },
        ));
        r.tick(1000 + SPARK_MS / 2);
        let sp = r.brain_state(&base()).spark.unwrap();
        assert_eq!(sp.dir, SparkDir::RightToLeft);
        assert!((sp.progress - 0.5).abs() < 1e-3);
        assert_eq!(sp.gist.as_deref(), Some("hi"));
        r.tick(1000 + SPARK_MS);
        assert!(r.brain_state(&base()).spark.is_none());
    }

    #[test]
    fn opus_to_neon_goes_left_to_right_and_self_message_ignored() {
        let mut r = Reducer::new();
        let m = |from, to| Event::PartnerMsg {
            from,
            to,
            gist: "g".into(),
        };
        r.apply(&env(10, m(Half::Opus, Half::Opus)));
        assert!(r.brain_state(&base()).spark.is_none());
        r.apply(&env(10, m(Half::Opus, Half::Neon)));
        assert_eq!(
            r.brain_state(&base()).spark.unwrap().dir,
            SparkDir::LeftToRight
        );
    }

    #[test]
    fn working_idle_blocked_drive_activity() {
        let mut r = Reducer::new();
        assert!(!r.any_working());
        let idle_level = r.brain_state(&base()).left_activity;
        r.apply(&env(1, Event::Working { half: Half::Opus }));
        let s = r.brain_state(&base());
        assert!(r.is_working(Half::Opus) && !r.is_working(Half::Neon));
        assert!(s.left_activity > idle_level);
        assert!(s.right_activity < 0.4);
        r.apply(&env(
            2,
            Event::Blocked {
                half: Half::Opus,
                reason: "quota".into(),
            },
        ));
        assert!(!r.any_working());
        assert!(r.wing_lines(Half::Opus).0.contains("blocked: quota"));
        r.apply(&env(3, Event::Working { half: Half::Opus }));
        assert!(!r.wing_lines(Half::Opus).0.contains("blocked"));
        r.apply(&env(4, Event::Idle { half: Half::Opus }));
        assert!(!r.any_working());
    }

    #[test]
    fn status_and_trace_fade() {
        let mut r = Reducer::new();
        let st = |l: &str| Event::HalfStatus {
            half: Half::Neon,
            line: l.into(),
        };
        assert_eq!(
            r.wing_lines(Half::Neon),
            ("Neon · ready".into(), String::new())
        );
        for (i, l) in ["one", "two", "three", "four"].iter().enumerate() {
            r.apply(&env(i as u64, st(l)));
        }
        r.apply(&env(9, st("four"))); // repeat does not push a trace line
        assert_eq!(
            r.wing_lines(Half::Neon),
            ("Neon · four".into(), "three".into())
        );
        assert_eq!(r.trace(Half::Neon), ["three", "two"]);
    }

    #[test]
    fn approvals_degraded_context_quota_stand_in_prompt() {
        let mut r = Reducer::new();
        r.apply(&env(
            1,
            Event::ApprovalNeeded {
                half: Half::Opus,
                cmd: "git push".into(),
            },
        ));
        assert_eq!(r.approval(Half::Opus), Some("git push"));
        assert!(r.wing_lines(Half::Opus).0.contains("needs approval"));
        r.apply(&env(2, Event::ApprovalCleared { half: Half::Opus }));
        assert_eq!(r.approval(Half::Opus), None);

        r.apply(&env(
            3,
            Event::TelemetryDegraded {
                half: Half::Neon,
                reason: "fmt".into(),
            },
        ));
        assert!(r.is_degraded(Half::Neon) && !r.is_degraded(Half::Opus));
        assert_eq!(r.wing_lines(Half::Neon).1, "telemetry limited · fmt");

        r.apply(&env(
            4,
            Event::Context {
                half: Half::Opus,
                used_pct: 41,
            },
        ));
        assert_eq!(r.context_pct(Half::Opus), Some(41));

        r.apply(&env(
            5,
            Event::Quota {
                pool: Pool::Gemini,
                remaining_pct: Some(84),
                stale: true,
                resets_at: None,
            },
        ));
        assert_eq!(r.quota(Pool::Gemini).unwrap().remaining_pct, Some(84));
        assert!(r.quota(Pool::Claude).is_none());

        r.apply(&env(
            6,
            Event::StandIn {
                active: true,
                model: Some("m".into()),
            },
        ));
        assert!(r.brain_state(&base()).stand_in);
        r.apply(&env(
            7,
            Event::StandIn {
                active: false,
                model: None,
            },
        ));
        assert!(!r.stand_in());

        r.apply(&env(
            8,
            Event::UserPrompt {
                gist: "do it".into(),
            },
        ));
        assert_eq!(r.last_prompt(), Some("do it"));
    }

    #[test]
    fn base_fields_are_preserved() {
        let mut b = base();
        b.t = 3.0;
        b.show_wordmark = false;
        b.tension = 0.3;
        let s = Reducer::new().brain_state(&b);
        assert_eq!(
            (s.t, s.show_wordmark, s.tension, s.mode),
            (3.0, false, 0.3, BrainMode::Hero)
        );
    }

    #[test]
    fn clock_never_goes_backwards() {
        let mut r = Reducer::new();
        r.apply(&env(5000, Event::Idle { half: Half::Opus }));
        r.tick(10); // ignored: earlier than the clock
        r.apply(&env(4000, start("a")));
        let e = r.brain_state(&base()).limbs[0].elapsed_secs;
        assert!((e - 1.0).abs() < 1e-3, "{e}");
    }

    #[test]
    fn unknown_and_malformed_lines_are_skipped_end_to_end() {
        use crate::telemetry::{SpoolReader, SpoolWriter};
        let d = tempfile::tempdir().unwrap();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        w.append_at(1, &Event::Working { half: Half::Opus })
            .unwrap();
        std::fs::write(
            w.path(),
            [
                std::fs::read_to_string(w.path()).unwrap(),
                "garbage\n{\"ts_ms\":2,\"event\":{\"type\":\"nope\"}}\n".to_string(),
            ]
            .concat(),
        )
        .unwrap();
        let mut rd = SpoolReader::new(w.path().to_path_buf(), false);
        let mut r = Reducer::new();
        for e in rd.poll() {
            r.apply(&e);
        }
        assert!(r.is_working(Half::Opus));
        assert_eq!(rd.skipped(), 2);
    }

    #[test]
    fn attach_from_end_does_not_replay_history() {
        use crate::telemetry::{SpoolReader, SpoolWriter};
        let d = tempfile::tempdir().unwrap();
        let mut w = SpoolWriter::open_in(d.path(), "s").unwrap();
        w.append_at(1, &start("old")).unwrap();
        w.append_at(
            2,
            &Event::PartnerMsg {
                from: Half::Opus,
                to: Half::Neon,
                gist: "old".into(),
            },
        )
        .unwrap();
        let mut rd = SpoolReader::new(w.path().to_path_buf(), true);
        let mut r = Reducer::new();
        for e in rd.poll() {
            r.apply(&e);
        }
        assert_eq!(r.limb_count(), 0);
        assert!(r.brain_state(&base()).spark.is_none());
        w.append_at(3, &start("new")).unwrap();
        for e in rd.poll() {
            r.apply(&e);
        }
        assert_eq!(r.limb_count(), 1);
    }

    fn limb_at(r: &mut Reducer, now: u64) -> Limb {
        r.tick(now);
        r.brain_state(&base()).limbs[0].clone()
    }

    #[test]
    fn limb_grows_over_600ms_then_holds() {
        let mut r = Reducer::new();
        r.apply(&env(1000, start("a")));
        assert_eq!(limb_at(&mut r, 1000).progress, 0.0);
        let mid = limb_at(&mut r, 1300).progress;
        assert!(
            mid > 0.5 && mid < 1.0,
            "ease-out is past linear at the midpoint: {mid}"
        );
        assert_eq!(limb_at(&mut r, 1000 + LIMB_GROW_MS).progress, 1.0);
        let l = limb_at(&mut r, 60_000);
        assert_eq!((l.progress, l.done), (1.0, false));
    }

    #[test]
    fn limb_retracts_over_linger_then_is_removed() {
        let mut r = Reducer::new();
        r.apply(&env(1000, start("a")));
        r.apply(&env(
            5000,
            Event::LimbEnd {
                id: "a".into(),
                ok: true,
            },
        ));
        let l = limb_at(&mut r, 5000 + LIMB_LINGER_MS / 2);
        assert!(l.done);
        assert!((l.progress - 0.5).abs() < 1e-3);
        r.tick(5000 + LIMB_LINGER_MS);
        assert_eq!(r.limb_count(), 0);
        assert_eq!(limb_progress(0, Some(100), 100 + 10 * LIMB_LINGER_MS), 1.0);
    }

    #[test]
    fn activity_decays_toward_baseline_with_3s_half_life() {
        assert!((decay_activity(1.0, 0.35, 3000) - 0.675).abs() < 1e-4);
        assert!((decay_activity(0.05, 0.05, 99_999) - 0.05).abs() < 1e-6);
        assert!(decay_activity(1.0, 0.05, 60_000) < 0.051);

        let mut r = Reducer::new();
        assert!((r.activity(Half::Opus) - ACTIVITY_IDLE).abs() < 1e-6);
        r.apply(&env(1000, Event::Working { half: Half::Opus }));
        // Working baseline is 0.35, approached with the half-life.
        r.tick(1000 + 3000);
        let a = r.activity(Half::Opus);
        assert!((a - (0.35 + (0.05 - 0.35) * 0.5)).abs() < 1e-4, "{a}");
        r.tick(1000 + 60_000);
        assert!((r.activity(Half::Opus) - 0.35).abs() < 1e-3);
    }

    #[test]
    fn events_bump_activity_by_a_quarter_capped_at_one() {
        let mut r = Reducer::new();
        let ts = 10_000;
        r.apply(&env(ts, Event::Working { half: Half::Opus }));
        r.tick(ts + 120_000);
        r.apply(&env(
            ts + 120_000,
            Event::HalfStatus {
                half: Half::Opus,
                line: "x".into(),
            },
        ));
        assert!((r.activity(Half::Opus) - 0.60).abs() < 1e-3);
        assert!(r.activity(Half::Neon) < 0.06);
        for i in 0..10 {
            r.apply(&env(
                ts + 120_000,
                Event::HalfStatus {
                    half: Half::Opus,
                    line: format!("l{i}"),
                },
            ));
        }
        assert_eq!(r.activity(Half::Opus), 1.0);
        // Partner messages lift both halves; prompts lift Opus only.
        let mut r = Reducer::new();
        r.apply(&env(
            1,
            Event::PartnerMsg {
                from: Half::Opus,
                to: Half::Neon,
                gist: "g".into(),
            },
        ));
        assert!(r.activity(Half::Opus) > 0.28 && r.activity(Half::Neon) > 0.28);
        let mut r = Reducer::new();
        r.apply(&env(1, Event::UserPrompt { gist: "p".into() }));
        assert!(r.activity(Half::Opus) > 0.28 && r.activity(Half::Neon) < 0.06);
        // Reaches the renderer.
        assert_eq!(r.brain_state(&base()).left_activity, r.activity(Half::Opus));
    }

    #[test]
    fn motion_is_live_only_while_things_move() {
        let mut r = Reducer::new();
        assert!(!r.motion_live());
        r.apply(&env(1000, Event::Working { half: Half::Neon }));
        r.tick(1000 + 90_000);
        assert!(!r.motion_live(), "settled at the working baseline");
        r.apply(&env(
            100_000,
            Event::PartnerMsg {
                from: Half::Neon,
                to: Half::Opus,
                gist: "hi".into(),
            },
        ));
        assert!(r.motion_live());
        r.tick(100_000 + SPARK_MS + 60_000);
        assert!(!r.motion_live());
    }

    #[test]
    fn whisper_humanises_real_example() {
        let raw = "SPARK TEST 2 (tap on): this should spark Opus→Neon. Reply to me…";
        assert_eq!(whisper(raw, Half::Opus), "this should spark Opus→Neon");
    }

    #[test]
    fn whisper_cases() {
        let w = |s: &str| whisper(s, Half::Opus);
        assert_eq!(
            w("<hc from=\"t5g\">check the tests</hc>"),
            "check the tests"
        );
        assert_eq!(w("<task><b>do it</b> now</task>"), "do it now");
        assert_eq!(
            w("Please ask t5g to run it; thanks"),
            "Please ask Neon to run it"
        );
        assert_eq!(w("t5g and t5f agree"), "Neon and Opus agree");
        assert_eq!(w("NOTE: keep going"), "keep going");
        assert_eq!(w("Result: all good"), "Result"); // normal-case label is a clause
        assert_eq!(w("first line\nsecond line"), "first line");
        assert_eq!(w("a   b \t c"), "a b c");
        assert_eq!(w("edit main.rs now"), "edit main.rs now");
        assert_eq!(w("wait — what"), "wait");
        assert_eq!(w(""), "");
        assert_eq!(w("<hc from=x></hc>"), "");
        let long = w("this is a very long message that must be cut down to size");
        assert!(
            long.chars().count() <= WHISPER_LEN && long.ends_with('…'),
            "{long}"
        );
        // Reaches the renderer via Spark.gist.
        let mut r = Reducer::new();
        r.apply(&env(
            1,
            Event::PartnerMsg {
                from: Half::Opus,
                to: Half::Neon,
                gist: "<hc from=\"t1a\">SPARK TEST 2 (tap on): hello there. More</hc>".into(),
            },
        ));
        let g = r.brain_state(&base()).spark.unwrap().gist;
        assert_eq!(g.as_deref(), Some("hello there"));
    }

    #[test]
    fn stand_in_wing_and_brain_flag() {
        let mut r = Reducer::new();
        r.apply(&env(
            1,
            Event::StandIn {
                active: true,
                model: None,
            },
        ));
        assert_eq!(r.wing_lines(Half::Neon).0, "Neon · stand-in (Sonnet)");
        assert_eq!(
            r.wing_lines(Half::Neon).1,
            "Gemini quota out, back when it resets"
        );
        assert_eq!(r.wing_lines(Half::Opus).0, "Opus · ready");
        assert!(r.brain_state(&base()).stand_in);
        r.apply(&env(
            2,
            Event::StandIn {
                active: false,
                model: None,
            },
        ));
        assert_eq!(r.wing_lines(Half::Neon).0, "Neon · ready");
    }

    #[test]
    fn idle_wing_shows_fresh_quota_and_omits_stale() {
        let q = |pool, pct, stale| Event::Quota {
            pool,
            remaining_pct: pct,
            stale,
            resets_at: None,
        };
        let mut r = Reducer::new();
        r.apply(&env(
            1000,
            Event::Context {
                half: Half::Opus,
                used_pct: 26,
            },
        ));
        r.apply(&env(1000, q(Pool::Claude, Some(45), false)));
        r.apply(&env(1000, q(Pool::Gemini, Some(84), false)));
        r.apply(&env(1000, q(Pool::AgyClaude, Some(0), false)));
        assert_eq!(r.wing_lines(Half::Opus).1, "ctx 26% · week 45%");
        assert_eq!(r.wing_lines(Half::Neon).1, "gemini 84% · agy-claude 0%");
        // Stale values never show a number: the primary pool says "quota ?".
        r.apply(&env(1000, q(Pool::Claude, None, true)));
        r.apply(&env(1000, q(Pool::AgyClaude, Some(10), true)));
        assert_eq!(r.wing_lines(Half::Opus).1, "ctx 26% · quota ?");
        assert_eq!(r.wing_lines(Half::Neon).1, "gemini 84%");
        r.apply(&env(1000, q(Pool::Gemini, None, true)));
        assert_eq!(r.wing_lines(Half::Neon).1, "quota ?");
        assert!(!r.wing_amber(Half::Neon));
    }

    #[test]
    fn fresh_trace_beats_idle_quota_for_ten_seconds() {
        let mut r = Reducer::new();
        let st = |l: &str| Event::HalfStatus {
            half: Half::Opus,
            line: l.into(),
        };
        r.apply(&env(
            1000,
            Event::Context {
                half: Half::Opus,
                used_pct: 5,
            },
        ));
        r.apply(&env(1000, st("one")));
        r.apply(&env(2000, st("two")));
        r.tick(2000 + 5000);
        assert_eq!(r.wing_lines(Half::Opus).1, "one");
        r.tick(2000 + TRACE_FRESH_MS);
        assert_eq!(r.wing_lines(Half::Opus).1, "ctx 5%");
        // A working half never shows the idle summary.
        r.apply(&env(20_000, Event::Working { half: Half::Opus }));
        assert_eq!(r.wing_lines(Half::Opus).1, "one");
    }

    #[test]
    fn epoch_is_stable_when_nothing_changes() {
        let mut r = Reducer::new();
        r.apply(&env(1000, Event::Working { half: Half::Opus }));
        r.tick(100_000);
        let e = r.visual_epoch();
        r.tick(100_500);
        assert_eq!(e, r.visual_epoch());
        r.apply(&env(100_600, start("a")));
        assert_ne!(e, r.visual_epoch());
    }

    #[test]
    fn disagreement_sets_and_answer_residual() {
        let mut r = Reducer::new();
        let d = |half: Half, t: &str| Event::Disagree {
            half,
            topic: t.into(),
        };
        r.apply(&env(1, d(Half::Opus, "a")));
        r.apply(&env(2, d(Half::Opus, "a")));
        r.apply(&env(3, d(Half::Neon, "b")));
        assert_eq!(r.open_disagreements(), 2);
        r.apply(&env(4, Event::DisagreeClear { half: Half::Opus }));
        assert_eq!(r.open_disagreements(), 1);
        r.apply(&env(
            5,
            Event::AnswerReady {
                id: "a1".into(),
                gist: "g".into(),
                disagreement_count: 3,
                top_topic: None,
            },
        ));
        assert_eq!(r.open_disagreements(), 0);
        assert_eq!(r.residual_disagreements(), 3);
        r.apply(&env(
            6,
            Event::UserPrompt {
                gist: "next".into(),
            },
        ));
        assert_eq!(r.residual_disagreements(), 0);
    }

    #[test]
    fn answer_settles_both_halves_status_lines() {
        let mut r = Reducer::new();
        for (t, half, line) in [
            (1, Half::Opus, "running bigbrain-tui answer"),
            (2, Half::Neon, "checking Opus"),
        ] {
            r.apply(&env(t, Event::Working { half }));
            r.apply(&env(
                t,
                Event::HalfStatus {
                    half,
                    line: line.into(),
                },
            ));
        }
        assert!(r.wing_lines(Half::Opus).0.contains("running"));
        r.apply(&env(
            5,
            Event::AnswerReady {
                id: "a1".into(),
                gist: "g".into(),
                disagreement_count: 0,
                top_topic: None,
            },
        ));
        assert!(r.wing_lines(Half::Opus).0.ends_with("ready"));
        assert!(r.wing_lines(Half::Neon).0.ends_with("ready"));
        r.apply(&env(
            6,
            Event::HalfStatus {
                half: Half::Opus,
                line: "Bash: ls".into(),
            },
        ));
        assert!(r.wing_lines(Half::Opus).0.contains("Bash: ls"));
    }

    #[test]
    fn answer_sticks_through_half_activity_until_new_prompt() {
        let mut r = Reducer::new();
        r.apply(&env(1, Event::UserPrompt { gist: "q".into() }));
        r.apply(&env(
            2,
            Event::AnswerReady {
                id: "a1".into(),
                gist: "g".into(),
                disagreement_count: 0,
                top_topic: None,
            },
        ));
        assert!(r.answered());
        r.apply(&env(3, Event::Working { half: Half::Opus }));
        r.apply(&env(
            4,
            Event::HalfStatus {
                half: Half::Opus,
                line: "Bash: ls".into(),
            },
        ));
        assert!(r.answered());
        // Replay of the answered prompt is not a new turn.
        r.apply(&env(5, Event::UserPrompt { gist: "q".into() }));
        assert!(r.answered());
        r.apply(&env(
            6,
            Event::UserPrompt {
                gist: "next".into(),
            },
        ));
        assert!(!r.answered());
    }

    #[test]
    fn honest_no_pair() {
        let mut r = Reducer::new();
        for half in [Half::Opus, Half::Neon] {
            r.apply(&env(
                1,
                Event::TelemetryDegraded {
                    half,
                    reason: "no pair".into(),
                },
            ));
        }
        assert_eq!(
            r.wing_lines(Half::Opus),
            (
                "No Big Brain pair running".to_string(),
                "run bigbrain tui to start one".to_string()
            )
        );
        assert_eq!(r.wing_lines(Half::Neon).0, "Neon · not running");
        assert!(r.wing_amber(Half::Opus));
    }

    #[test]
    fn honest_half_left_keeps_other_half_working() {
        let mut r = Reducer::new();
        r.apply(&env(1, Event::Working { half: Half::Opus }));
        r.apply(&env(2, Event::HalfLeft { half: Half::Neon }));
        assert_eq!(
            r.wing_lines(Half::Neon),
            (
                "Neon left".to_string(),
                "Opus is still running · Q Q to stop, then bigbrain tui".to_string()
            )
        );
        assert_eq!(r.wing_lines(Half::Opus).0, "Opus · working");
        r.apply(&env(3, Event::HalfLeft { half: Half::Opus }));
        assert_eq!(r.wing_lines(Half::Opus).0, "Opus left");
    }

    #[test]
    fn left_clears_when_the_half_is_heard_from_again() {
        let mut r = Reducer::new();
        r.apply(&env(1, Event::HalfLeft { half: Half::Neon }));
        r.apply(&env(2, Event::HalfLeft { half: Half::Opus }));
        // The joint answer's synthetic Idle must not revive a half that left.
        r.apply(&env(
            3,
            Event::AnswerReady {
                id: "a".into(),
                gist: "g".into(),
                disagreement_count: 0,
                top_topic: None,
            },
        ));
        assert_eq!(r.wing_lines(Half::Neon).0, "Neon left");
        r.apply(&env(4, Event::Working { half: Half::Neon }));
        assert_ne!(r.wing_lines(Half::Neon).0, "Neon left");
        assert_eq!(r.wing_lines(Half::Opus).0, "Opus left");
        r.apply(&env(5, Event::Idle { half: Half::Opus }));
        assert_ne!(r.wing_lines(Half::Opus).0, "Opus left");
    }

    #[test]
    fn honest_auth_and_trust_blocked() {
        let blocked = |reason: &str| Event::Blocked {
            half: Half::Neon,
            reason: reason.into(),
        };
        let mut r = Reducer::new();
        r.apply(&env(1, blocked("auth")));
        assert_eq!(
            r.wing_lines(Half::Neon),
            (
                "Neon needs sign-in".to_string(),
                "^p peek to answer in her pane".to_string()
            )
        );
        assert!(r.wing_amber(Half::Neon));
        r.apply(&env(2, blocked("trust")));
        assert_eq!(r.wing_lines(Half::Neon).0, "Neon asks to trust this folder");
        r.apply(&env(3, blocked("quota")));
        assert_eq!(r.wing_lines(Half::Neon).0, "Neon · blocked: quota");
    }

    #[test]
    fn honest_quota_out_with_reset_time_is_amber() {
        let mut r = Reducer::new();
        r.apply(&env(
            1_000,
            Event::Quota {
                pool: Pool::Claude,
                remaining_pct: Some(0),
                stale: false,
                resets_at: Some("1970-01-01T02:00:01Z".into()),
            },
        ));
        r.tick(1_000);
        assert_eq!(r.wing_lines(Half::Opus).1, "out of quota · resets in 2h 0m");
        assert!(r.wing_amber(Half::Opus));
        assert!(!r.wing_amber(Half::Neon));
    }

    #[test]
    fn honest_missing_quota_shows_nothing() {
        let r = Reducer::new();
        assert_eq!(r.wing_lines(Half::Opus).1, "");
        assert_eq!(r.wing_lines(Half::Neon).1, "");
    }
}
