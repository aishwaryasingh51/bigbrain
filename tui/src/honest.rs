//! Honest states: every degraded situation gets one plain label and one
//! next-step hint. All the user-facing wording for these states lives here
//! (state -> label, hint), so a visual pass only edits this file.
//!
//! Detection happens elsewhere (Herdr parser, usage files, reducer); this
//! module only maps a detected state to text.

use crate::telemetry::Half;

/// A label (wing line 1) and a next-step hint (wing line 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub label: String,
    pub hint: String,
}

fn note(label: impl Into<String>, hint: impl Into<String>) -> Note {
    Note {
        label: label.into(),
        hint: hint.into(),
    }
}

fn who(half: Half) -> &'static str {
    match half {
        Half::Opus => "Opus",
        Half::Neon => "Neon",
    }
}

/// The degraded reason the Herdr follower sends when no live pair exists.
pub const NO_PAIR_REASON: &str = "no pair";

/// No live Opus + Neon pair found.
pub fn no_pair() -> Note {
    note("No Big Brain pair running", "run bigbrain tui to start one")
}

/// Neon's wing while there is no pair (the full message sits on Opus's wing).
pub fn no_pair_neon() -> Note {
    note("Neon · not running", "")
}

/// A half's Herdr terminal ended while attached.
pub fn left(half: Half) -> Note {
    let other = match half {
        Half::Opus => "Neon",
        Half::Neon => "Opus",
    };
    note(
        format!("{} left", who(half)),
        format!("{other} is still running · Q Q to stop, then bigbrain tui"),
    )
}

/// Neon is covered by the Claude fallback (label `neon.fallback` set).
pub fn stand_in() -> Note {
    note(
        "Neon · stand-in (Sonnet)",
        "Gemini quota out, back when it resets",
    )
}

/// The half is blocked on sign-in or the folder-trust question. `reason` is
/// the Herdr blocked reason (kind, else message), e.g. `auth`.
pub fn needs_attention(half: Half, reason: &str) -> Option<Note> {
    let r = reason.to_ascii_lowercase();
    let what = if r.contains("trust") {
        "asks to trust this folder"
    } else if r.contains("auth") || r.contains("sign") || r.contains("login") {
        "needs sign-in"
    } else {
        return None;
    };
    let pane = match half {
        Half::Neon => "her",
        Half::Opus => "his",
    };
    Some(note(
        format!("{} {what}", who(half)),
        format!("^p peek to answer in {pane} pane"),
    ))
}

/// Quota is gone. `resets_in` comes from [`resets_in`].
pub fn quota_out(resets_in: Option<&str>) -> String {
    match resets_in {
        Some(t) => format!("out of quota · resets {t}"),
        None => "out of quota".to_string(),
    }
}

/// The usage file is too old to trust (never shown as 0).
pub const QUOTA_UNKNOWN: &str = "quota ?";

/// Visual tone for a half's wing, derived from its honest-state wording and flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WingTone {
    Healthy,
    Offline,
    Attention,
    StandIn,
    QuotaOut,
    QuotaUnknown,
}

/// Classify a wing's visual tone from its line-1 `label`, line-2 `hint`, and flags.
pub fn wing_tone(label: &str, hint: &str, stand_in: bool, amber: bool) -> WingTone {
    if label == no_pair().label || label == no_pair_neon().label || label.ends_with(" left") {
        WingTone::Offline
    } else if label.ends_with("needs sign-in") || label.ends_with("asks to trust this folder") {
        WingTone::Attention
    } else if stand_in || label.contains("stand-in") {
        WingTone::StandIn
    } else if amber && hint.contains("out of quota") {
        WingTone::QuotaOut
    } else if hint.contains(QUOTA_UNKNOWN) {
        WingTone::QuotaUnknown
    } else {
        WingTone::Healthy
    }
}

/// True when both halves reflect the no-live-pair state.
pub fn is_no_pair(opus_label: &str, neon_label: &str) -> bool {
    opus_label == no_pair().label && neon_label == no_pair_neon().label
}

/// "in 2h 10m" style text until `resets_at` (ISO-8601 UTC); `None` if it is
/// unparseable or already past.
pub fn resets_in(resets_at: &str, now_ms: u64) -> Option<String> {
    let at = crate::telemetry::claude::parse_iso_ms(resets_at)?;
    let mins = at.checked_sub(now_ms)? / 60_000;
    Some(match (mins / 1440, (mins / 60) % 24, mins % 60) {
        (0, 0, m) => format!("in {}m", m.max(1)),
        (0, h, m) => format!("in {h}h {m}m"),
        (d, h, _) => format!("in {d}d {h}h"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_pair_text() {
        let n = no_pair();
        assert_eq!(n.label, "No Big Brain pair running");
        assert_eq!(n.hint, "run bigbrain tui to start one");
    }

    #[test]
    fn left_text_names_the_half() {
        assert_eq!(left(Half::Neon).label, "Neon left");
        assert_eq!(left(Half::Opus).label, "Opus left");
        assert_eq!(
            left(Half::Opus).hint,
            "Neon is still running · Q Q to stop, then bigbrain tui"
        );
        assert_eq!(
            left(Half::Neon).hint,
            "Opus is still running · Q Q to stop, then bigbrain tui"
        );
    }

    #[test]
    fn stand_in_text() {
        let n = stand_in();
        assert_eq!(n.label, "Neon · stand-in (Sonnet)");
        assert_eq!(n.hint, "Gemini quota out, back when it resets");
    }

    #[test]
    fn auth_and_trust_map_and_others_do_not() {
        let a = needs_attention(Half::Neon, "auth").unwrap();
        assert_eq!(a.label, "Neon needs sign-in");
        assert_eq!(a.hint, "^p peek to answer in her pane");
        let t = needs_attention(Half::Neon, "trust").unwrap();
        assert_eq!(t.label, "Neon asks to trust this folder");
        assert!(needs_attention(Half::Neon, "permission").is_none());
        assert!(needs_attention(Half::Neon, "quota").is_none());
    }

    #[test]
    fn quota_wording() {
        assert_eq!(
            quota_out(Some("in 2h 10m")),
            "out of quota · resets in 2h 10m"
        );
        assert_eq!(quota_out(None), "out of quota");
        assert_eq!(QUOTA_UNKNOWN, "quota ?");
    }

    #[test]
    fn resets_in_formats_and_rejects_past() {
        let now = crate::telemetry::claude::parse_iso_ms("2026-12-10T10:00:00Z").unwrap();
        assert_eq!(
            resets_in("2026-12-10T12:10:00Z", now).as_deref(),
            Some("in 2h 10m")
        );
        assert_eq!(
            resets_in("2026-12-10T10:00:30Z", now).as_deref(),
            Some("in 1m")
        );
        assert_eq!(
            resets_in("2026-12-12T13:00:00Z", now).as_deref(),
            Some("in 2d 3h")
        );
        assert!(resets_in("2026-12-10T09:00:00Z", now).is_none());
        assert!(resets_in("soon", now).is_none());
    }

    #[test]
    fn wing_tone_classifies_every_state() {
        let np = no_pair();
        assert_eq!(
            wing_tone(&np.label, &np.hint, false, true),
            WingTone::Offline
        );
        let npn = no_pair_neon();
        assert_eq!(
            wing_tone(&npn.label, &npn.hint, false, false),
            WingTone::Offline
        );
        let lo = left(Half::Opus);
        assert_eq!(
            wing_tone(&lo.label, &lo.hint, false, true),
            WingTone::Offline
        );
        let ln = left(Half::Neon);
        assert_eq!(
            wing_tone(&ln.label, &ln.hint, false, true),
            WingTone::Offline
        );

        let auth = needs_attention(Half::Opus, "auth").unwrap();
        assert_eq!(
            wing_tone(&auth.label, &auth.hint, false, false),
            WingTone::Attention
        );
        let trust = needs_attention(Half::Neon, "trust").unwrap();
        assert_eq!(
            wing_tone(&trust.label, &trust.hint, false, false),
            WingTone::Attention
        );

        let si = stand_in();
        assert_eq!(
            wing_tone(&si.label, &si.hint, false, false),
            WingTone::StandIn
        );
        assert_eq!(
            wing_tone("Neon · ready", "gemini-4", true, false),
            WingTone::StandIn
        );

        let qo = quota_out(Some("in 1h"));
        assert_eq!(
            wing_tone("Opus · ready", &qo, false, true),
            WingTone::QuotaOut
        );
        assert_eq!(
            wing_tone("Opus · ready", &qo, false, false),
            WingTone::Healthy
        );

        assert_eq!(
            wing_tone("Neon · ready", QUOTA_UNKNOWN, false, false),
            WingTone::QuotaUnknown
        );

        assert_eq!(
            wing_tone("Opus · ready", "opus-5.5 · 22% sess", false, false),
            WingTone::Healthy
        );
    }

    #[test]
    fn is_no_pair_checks_both_halves() {
        let o = no_pair();
        let n = no_pair_neon();
        assert!(is_no_pair(&o.label, &n.label));
        assert!(!is_no_pair(&o.label, "Neon · ready"));
        assert!(!is_no_pair("Opus · ready", &n.label));
        assert!(!is_no_pair("Opus · ready", "Neon · ready"));
    }
}
