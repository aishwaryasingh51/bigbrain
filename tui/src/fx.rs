//! Motion polish layer: tachyonfx transitions, the gradient hairline rule and
//! the Peek scrim and shadow.
//!
//! Everything animated here is a strict no-op unless motion is on AND the
//! terminal is TrueColor (`--static`, reduced motion, pause, `--dump`, tests
//! and lower colour tiers draw exactly what the screens drew). Effects are
//! driven by [`FxEngine::tick`] (app time, not wall time), so they stay
//! deterministic. The engine *observes* what the app shows ([`Obs`]) and
//! starts transitions itself when the screen, Peek overlay, tab, disagreement
//! panel or answer changes, so the screens only register rectangles.

use crate::theme::{self, ColorTier};
use crate::ui::Pal;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier};
use std::cell::RefCell;
use tachyonfx::{Duration, Effect, EffectManager, EffectTimer, Interpolation, Motion, fx};

/// Which transition owns a slot. Starting an effect in a slot replaces the
/// one already running there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    /// First frame: the whole stage blooms in.
    #[default]
    Boot,
    /// Idle -> Thinking: the pinned prompt strip sweeps in.
    Prompt,
    /// Thinking -> Answering and every new answer: the thread reveals.
    Thread,
    /// Peek overlay opens.
    Peek,
    /// `?` help card opens.
    Help,
    /// Peek tab crossfade (Opus <-> Neon).
    Tab,
    /// Disagreement panel expands.
    Expand,
}

/// Rectangles the screens register each frame; effects run inside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Prompt,
    Thread,
    Peek,
    Help,
}

impl Region {
    const fn idx(self) -> usize {
        self as usize
    }
}

fn region_of(slot: Slot) -> Option<Region> {
    match slot {
        Slot::Boot => None,
        Slot::Prompt => Some(Region::Prompt),
        Slot::Thread | Slot::Expand => Some(Region::Thread),
        Slot::Peek | Slot::Tab => Some(Region::Peek),
        Slot::Help => Some(Region::Help),
    }
}

/// What the app shows right now, as the engine needs to know it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Obs {
    /// 0 Idle, 1 Thinking, 2 Answering.
    pub screen: u8,
    pub peek_open: bool,
    pub help_open: bool,
    /// 0 Opus, 1 Neon.
    pub peek_half: u8,
    pub expanded: bool,
    /// Identity of the newest turn's answer (0 = none). Deliberately not the
    /// viewed turn's: scrolling between turns must not replay the reveal.
    pub answer_key: u64,
    /// Motion allowed: animating and TrueColor.
    pub enabled: bool,
}

impl Obs {
    pub fn of(app: &crate::app::App) -> Self {
        use crate::app::Screen;
        use crate::telemetry::Half;
        let answer_key = app
            .turns()
            .last()
            .and_then(|t| t.answer.as_ref())
            .map_or(0, |d| {
                d.id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                    (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
                }) | 1
            });
        Self {
            screen: match app.screen {
                Screen::Idle => 0,
                Screen::Thinking => 1,
                Screen::Answering => 2,
            },
            peek_open: app.peek.open,
            help_open: app.help_open(),
            peek_half: u8::from(app.peek.half == Half::Neon),
            expanded: app.expanded(),
            answer_key,
            enabled: app.fx_enabled(),
        }
    }
}

/// How long a modal (Peek, help) takes to open: card fade and scrim together.
pub const MODAL_MS: u32 = 220;

fn timer(ms: u32, i: Interpolation) -> EffectTimer {
    EffectTimer::from_ms(ms, i)
}

fn build(slot: Slot) -> Effect {
    use Interpolation::{CubicOut, SineOut};
    let bg = theme::BG;
    match slot {
        // Boot-in bloom: text and glows rise out of the canvas.
        Slot::Boot => fx::fade_from(bg, bg, timer(360, CubicOut)),
        // Idle -> Thinking: the prompt strip sweeps in from the left.
        Slot::Prompt => fx::sweep_in(Motion::LeftToRight, 14, 0, bg, timer(280, CubicOut)),
        // New answer: thread text fades up while a soft sweep reveals it.
        Slot::Thread => fx::parallel(&[
            fx::fade_from_fg(bg, timer(320, CubicOut)),
            fx::sweep_in(Motion::UpToDown, 6, 0, bg, timer(320, CubicOut)),
        ]),
        // Peek and help open: the card fades up from the canvas.
        Slot::Peek | Slot::Help => fx::fade_from(bg, bg, timer(MODAL_MS, CubicOut)),
        // Tab switch: new pane text fades in from the card colour.
        Slot::Tab => fx::fade_from_fg(theme::CARD, timer(180, SineOut)),
        // Disagreement panel: text rises from a dim tone, never from black.
        Slot::Expand => fx::fade_from_fg(
            theme::lerp(theme::BG, theme::TEXT, 0.3),
            timer(220, CubicOut),
        ),
    }
}

/// Keyed transition slots over a tachyonfx `EffectManager`.
#[derive(Debug, Default)]
pub struct FxEngine {
    mgr: EffectManager<Slot>,
    pending: Vec<Slot>,
    regions: [Option<Rect>; 4],
    last: Option<Obs>,
    /// App-time milliseconds ticked but not yet fed to the effects.
    acc_ms: f32,
    /// App time in seconds (drives the rail shimmer).
    clock: f32,
    /// A modal scrim was requested this frame / is mid-fade.
    scrim_seen: bool,
    scrim_on: bool,
    /// Seconds since the scrim appeared.
    scrim_age: f32,
}

impl FxEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue `slot` (replacing any effect already in it). A no-op when
    /// `enabled` is false.
    pub fn trigger(&mut self, slot: Slot, enabled: bool) {
        if !enabled {
            return;
        }
        self.pending.retain(|s| *s != slot);
        self.pending.push(slot);
    }

    /// First-frame bloom.
    pub fn boot(&mut self, enabled: bool) {
        self.trigger(Slot::Boot, enabled);
    }

    /// Register where a region is drawn this frame.
    pub fn region(&mut self, region: Region, rect: Rect) {
        self.regions[region.idx()] = Some(rect);
    }

    /// Advance app time by `dt` seconds.
    pub fn tick(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            let dt = dt.min(0.25);
            self.acc_ms += dt * 1000.0;
            self.clock += dt;
            if self.scrim_on {
                self.scrim_age += dt;
            }
        }
    }

    /// Dim strength for a modal scrim this frame: eases from 0 to `target`
    /// over [`MODAL_MS`] after the modal first appears, in step with the card
    /// fade. Call from the modal's draw. `target` straight away when motion
    /// is off.
    pub fn scrim_dim(&mut self, target: f32, enabled: bool) -> f32 {
        self.scrim_seen = true;
        if !enabled {
            return target;
        }
        if !self.scrim_on {
            self.scrim_on = true;
            self.scrim_age = 0.0;
        }
        let p = (self.scrim_age * 1000.0 / MODAL_MS as f32).clamp(0.0, 1.0);
        target * Interpolation::CubicOut.alpha(p)
    }

    /// Is any transition running or waiting for its first frame?
    pub fn is_active(&self) -> bool {
        self.mgr.is_running() || !self.pending.is_empty()
    }

    /// Drop everything (motion turned off, tier changed).
    pub fn cancel_all(&mut self) {
        self.mgr = EffectManager::default();
        self.pending.clear();
    }

    /// Start transitions for what changed since the last frame. The first
    /// observation only records the state (no transition on startup).
    fn observe(&mut self, now: Obs) {
        let Some(prev) = self.last.replace(now) else {
            return;
        };
        let on = now.enabled;
        if now.screen != prev.screen {
            match now.screen {
                1 => self.trigger(Slot::Prompt, on),
                2 => self.trigger(Slot::Thread, on),
                _ => {}
            }
        }
        if now.screen == 2 && now.answer_key != prev.answer_key && now.answer_key != 0 {
            self.trigger(Slot::Thread, on);
        }
        if now.help_open && !prev.help_open {
            self.trigger(Slot::Help, on);
        }
        if now.peek_open && !prev.peek_open {
            self.trigger(Slot::Peek, on);
        } else if now.peek_open && now.peek_half != prev.peek_half {
            self.trigger(Slot::Tab, on);
        }
        if now.expanded != prev.expanded && now.screen == 2 {
            self.trigger(Slot::Expand, on);
        }
    }

    /// Run the transitions over the finished frame in `buf` and clear the
    /// per-frame regions. Call once at the very end of the draw.
    pub fn post(&mut self, buf: &mut Buffer, area: Rect, obs: Obs) {
        self.observe(obs);
        if !std::mem::take(&mut self.scrim_seen) {
            self.scrim_on = false;
        }
        let area = area.intersection(buf.area);
        let regions = std::mem::take(&mut self.regions);
        if !obs.enabled || area.is_empty() {
            self.cancel_all();
            // Do not bank time while nothing runs: a later effect would jump.
            self.acc_ms = 0.0;
            return;
        }
        let mut started = false;
        for slot in std::mem::take(&mut self.pending) {
            let rect = match region_of(slot) {
                None => Some(area),
                Some(r) => regions[r.idx()].map(|r| r.intersection(area)),
            };
            let Some(rect) = rect.filter(|r| !r.is_empty()) else {
                continue;
            };
            self.mgr
                .add_unique_effect(slot, build(slot).with_area(rect));
            started = true;
        }
        // A fresh effect starts from its first frame, not from banked time:
        // drop what piled up so it neither stalls nor jumps afterwards.
        let whole = if started { 0.0 } else { self.acc_ms.floor() };
        if started {
            self.acc_ms = 0.0;
        } else {
            self.acc_ms -= whole;
        }
        self.mgr
            .process_effects(Duration::from_millis(whole as u32), buf, area);
        if let Some(rect) = regions[Region::Thread.idx()] {
            rail_shimmer(buf, rect.intersection(area), self.clock);
        }
    }
}

/// A slow light travelling down the answer rail `▎`.
fn rail_shimmer(buf: &mut Buffer, rect: Rect, t: f32) {
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            if cell.symbol() != "▎" || !matches!(cell.fg, Color::Rgb(..)) {
                continue;
            }
            let k = 0.5 + 0.5 * (t * 2.4 - f32::from(y) * 0.45).sin();
            cell.set_fg(theme::lerp(
                cell.fg,
                Color::Rgb(255, 244, 236),
                k * k * 0.22,
            ));
        }
    }
}

/// `FxEngine` behind interior mutability, so `&App` draws can drive it.
/// Cloning gives a fresh, idle engine (effects are not part of app state).
#[derive(Default)]
pub struct FxHandle(RefCell<FxEngine>);

impl Clone for FxHandle {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for FxHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FxHandle")
    }
}

impl FxHandle {
    pub fn boot(&self, enabled: bool) {
        self.0.borrow_mut().boot(enabled);
    }
    pub fn tick(&self, dt: f32) {
        self.0.borrow_mut().tick(dt);
    }
    pub fn region(&self, region: Region, rect: Rect) {
        self.0.borrow_mut().region(region, rect);
    }
    pub fn scrim_dim(&self, target: f32, enabled: bool) -> f32 {
        self.0.borrow_mut().scrim_dim(target, enabled)
    }
    pub fn is_active(&self) -> bool {
        self.0.borrow().is_active()
    }
    pub fn post(&self, buf: &mut Buffer, area: Rect, obs: Obs) {
        self.0.borrow_mut().post(buf, area, obs);
    }
}

/// [`should_redraw`], except a redraw caused by input (`urgent`) does not wait
/// for the frame gate: a keypress shows up at once.
pub fn redraw_due(
    urgent: bool,
    dirty: bool,
    motion: bool,
    change_only: bool,
    since: std::time::Duration,
) -> bool {
    (urgent && dirty) || crate::app::should_redraw(dirty, motion, change_only, since)
}

// ---------------------------------------------------------------------------
// Gradient rule
// ---------------------------------------------------------------------------

/// Terracotta -> iris -> ice-blue ramp at `t` in 0..=1.
pub fn gradient_at(t: f32) -> Color {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if t < 0.5 {
        theme::lerp(theme::CLAUDE, theme::IRIS, t * 2.0)
    } else {
        theme::lerp(theme::IRIS, theme::GEMINI, (t - 0.5) * 2.0)
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A one-row hairline from `x0` (inclusive) to `x1` (exclusive) on row `y`,
/// terracotta -> iris -> ice-blue, feathered to the canvas colour at both
/// ends. `pulse` (0..=1) adds a soft highlight drifting along it with `time`.
/// Colours go through `theme::map` via `pal`, so 256/16-colour terminals get
/// the nearest palette entries and no-colour terminals a plain rule.
#[allow(clippy::too_many_arguments)]
pub fn draw_gradient_rule(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    x0: u16,
    x1: u16,
    pal: Pal,
    time: f32,
    pulse: f32,
) {
    let area = area.intersection(buf.area);
    if y < area.y || y >= area.bottom() {
        return;
    }
    let x0 = x0.max(area.x);
    let x1 = x1.min(area.right());
    if x1 <= x0 {
        return;
    }
    let len = x1 - x0;
    let glyph = pal.glyph("─", "-");
    let feather = (f32::from(len) / 3.0).clamp(1.0, 9.0);
    let pulse = if pulse.is_finite() {
        pulse.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let head = if time.is_finite() {
        (time * 0.22).rem_euclid(1.0) * 1.3 - 0.15
    } else {
        0.0
    };
    for i in 0..len {
        let t = if len > 1 {
            f32::from(i) / f32::from(len - 1)
        } else {
            0.5
        };
        let edge = f32::from(i.min(len - 1 - i)) + 0.5;
        let a = smooth(0.0, feather, edge) * 0.9;
        let mut col = gradient_at(t);
        if pulse > 0.0 {
            let k = (-((t - head) / 0.09).powi(2)).exp();
            col = theme::lerp(col, theme::TEXT, k * pulse * 0.4);
        }
        let col = theme::lerp(theme::BG, col, a);
        if let Some(cell) = buf.cell_mut((x0 + i, y)) {
            cell.set_symbol(glyph).set_fg(pal.c(col));
        }
    }
}

// ---------------------------------------------------------------------------
// Peek scrim and shadow
// ---------------------------------------------------------------------------

fn dim_cell(cell: &mut Cell, pal: Pal, t: f32) {
    match pal.tier {
        ColorTier::TrueColor => {
            if let Color::Rgb(..) = cell.fg {
                cell.set_fg(theme::lerp(cell.fg, theme::BG, t));
            }
            if let Color::Rgb(..) = cell.bg {
                cell.set_bg(theme::lerp(cell.bg, theme::BG, t * 0.6));
            }
        }
        ColorTier::Color256 => {
            if t >= 0.3 {
                cell.modifier.insert(Modifier::DIM);
            }
        }
        ColorTier::Ansi16 => {
            if t >= 0.4 {
                cell.modifier.insert(Modifier::DIM);
            }
        }
        ColorTier::NoColor => {}
    }
}

/// Dim everything in `area` outside `modal` by `dim` (0..=1) and cast a
/// one-cell drop shadow on the modal's right and bottom edges. Call before
/// the modal itself is drawn. No-colour terminals are left untouched; 16
/// colours only dim; 256 colours dim and shadow with a palette dark.
pub fn draw_scrim_and_shadow(buf: &mut Buffer, area: Rect, modal: Rect, dim: f32, pal: Pal) {
    let area = area.intersection(buf.area);
    if area.is_empty() || pal.tier == ColorTier::NoColor {
        return;
    }
    let dim = if dim.is_finite() {
        dim.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if dim > 0.0 {
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                if modal.contains(Position::new(x, y)) {
                    continue;
                }
                if let Some(cell) = buf.cell_mut((x, y)) {
                    dim_cell(cell, pal, dim);
                }
            }
        }
    }
    if modal.is_empty() || !matches!(pal.tier, ColorTier::TrueColor | ColorTier::Color256) {
        return;
    }
    let shade = |cell: &mut Cell| {
        if pal.tier == ColorTier::TrueColor {
            let base = if matches!(cell.bg, Color::Rgb(..)) {
                cell.bg
            } else {
                theme::BG
            };
            cell.set_bg(theme::lerp(base, theme::FISS, 0.8));
            if let Color::Rgb(..) = cell.fg {
                cell.set_fg(theme::lerp(cell.fg, theme::FISS, 0.7));
            }
        } else {
            cell.set_bg(pal.c(theme::FISS));
            cell.modifier.insert(Modifier::DIM);
        }
    };
    let (sx, sy) = (modal.right(), modal.bottom());
    if sx < area.right() {
        for y in (modal.y + 1)..=sy.min(area.bottom().saturating_sub(1)) {
            if let Some(cell) = buf.cell_mut((sx, y)) {
                shade(cell);
            }
        }
    }
    if sy < area.bottom() {
        for x in (modal.x + 1)..=sx.min(area.right().saturating_sub(1)) {
            if let Some(cell) = buf.cell_mut((x, sy)) {
                shade(cell);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Screen};

    fn pal(tier: ColorTier) -> Pal {
        Pal { tier, ascii: false }
    }

    fn filled(w: u16, h: u16) -> Buffer {
        let mut b = Buffer::empty(Rect::new(0, 0, w, h));
        for c in &mut b.content {
            c.set_symbol("x").set_fg(theme::TEXT).set_bg(theme::BG);
        }
        b
    }

    fn rule(buf: &mut Buffer, y: u16, x0: u16, x1: u16, p: Pal, time: f32, pulse: f32) {
        let a = buf.area;
        draw_gradient_rule(buf, a, y, x0, x1, p, time, pulse);
    }

    fn scrim(buf: &mut Buffer, modal: Rect, dim: f32, p: Pal) {
        let a = buf.area;
        draw_scrim_and_shadow(buf, a, modal, dim, p);
    }

    fn on() -> Obs {
        Obs {
            enabled: true,
            ..Obs::default()
        }
    }

    fn run(e: &mut FxEngine, buf: &mut Buffer, obs: Obs, secs: f32) {
        e.tick(secs);
        let area = buf.area;
        e.region(Region::Prompt, Rect::new(2, 1, 20, 3));
        e.region(Region::Thread, Rect::new(0, 4, 30, 10));
        e.region(Region::Peek, Rect::new(5, 2, 40, 12));
        e.region(Region::Help, Rect::new(8, 3, 20, 6));
        e.post(buf, area, obs);
    }

    #[test]
    fn boot_bloom_runs_then_settles_and_reports_activity() {
        let mut e = FxEngine::new();
        let mut buf = filled(40, 12);
        let settled = buf.clone();
        assert!(!e.is_active());
        e.boot(true);
        assert!(e.is_active());
        run(&mut e, &mut buf, on(), 0.0);
        // First frame is the effect's start: text is pulled toward the canvas.
        assert_ne!(buf, settled);
        let mut steps = 0;
        while e.is_active() && steps < 200 {
            let mut b = filled(40, 12);
            run(&mut e, &mut b, on(), 0.016);
            steps += 1;
        }
        assert!(!e.is_active(), "boot never finished");
        assert!((15..=40).contains(&steps), "360ms took {steps} frames");
        let mut b = filled(40, 12);
        run(&mut e, &mut b, on(), 0.016);
        assert_eq!(
            b, settled,
            "a finished effect must leave the frame untouched"
        );
    }

    #[test]
    fn disabled_engine_is_a_strict_no_op() {
        let mut e = FxEngine::new();
        e.boot(false);
        e.trigger(Slot::Thread, false);
        assert!(!e.is_active());
        let mut buf = filled(30, 8);
        let before = buf.clone();
        let off = Obs {
            enabled: false,
            ..Obs::default()
        };
        run(&mut e, &mut buf, off, 0.1);
        // Changes while disabled queue nothing either.
        run(
            &mut e,
            &mut buf,
            Obs {
                screen: 1,
                peek_open: true,
                ..off
            },
            0.1,
        );
        assert_eq!(buf, before);
        assert!(!e.is_active());
        // Turning motion off mid-flight cancels everything.
        let mut e = FxEngine::new();
        e.boot(true);
        run(&mut e, &mut filled(30, 8), on(), 0.0);
        assert!(e.is_active());
        run(&mut e, &mut buf, off, 0.016);
        assert!(!e.is_active());
        assert_eq!(buf, before);
    }

    #[test]
    fn viewed_turn_changes_do_not_replay_the_thread_reveal() {
        // answer_key tracks the newest answer, so scrolling between turns
        // leaves it unchanged and triggers nothing.
        let mut e = FxEngine::new();
        let mut o = on();
        o.screen = 2;
        o.answer_key = 5;
        run(&mut e, &mut filled(60, 20), o, 0.0);
        for _ in 0..4 {
            run(&mut e, &mut filled(60, 20), o, 0.016);
            assert!(!e.is_active(), "same newest answer: no fade");
        }
        o.answer_key = 9;
        run(&mut e, &mut filled(60, 20), o, 0.016);
        assert!(e.is_active(), "a new answer reveals");
    }

    #[test]
    fn changes_start_keyed_transitions_but_startup_does_not() {
        let mut e = FxEngine::new();
        let mut buf = filled(60, 20);
        run(&mut e, &mut buf, on(), 0.0);
        assert!(!e.is_active(), "first observation must not animate");
        let mut o = on();
        o.screen = 1;
        run(&mut e, &mut buf, o, 0.016);
        assert!(e.is_active(), "Idle -> Thinking sweeps the prompt");
        while e.is_active() {
            run(&mut e, &mut filled(60, 20), o, 0.05);
        }
        o.screen = 2;
        run(&mut e, &mut filled(60, 20), o, 0.016);
        assert!(e.is_active(), "Thinking -> Answering reveals the thread");
        while e.is_active() {
            run(&mut e, &mut filled(60, 20), o, 0.05);
        }
        o.answer_key = 7;
        run(&mut e, &mut filled(60, 20), o, 0.016);
        assert!(e.is_active(), "a new answer reveals");
        while e.is_active() {
            run(&mut e, &mut filled(60, 20), o, 0.05);
        }
        o.expanded = true;
        run(&mut e, &mut filled(60, 20), o, 0.016);
        assert!(e.is_active(), "expanding fades the panel");
        while e.is_active() {
            run(&mut e, &mut filled(60, 20), o, 0.05);
        }
        o.peek_open = true;
        run(&mut e, &mut filled(60, 20), o, 0.016);
        assert!(e.is_active(), "peek opens");
        while e.is_active() {
            run(&mut e, &mut filled(60, 20), o, 0.05);
        }
        o.peek_half = 1;
        run(&mut e, &mut filled(60, 20), o, 0.016);
        assert!(e.is_active(), "tab crossfade");
    }

    #[test]
    fn a_new_trigger_replaces_the_one_in_its_slot() {
        let mut e = FxEngine::new();
        e.trigger(Slot::Thread, true);
        e.trigger(Slot::Thread, true);
        assert_eq!(e.pending.len(), 1);
        run(&mut e, &mut filled(40, 20), on(), 0.0);
        e.trigger(Slot::Thread, true);
        run(&mut e, &mut filled(40, 20), on(), 0.1);
        assert!(e.is_active());
    }

    #[test]
    fn unregistered_regions_and_bad_input_never_panic() {
        let mut e = FxEngine::new();
        e.trigger(Slot::Peek, true);
        e.trigger(Slot::Prompt, true);
        e.tick(f32::NAN);
        e.tick(-1.0);
        let mut buf = filled(10, 4);
        // No regions registered: those requests are dropped.
        e.post(&mut buf.clone(), buf.area, on());
        assert!(!e.is_active());
        // Regions bigger than the buffer, zero-sized buffers.
        e.region(Region::Peek, Rect::new(0, 0, 500, 500));
        e.trigger(Slot::Peek, true);
        e.post(&mut buf, Rect::new(0, 0, 500, 500), on());
        for (w, h) in [(0, 0), (1, 1), (20, 5)] {
            let mut e = FxEngine::new();
            e.boot(true);
            let mut b = filled(w, h);
            run(&mut e, &mut b, on(), 0.016);
            e.post(&mut b, Rect::new(0, 0, 0, 0), on());
        }
    }

    #[test]
    fn app_level_fx_is_inert_in_static_and_lower_tiers() {
        for (animate, tier) in [
            (false, ColorTier::TrueColor),
            (true, ColorTier::Color256),
            (true, ColorTier::Ansi16),
            (true, ColorTier::NoColor),
        ] {
            let app = App::new(Screen::Thinking, 1.0, animate, false, tier);
            assert!(!app.fx_enabled());
            app.fx.boot(app.fx_enabled());
            assert!(!app.fx.is_active());
            let _ = crate::headless::render_to_string(&app, 100, 30);
            assert!(!app.fx.is_active());
        }
        let app = App::new(Screen::Thinking, 1.0, true, false, ColorTier::TrueColor);
        assert!(app.fx_enabled());
        app.fx.boot(true);
        assert!(app.fx.is_active());
        assert!(app.motion_live());
        let cloned = app.clone();
        assert!(!cloned.fx.is_active(), "clones start with an idle engine");
    }

    #[test]
    fn input_redraws_skip_the_frame_gate_but_idle_never_spins() {
        // A key that made state dirty draws at once, even 1ms after a frame.
        assert!(redraw_due(
            true,
            true,
            true,
            false,
            std::time::Duration::from_millis(1)
        ));
        assert!(redraw_due(
            true,
            true,
            false,
            true,
            std::time::Duration::from_millis(1)
        ));
        // Urgent without anything dirty does nothing, and ordinary redraws
        // still obey the gate.
        assert!(!redraw_due(
            true,
            false,
            false,
            true,
            std::time::Duration::from_millis(1)
        ));
        assert!(!redraw_due(
            false,
            true,
            true,
            false,
            std::time::Duration::from_millis(1)
        ));
        // Nothing moving and nothing dirty: no redraw, and the loop sleeps.
        assert!(!redraw_due(
            false,
            false,
            false,
            true,
            std::time::Duration::from_secs(60)
        ));
        assert_eq!(
            crate::app::next_deadline(
                false,
                false,
                true,
                false,
                std::time::Duration::from_millis(500)
            ),
            None
        );
    }

    fn lum(c: Color) -> f32 {
        match c {
            Color::Rgb(r, g, b) => f32::from(r) * 0.3 + f32::from(g) * 0.59 + f32::from(b) * 0.11,
            _ => 0.0,
        }
    }

    #[test]
    fn gradient_rule_ramp_feather_and_bounds() {
        let mut buf = filled(60, 3);
        rule(&mut buf, 1, 10, 50, pal(ColorTier::TrueColor), 0.0, 0.0);
        let fg = |x: u16| buf[(x, 1)].fg;
        // Ends fade to the canvas; the middle is full colour.
        assert!(lum(fg(10)) < lum(fg(30)) * 0.5);
        assert!(lum(fg(49)) < lum(fg(30)) * 0.5);
        // Warm on the left, cool on the right.
        let (Color::Rgb(lr, _, lb), Color::Rgb(rr, _, rb)) = (fg(18), fg(42)) else {
            panic!("expected truecolor");
        };
        assert!(lr > lb && rb > rr, "left {lr},{lb} right {rr},{rb}");
        assert_eq!(buf[(9, 1)].symbol(), "x");
        assert_eq!(buf[(50, 1)].symbol(), "x");
        assert_eq!(buf[(30, 0)].symbol(), "x", "only the requested row changes");
        // The pulse brightens something along the rule.
        let mut pulsed = filled(60, 3);
        rule(&mut pulsed, 1, 10, 50, pal(ColorTier::TrueColor), 3.0, 1.0);
        assert_ne!(pulsed, buf);
    }

    #[test]
    fn gradient_rule_degrades_across_tiers_and_never_panics() {
        for tier in [
            ColorTier::TrueColor,
            ColorTier::Color256,
            ColorTier::Ansi16,
            ColorTier::NoColor,
        ] {
            let mut buf = filled(30, 2);
            rule(&mut buf, 0, 2, 28, pal(tier), 1.0, 1.0);
            assert_eq!(buf[(15, 0)].symbol(), "─");
            match tier {
                ColorTier::Color256 => assert!(matches!(buf[(15, 0)].fg, Color::Indexed(_))),
                ColorTier::NoColor => assert_eq!(buf[(15, 0)].fg, Color::Reset),
                ColorTier::Ansi16 => assert!(!matches!(buf[(15, 0)].fg, Color::Rgb(..))),
                ColorTier::TrueColor => assert!(matches!(buf[(15, 0)].fg, Color::Rgb(..))),
            }
        }
        let ascii = Pal {
            tier: ColorTier::TrueColor,
            ascii: true,
        };
        let mut buf = filled(10, 1);
        rule(&mut buf, 0, 0, 10, ascii, 0.0, 0.0);
        assert_eq!(buf[(5, 0)].symbol(), "-");
        for (w, h) in [(0, 0), (1, 1), (20, 5)] {
            let mut b = filled(w, h);
            let p = pal(ColorTier::TrueColor);
            rule(&mut b, 0, 0, 100, p, f32::NAN, f32::NAN);
            rule(&mut b, 9, 5, 2, p, 0.0, 0.0);
            draw_gradient_rule(&mut b, Rect::new(0, 0, 0, 0), 0, 0, 5, p, 0.0, 0.0);
            rule(&mut b, 0, u16::MAX - 1, u16::MAX, p, 0.0, 0.0);
        }
    }

    #[test]
    fn scrim_dims_outside_and_shadows_the_modal_edges() {
        let modal = Rect::new(10, 4, 20, 8);
        let mut buf = filled(50, 20);
        let before = buf.clone();
        scrim(&mut buf, modal, 0.55, pal(ColorTier::TrueColor));
        assert!(
            lum(buf[(0, 0)].fg) < lum(before[(0, 0)].fg) * 0.7,
            "stage dims"
        );
        assert_eq!(buf[(15, 6)], before[(15, 6)], "modal interior untouched");
        // Shadow: right column and bottom row, one cell, darker than the scrim.
        assert!(lum(buf[(30, 6)].bg) < lum(buf[(40, 6)].bg), "right shadow");
        assert!(
            lum(buf[(15, 12)].bg) < lum(buf[(15, 14)].bg),
            "bottom shadow"
        );
        assert_eq!(buf[(30, 6)].symbol(), "x", "shadow keeps the glyphs");
        assert!(
            lum(buf[(31, 6)].bg) >= lum(buf[(30, 6)].bg),
            "one cell wide"
        );
    }

    #[test]
    fn scrim_across_tiers_and_degenerate_rects() {
        let modal = Rect::new(10, 4, 20, 8);
        let none = {
            let mut b = filled(50, 20);
            scrim(&mut b, modal, 0.55, pal(ColorTier::NoColor));
            b
        };
        assert_eq!(none, filled(50, 20), "no-colour terminals are untouched");
        let mut b256 = filled(50, 20);
        scrim(&mut b256, modal, 0.55, pal(ColorTier::Color256));
        assert!(b256[(0, 0)].modifier.contains(Modifier::DIM));
        assert!(matches!(b256[(30, 6)].bg, Color::Indexed(_)));
        let mut b16 = filled(50, 20);
        scrim(&mut b16, modal, 0.55, pal(ColorTier::Ansi16));
        assert!(b16[(0, 0)].modifier.contains(Modifier::DIM));
        assert_eq!(b16[(30, 6)].bg, theme::BG, "16 colours skip the shadow");
        for tier in [ColorTier::TrueColor, ColorTier::Color256, ColorTier::Ansi16] {
            for (w, h) in [(0, 0), (1, 1), (20, 5)] {
                let mut b = filled(w, h);
                for m in [
                    Rect::new(0, 0, 0, 0),
                    Rect::new(0, 0, w, h),
                    Rect::new(3, 3, 99, 99),
                    Rect::new(u16::MAX - 1, u16::MAX - 1, 5, 5),
                ] {
                    scrim(&mut b, m, f32::NAN, pal(tier));
                    scrim(&mut b, m, 2.0, pal(tier));
                }
            }
        }
    }

    #[test]
    fn rail_shimmer_only_touches_rail_cells() {
        let mut buf = filled(20, 6);
        buf[(3, 2)].set_symbol("▎").set_fg(theme::CLAUDE);
        let before = buf.clone();
        let a = buf.area;
        rail_shimmer(&mut buf, a, 1.0);
        assert_ne!(buf[(3, 2)].fg, before[(3, 2)].fg);
        buf[(3, 2)] = before[(3, 2)].clone();
        assert_eq!(buf, before);
    }

    #[test]
    fn modal_scrim_fades_in_with_the_card_and_is_instant_when_off() {
        let mut e = FxEngine::new();
        // Off: the full dim at once, nothing tracked.
        assert_eq!(e.scrim_dim(0.55, false), 0.55);
        let mut buf = filled(40, 12);
        let a = buf.area;
        e.post(&mut buf, a, Obs::default());
        // On: frame 1 has no dim, then it eases up to the target.
        assert_eq!(e.scrim_dim(0.55, true), 0.0);
        e.post(&mut buf, a, on());
        let mut last = 0.0;
        for _ in 0..4 {
            e.tick(0.03);
            let d = e.scrim_dim(0.55, true);
            assert!(d > last && d < 0.55, "{d}");
            last = d;
            e.post(&mut buf, a, on());
        }
        e.tick(0.2);
        assert!((e.scrim_dim(0.55, true) - 0.55).abs() < 1e-6);
        e.post(&mut buf, a, on());
        // A frame without a modal resets it, so the next open fades again.
        e.post(&mut buf, a, on());
        assert_eq!(e.scrim_dim(0.55, true), 0.0);
    }

    #[test]
    fn help_open_starts_its_own_transition() {
        let mut e = FxEngine::new();
        let mut buf = filled(40, 12);
        run(&mut e, &mut buf, on(), 0.0);
        assert!(!e.is_active());
        let open = Obs {
            help_open: true,
            ..on()
        };
        run(&mut e, &mut buf, open, 0.0);
        assert!(e.is_active());
        // Static / reduce-motion: strict no-op.
        let mut s = FxEngine::new();
        let mut b2 = filled(40, 12);
        let before = b2.clone();
        let off = Obs::default();
        run(&mut s, &mut b2, off, 0.0);
        run(
            &mut s,
            &mut b2,
            Obs {
                help_open: true,
                ..off
            },
            0.0,
        );
        assert!(!s.is_active());
        assert_eq!(b2, before);
    }

    #[test]
    fn banked_time_is_dropped_when_off_and_when_an_effect_starts() {
        let mut e = FxEngine::new();
        let mut buf = filled(40, 12);
        let a = buf.area;
        e.tick(0.2);
        e.post(&mut buf, a, Obs::default());
        assert_eq!(e.acc_ms, 0.0, "disabled branch drains");
        e.boot(true);
        e.tick(0.2);
        e.post(&mut buf, a, on());
        assert_eq!(e.acc_ms, 0.0, "starting frame drains");
        assert!(e.is_active());
        e.tick(0.05);
        e.post(&mut buf, a, on());
        assert!(e.acc_ms < 1.0);
    }
}
