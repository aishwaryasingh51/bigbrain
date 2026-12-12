//! Optional sound cues, synthesised in code (no asset files).
//!
//! Off by default (`--sound` or `BIGBRAIN_SOUND=1`), always silent with
//! `--static` or reduced motion, silent when there is no audio device. The UI
//! side only ever does a non-blocking `try_send`; one worker thread owns the
//! audio output, opened lazily on the first cue.

use crate::telemetry::{Envelope, Event, Half};
use std::f32::consts::TAU;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: u32 = 44_100;
/// Gentle master gain applied to every cue.
pub const MASTER_GAIN: f32 = 0.85;
/// Events older than this (against the wall clock) are replay, not news.
pub const STALE_MS: u64 = 5_000;
/// Fade before the hard end of a tone, in seconds.
const END_FADE: f32 = 0.008;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    AnswerReady,
    ApprovalNeeded,
    /// A partner message crossing the brain; `opus_to_neon` sets the glide direction.
    PartnerSpark {
        opus_to_neon: bool,
    },
}

impl Cue {
    /// Minimum gap between two plays of the same cue, in milliseconds.
    pub fn cooldown_ms(self) -> u64 {
        match self {
            Cue::ApprovalNeeded => 800,
            Cue::PartnerSpark { .. } | Cue::AnswerReady => 1500,
        }
    }

    fn slot(self) -> usize {
        match self {
            Cue::AnswerReady => 0,
            Cue::ApprovalNeeded => 1,
            Cue::PartnerSpark { .. } => 2,
        }
    }
}

/// One shaped sine-plus-second-harmonic tone.
struct Tone {
    start: f32,
    f: f32,
    h2: f32,
    attack: f32,
    tau: f32,
    dur: f32,
    peak: f32,
}

const ANSWER: [Tone; 2] = [
    Tone {
        start: 0.0,
        f: 587.33,
        h2: 0.14,
        attack: 0.010,
        tau: 0.160,
        dur: 0.380,
        peak: 0.15,
    },
    Tone {
        start: 0.090,
        f: 880.0,
        h2: 0.10,
        attack: 0.012,
        tau: 0.220,
        dur: 0.480,
        peak: 0.13,
    },
];

const APPROVAL: [Tone; 2] = [
    Tone {
        start: 0.0,
        f: 659.25,
        h2: 0.18,
        attack: 0.006,
        tau: 0.055,
        dur: 0.110,
        peak: 0.17,
    },
    Tone {
        start: 0.115,
        f: 783.99,
        h2: 0.15,
        attack: 0.006,
        tau: 0.095,
        dur: 0.210,
        peak: 0.17,
    },
];

const SPARK_DUR: f32 = 0.065;
const SPARK_PEAK: f32 = 0.045;
const SPARK_LO: f32 = 1318.5;
const SPARK_HI: f32 = 1396.9;

/// Click-free envelope at `t` seconds into a tone: cosine attack, exponential
/// decay, linear fade into a hard end at `dur`.
fn envelope(t: f32, attack: f32, tau: f32, dur: f32) -> f32 {
    if !(0.0..dur).contains(&t) {
        return 0.0;
    }
    let a = if t < attack {
        0.5 * (1.0 - (std::f32::consts::PI * t / attack).cos())
    } else {
        1.0
    };
    let fade = ((dur - t) / END_FADE).min(1.0);
    a * (-t / tau).exp() * fade
}

/// Scale `buf` so its largest magnitude is `peak`.
fn normalise(buf: &mut [f32], peak: f32) {
    let m = buf.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if m > 0.0 {
        let k = peak / m;
        buf.iter_mut().for_each(|s| *s *= k);
    }
}

fn mix_tones(tones: &[Tone]) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let total = tones.iter().map(|t| t.start + t.dur).fold(0.0, f32::max);
    let mut out = vec![0.0f32; (total * sr).round() as usize];
    for tone in tones {
        let first = (tone.start * sr).round() as usize;
        let len = (tone.dur * sr).round() as usize;
        let mut buf: Vec<f32> = (0..len)
            .map(|n| {
                let t = n as f32 / sr;
                let ph = TAU * tone.f * t;
                (ph.sin() + tone.h2 * (2.0 * ph).sin())
                    * envelope(t, tone.attack, tone.tau, tone.dur)
            })
            .collect();
        // The end fade lands exactly on zero at the last sample.
        if let Some(last) = buf.last_mut() {
            *last = 0.0;
        }
        normalise(&mut buf, tone.peak);
        for (n, s) in buf.iter().enumerate() {
            if let Some(o) = out.get_mut(first + n) {
                *o += s;
            }
        }
    }
    out.iter_mut().for_each(|s| *s *= MASTER_GAIN);
    out
}

fn spark(opus_to_neon: bool) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let (f0, f1) = if opus_to_neon {
        (SPARK_LO, SPARK_HI)
    } else {
        (SPARK_HI, SPARK_LO)
    };
    let len = (SPARK_DUR * sr).round() as usize;
    let mut phase = 0.0f32;
    let mut buf: Vec<f32> = (0..len)
        .map(|n| {
            let t = n as f32 / sr;
            let f = f0 + (f1 - f0) * t / SPARK_DUR;
            // Integrate frequency so the glide has no phase jumps.
            let s = phase.sin() * envelope(t, 0.005, 0.028, SPARK_DUR);
            phase += TAU * f / sr;
            s
        })
        .collect();
    if let Some(last) = buf.last_mut() {
        *last = 0.0;
    }
    normalise(&mut buf, SPARK_PEAK);
    buf.iter_mut().for_each(|s| *s *= MASTER_GAIN);
    buf
}

/// Pure synthesis: 44.1 kHz mono f32 samples for a cue.
pub fn synth(cue: Cue) -> Vec<f32> {
    match cue {
        Cue::AnswerReady => mix_tones(&ANSWER),
        Cue::ApprovalNeeded => mix_tones(&APPROVAL),
        Cue::PartnerSpark { opus_to_neon } => spark(opus_to_neon),
    }
}

/// Is sound on? Needs the flag or `BIGBRAIN_SOUND=1`, and never with
/// `--static` or reduced motion.
pub fn enabled(flag: bool, env: Option<&str>, static_mode: bool, reduce_motion: bool) -> bool {
    (flag || env == Some("1")) && !static_mode && !reduce_motion
}

/// Per-cue cooldowns against an injected clock (milliseconds).
#[derive(Clone, Debug, Default)]
pub struct Cooldowns {
    last: [Option<u64>; 3],
}

impl Cooldowns {
    /// True (and records the play) when `cue` may sound at `now_ms`.
    pub fn allow(&mut self, cue: Cue, now_ms: u64) -> bool {
        let slot = &mut self.last[cue.slot()];
        if slot.is_some_and(|t| now_ms.saturating_sub(t) < cue.cooldown_ms()) {
            return false;
        }
        *slot = Some(now_ms);
        true
    }
}

/// Turns live telemetry into cues. Replayed old events stay quiet (the same
/// "older than [`STALE_MS`] against the wall clock" rule as everything else),
/// and an approval cues once per `(half, seq)`.
#[derive(Clone, Debug, Default)]
pub struct CueTracker {
    seen: Vec<(Half, u64)>,
    out: Vec<Cue>,
}

impl CueTracker {
    /// Look at one event just applied. `head` is the approval the bar now
    /// shows, if any; `now_wall_ms` is the wall clock.
    pub fn observe(&mut self, env: &Envelope, head: Option<(Half, u64)>, now_wall_ms: u64) {
        let live = now_wall_ms.saturating_sub(env.ts_ms) <= STALE_MS;
        if let Some(key) = head
            && !self.seen.contains(&key)
        {
            // Remember it even when replayed, so it never cues later.
            if self.seen.len() >= 64 {
                self.seen.remove(0);
            }
            self.seen.push(key);
            if live {
                self.out.push(Cue::ApprovalNeeded);
            }
        }
        if !live {
            return;
        }
        match &env.event {
            Event::AnswerReady { .. } => self.out.push(Cue::AnswerReady),
            Event::PartnerMsg { from, to, .. } if from != to => {
                self.out.push(Cue::PartnerSpark {
                    opus_to_neon: *from == Half::Opus,
                });
            }
            _ => {}
        }
    }

    /// Cues gathered since the last call.
    pub fn take(&mut self) -> Vec<Cue> {
        std::mem::take(&mut self.out)
    }
}

type Sink = rodio::MixerDeviceSink;

fn open_sink() -> Result<Sink, String> {
    // Not `open_default_sink`: its fallback path prints to stderr, which would
    // scribble over the TUI. Errors from the stream are swallowed too.
    let mut sink = rodio::DeviceSinkBuilder::from_default_device()
        .map_err(|e| e.to_string())?
        .with_error_callback(|_| {})
        .open_stream()
        .map_err(|e| e.to_string())?;
    sink.log_on_drop(false);
    Ok(sink)
}

fn add(sink: &Sink, cue: Cue) {
    let (Some(ch), Some(sr)) = (
        std::num::NonZero::new(1u16),
        std::num::NonZero::new(SAMPLE_RATE),
    ) else {
        return;
    };
    sink.mixer()
        .add(rodio::buffer::SamplesBuffer::new(ch, sr, synth(cue)));
}

/// Length of a cue.
pub fn duration(cue: Cue) -> Duration {
    Duration::from_secs_f64(synth(cue).len() as f64 / f64::from(SAMPLE_RATE))
}

/// Play one cue and wait for it to finish (for `sound-test`).
pub fn play_blocking(cue: Cue) -> Result<(), String> {
    let sink = open_sink()?;
    add(&sink, cue);
    std::thread::sleep(duration(cue) + Duration::from_millis(150));
    Ok(())
}

fn worker(rx: Receiver<Cue>) {
    let mut sink: Option<Sink> = None;
    let mut failed = false;
    for cue in rx {
        if failed {
            continue; // quiet for the rest of the run
        }
        if sink.is_none() {
            match open_sink() {
                Ok(s) => sink = Some(s),
                Err(_) => {
                    failed = true;
                    continue;
                }
            }
        }
        if let Some(s) = &sink {
            add(s, cue);
        }
    }
}

/// UI-side handle. Disabled handles do nothing at all.
pub struct Sound {
    tx: Option<SyncSender<Cue>>,
    cooldowns: Cooldowns,
    start: Instant,
}

/// Name of the worker thread; the global panic hook keys off it.
pub const THREAD_NAME: &str = "bigbrain-sound";

impl Sound {
    /// A handle that never plays and owns no thread.
    pub fn off() -> Self {
        Self {
            tx: None,
            cooldowns: Cooldowns::default(),
            start: Instant::now(),
        }
    }

    /// Start the worker when `on`; any failure to spawn leaves it silent.
    pub fn start(on: bool) -> Self {
        let mut s = Self::off();
        if on {
            let (tx, rx) = mpsc::sync_channel(8);
            let spawned = std::thread::Builder::new()
                .name(THREAD_NAME.into())
                .spawn(move || {
                    // A panic in the audio stack must never reach the UI.
                    let _ = std::panic::catch_unwind(|| worker(rx));
                });
            if spawned.is_ok() {
                s.tx = Some(tx);
            }
        }
        s
    }

    pub fn is_on(&self) -> bool {
        self.tx.is_some()
    }

    /// Queue a cue unless it is cooling down or the queue is full (dropped).
    pub fn play(&mut self, cue: Cue) {
        let Some(tx) = &self.tx else { return };
        let now = self.start.elapsed().as_millis() as u64;
        if !self.cooldowns.allow(cue, now) {
            return;
        }
        if let Err(TrySendError::Disconnected(_)) = tx.try_send(cue) {
            self.tx = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Cue; 4] = [
        Cue::AnswerReady,
        Cue::ApprovalNeeded,
        Cue::PartnerSpark { opus_to_neon: true },
        Cue::PartnerSpark {
            opus_to_neon: false,
        },
    ];

    fn peak(v: &[f32]) -> f32 {
        v.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    fn ms(n: usize) -> usize {
        (n as f32 * SAMPLE_RATE as f32 / 1000.0).round() as usize
    }

    #[test]
    fn lengths_match_the_spec() {
        assert!(synth(Cue::AnswerReady).len().abs_diff(ms(570)) <= 1);
        assert!(synth(Cue::ApprovalNeeded).len().abs_diff(ms(325)) <= 1);
        assert!(synth(ALL[2]).len().abs_diff(ms(65)) <= 1);
    }

    #[test]
    fn peaks_stay_within_spec() {
        // Overlapping tones may add, so the bound is the sum of tone peaks.
        let a = peak(&synth(Cue::AnswerReady));
        assert!(
            (0.1..=(0.15 + 0.13) * MASTER_GAIN + 1e-4).contains(&a),
            "{a}"
        );
        let p = peak(&synth(Cue::ApprovalNeeded));
        assert!((0.12..=0.17 * MASTER_GAIN + 1e-4).contains(&p), "{p}");
        for c in &ALL[2..] {
            let s = peak(&synth(*c));
            assert!((0.03..=0.045 * MASTER_GAIN + 1e-4).contains(&s), "{s}");
        }
    }

    #[test]
    fn click_free_and_finite() {
        for c in ALL {
            let v = synth(c);
            assert!(v.iter().all(|s| s.is_finite()), "{c:?}");
            assert!(v[0].abs() < 1e-3, "{c:?} first {}", v[0]);
            assert!(v[v.len() - 1].abs() < 1e-3, "{c:?} last");
            let jump = v
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            assert!(jump < 0.05, "{c:?} jump {jump}");
        }
    }

    /// Rising zero crossings in a slice, a proxy for frequency.
    fn crossings(v: &[f32]) -> usize {
        v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
    }

    #[test]
    fn glide_direction_flips_with_partner() {
        let up = synth(ALL[2]);
        let down = synth(ALL[3]);
        let h = up.len() / 2;
        assert!(crossings(&up[h..]) >= crossings(&up[..h]));
        assert!(crossings(&down[h..]) <= crossings(&down[..h]));
        assert_ne!(up, down);
    }

    #[test]
    fn gating() {
        assert!(!enabled(false, None, false, false));
        assert!(!enabled(false, Some("0"), false, false));
        assert!(enabled(true, None, false, false));
        assert!(enabled(false, Some("1"), false, false));
        assert!(!enabled(true, Some("1"), true, false));
        assert!(!enabled(true, None, false, true));
        assert!(!Sound::start(false).is_on());
        let mut s = Sound::off();
        s.play(Cue::AnswerReady); // no-op, no panic
    }

    #[test]
    fn cooldowns_with_injected_clock() {
        let mut c = Cooldowns::default();
        assert!(c.allow(Cue::ApprovalNeeded, 0));
        assert!(!c.allow(Cue::ApprovalNeeded, 799));
        assert!(c.allow(Cue::ApprovalNeeded, 800));
        assert!(c.allow(Cue::AnswerReady, 100));
        assert!(!c.allow(Cue::AnswerReady, 1599));
        assert!(c.allow(Cue::AnswerReady, 1600));
        assert!(c.allow(ALL[2], 0));
        assert!(!c.allow(ALL[3], 1499), "either direction shares a cooldown");
        assert!(c.allow(ALL[3], 1500));
    }

    fn env(ts: u64, event: Event) -> Envelope {
        Envelope { ts_ms: ts, event }
    }

    fn head(seq: u64) -> Option<(Half, u64)> {
        Some((Half::Opus, seq))
    }

    #[test]
    fn answer_cues_live_but_replay_is_quiet() {
        let ans = env(
            1000,
            Event::AnswerReady {
                id: "a".into(),
                gist: "g".into(),
                disagreement_count: 0,
                top_topic: None,
            },
        );
        let mut t = CueTracker::default();
        t.observe(&ans, None, 1100);
        assert_eq!(t.take(), vec![Cue::AnswerReady]);
        t.observe(&ans, None, 1000 + STALE_MS + 1);
        assert!(t.take().is_empty());
        let idle = env(1000, Event::Idle { half: Half::Opus });
        t.observe(&idle, None, 1000);
        assert!(t.take().is_empty(), "idle alone is not an answer");
    }

    #[test]
    fn same_approval_seq_cues_once_and_replay_never() {
        let work = env(1000, Event::Working { half: Half::Opus });
        let mut t = CueTracker::default();
        t.observe(&work, head(1), 1000);
        assert_eq!(t.take(), vec![Cue::ApprovalNeeded]);
        t.observe(&work, head(1), 1200);
        assert!(t.take().is_empty(), "same seq again");
        t.observe(&work, head(2), 1300);
        assert_eq!(t.take(), vec![Cue::ApprovalNeeded]);
        t.observe(&work, Some((Half::Neon, 2)), 1400);
        assert_eq!(t.take(), vec![Cue::ApprovalNeeded], "other half, own seq");
        let mut r = CueTracker::default();
        r.observe(&work, head(7), 1000 + STALE_MS + 1);
        assert!(r.take().is_empty());
        r.observe(&work, head(7), 1000);
        assert!(r.take().is_empty(), "a replayed approval never cues later");
    }

    #[test]
    fn spark_direction_follows_the_sender() {
        let sp = |from, to| {
            env(
                1000,
                Event::PartnerMsg {
                    from,
                    to,
                    gist: "x".into(),
                },
            )
        };
        let mut t = CueTracker::default();
        t.observe(&sp(Half::Neon, Half::Opus), None, 1000);
        t.observe(&sp(Half::Opus, Half::Neon), None, 1000);
        t.observe(&sp(Half::Opus, Half::Opus), None, 1000);
        assert_eq!(
            t.take(),
            vec![
                Cue::PartnerSpark {
                    opus_to_neon: false
                },
                Cue::PartnerSpark { opus_to_neon: true },
            ]
        );
    }
}
