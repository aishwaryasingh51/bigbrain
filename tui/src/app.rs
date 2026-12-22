//! App state, input handling and the sample data behind the three screens.

use crate::approval::{ApprovalJob, ApprovalResult, ApprovalState, BarAction, KeyUse};
use crate::brain::{BrainMode, BrainState, Limb, Pool, RenderCaps, Spark, SparkDir};
use crate::composer::{Composer, Popup, PopupKind};
use crate::input::InputBuf;
use crate::motion::{self, ease_in_out_cubic, ease_out_cubic, in_flight, progress};
use crate::peek::{PEEK_PAGE, PeekJob, PeekResult, PeekState};
use crate::slash;
use crate::telemetry::answer::{AnswerDoc, load_answer};
use crate::telemetry::{Envelope, Event, Half, reducer::Reducer, sanitize_summary};
use crate::theme::ColorTier;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Longest chat message accepted in the input box (chars).
pub const INPUT_MAX_CHARS: usize = crate::input::MAX_CHARS;
/// Reveal speed of a new answer (characters per second)...
pub const REVEAL_CPS: f64 = 200.0;
/// ...but the whole reveal never takes longer than this (seconds).
pub const REVEAL_MAX_SECS: f64 = 2.5;
/// Lines moved by PgUp / PgDn.
pub const SCROLL_PAGE: usize = 10;
/// Rows per mouse wheel notch.
pub const WHEEL_ROWS: usize = 3;
/// How long a first `^c` / `^q` waits for its confirming press.
const QUIT_PRESS: Duration = Duration::from_secs(3);
/// Viewport height hint for Peek scroll steps when the terminal height is unknown.
const PEEK_VIEW_HINT: u16 = 24;
/// Tension while a live disagreement is open (Thinking).
pub const TENSION_LIVE: f32 = 0.85;
/// Residual tension after an answer that carried disagreements.
pub const TENSION_RESIDUAL: f32 = 0.35;
/// Residual tension while the disagreement panel is expanded.
pub const TENSION_EXPANDED: f32 = 0.65;

/// One exchange in the chat: what the user asked and the joint answer, once delivered.
#[derive(Clone, Debug)]
pub struct Turn {
    pub prompt: String,
    pub answer: Option<AnswerDoc>,
    pub sent_ms: u64,
    /// Whether this turn's disagreement panel is expanded.
    pub expanded: bool,
}

/// A message waiting to be sent to the relay (drained by the event loop).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// Matches the send to its result (`on_send_done`); 0 for raw commands.
    pub id: u64,
    pub text: String,
    /// Sent while the halves were already thinking (Alt+Enter, steer now).
    pub steer: bool,
    /// Where it goes.
    pub dest: Dest,
}

/// A relay message sent but not yet confirmed: what to put back if it fails.
#[derive(Clone, Debug)]
struct InFlight {
    id: u64,
    text: String,
    sent_ms: u64,
    from_queue: bool,
}

/// Where an outgoing message is delivered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dest {
    /// The relay (Opus) with the Big Brain footer: a normal chat message.
    #[default]
    Relay,
    /// One half's pane, exactly as typed (slash commands).
    Raw(Half),
}

/// Where chat messages go and where answers are read from.
#[derive(Clone, Debug)]
pub struct ChatCfg {
    pub session: String,
    pub spool_dir: PathBuf,
    /// `--relay`: terminal id overriding discovery.
    pub relay: Option<String>,
}

/// Shortest gap between two frames (about 60 fps), also the animation frame time.
pub const MIN_FRAME: Duration = Duration::from_millis(16);
/// Frame time when nothing moves but the brain still breathes (about 30 fps).
pub const CALM_FRAME: Duration = Duration::from_millis(33);
/// How often a change-only live view looks for changes when nothing moves.
pub const WATCH_POLL: Duration = Duration::from_secs(1);
/// How often a change-only live view looks while telemetry motion is live.
pub const STATIC_POLL: Duration = Duration::from_millis(125);

/// Should the loop draw now? `dirty`: state changed since the last draw.
/// `motion`: an animation is live. `change_only`: reduced motion, `--static`
/// or paused, so only changes redraw. `since`: time since the last draw
/// (`Duration::MAX` before the first). Never faster than [`MIN_FRAME`].
pub fn should_redraw(dirty: bool, motion: bool, change_only: bool, since: Duration) -> bool {
    if since < MIN_FRAME {
        return false;
    }
    if dirty {
        return true;
    }
    if change_only {
        return false;
    }
    since >= if motion { MIN_FRAME } else { CALM_FRAME }
}

/// How long the loop may sleep before it must look again: `Some(d)` is the
/// time to the next deadline, `None` blocks until an event arrives.
/// `live`: telemetry is attached, so time itself can change what is shown.
pub fn next_deadline(
    dirty: bool,
    motion: bool,
    change_only: bool,
    live: bool,
    since: Duration,
) -> Option<Duration> {
    let min_wait = MIN_FRAME.saturating_sub(since);
    if dirty {
        return Some(min_wait);
    }
    if change_only {
        return live.then_some(if motion { STATIC_POLL } else { WATCH_POLL });
    }
    let target = if motion { MIN_FRAME } else { CALM_FRAME };
    Some(target.saturating_sub(since).max(min_wait))
}

/// Motion timings (ms).
pub const CORTEX_MS: u64 = 420;
pub const SCREEN_IN_THINKING_MS: u64 = 240;
pub const SCREEN_IN_ANSWERING_MS: u64 = 420;
pub const SEND_PULSE_MS: u64 = 500;
pub const BORDER_SWEEP_MS: u64 = 420;
pub const EXPAND_MS: u64 = 220;
pub const CHIP_GLOW_MS: u64 = 380;
pub const WING_IN_MS: u64 = 220;
/// Period of the spinner and cursor pulse (seconds of app time).
pub const CURSOR_PULSE_SECS: f32 = 1.2;

/// Every animated value at one instant (see [`App::motion`]). Settled values
/// (no transition running, or reduced motion): `cortex` = target (1 hero,
/// 0 compact), `screen_in` 1, `send_pulse` 0, `border_sweep` 1, `expand`
/// = 1 if open else 0, `chip_glow` 1, `wing_in` [1, 1].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// 0 = Compact .. 1 = Hero, eased (ease-in-out cubic).
    pub cortex: f32,
    /// 0..1 entrance progress of the current screen (ease-out).
    pub screen_in: f32,
    /// The screen we came from (meaningful while `screen_in < 1`).
    pub prev_screen: Screen,
    /// 0..1 linear wake-ripple progress after Enter; 0 when idle.
    pub send_pulse: f32,
    /// 0..1 linear border-sweep progress after Enter; 1 when finished.
    pub border_sweep: f32,
    /// 0..1 eased Tab panel (ease-out both ways).
    pub expand: f32,
    /// 0..1 linear chip arrival pulse progress; 1 when finished.
    pub chip_glow: f32,
    /// Per-half (Opus, Neon) headline crossfade progress, ease-out, 1 = settled.
    pub wing_in: [f32; 2],
}

/// Start timestamps behind [`Motion`]; all values derive from these and `now`.
#[derive(Clone, Debug)]
struct MotionState {
    cortex_from: f32,
    cortex_to: f32,
    cortex_start: Option<u64>,
    screen_start: Option<u64>,
    prev_screen: Screen,
    send_start: Option<u64>,
    chip_start: Option<u64>,
    expand_from: f32,
    expand_to: f32,
    expand_start: Option<u64>,
    wing_head: [String; 2],
    wing_prev: [String; 2],
    wing_start: [Option<u64>; 2],
}

impl MotionState {
    fn new(screen: Screen) -> Self {
        let hero = if screen == Screen::Answering {
            0.0
        } else {
            1.0
        };
        Self {
            cortex_from: hero,
            cortex_to: hero,
            cortex_start: None,
            screen_start: None,
            prev_screen: screen,
            send_start: None,
            chip_start: None,
            expand_from: 0.0,
            expand_to: 0.0,
            expand_start: None,
            wing_head: [String::new(), String::new()],
            wing_prev: [String::new(), String::new()],
            wing_start: [None, None],
        }
    }
}

fn half_idx(h: Half) -> usize {
    match h {
        Half::Opus => 0,
        Half::Neon => 1,
    }
}

/// Spinner glyph `◐◓◑◒` (ASCII `| / - \`) for app time `t`; the first frame
/// when `animated` is false.
pub fn spinner_glyph(t: f32, animated: bool, ascii: bool) -> &'static str {
    const U: [&str; 4] = ["◐", "◓", "◑", "◒"];
    const A: [&str; 4] = ["|", "/", "-", "\\"];
    let i = if animated && t.is_finite() {
        (t.max(0.0) * 6.0) as usize % 4
    } else {
        0
    };
    if ascii { A[i] } else { U[i] }
}

/// Cursor pulse `0..1` on a ~1.2s sine of app time (0 when `animated` is false).
pub fn cursor_pulse(t: f32, animated: bool) -> f32 {
    if !animated || !t.is_finite() {
        return 0.0;
    }
    (t * std::f32::consts::TAU / CURSOR_PULSE_SECS).sin() * 0.5 + 0.5
}

pub const DEMO_PROMPT: &str = "Design the Big Brain TUI architecture and verify ToS for both CLIs";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Idle,
    Thinking,
    Answering,
}

/// How the TUI leaves: `Detach` keeps the session running (exit code 0),
/// `Teardown` also ends it (exit code 42).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitMode {
    Detach,
    Teardown,
}

impl ExitMode {
    pub fn code(self) -> i32 {
        match self {
            Self::Detach => 0,
            Self::Teardown => 42,
        }
    }
}

/// Window in which a second Shift+Q confirms teardown.
pub const QUIT_CONFIRM: Duration = Duration::from_secs(4);
/// A second Shift+Q sooner than this is key bounce and is ignored.
pub const QUIT_DEBOUNCE: Duration = Duration::from_millis(300);
pub const EXIT_FADE_DETACH: Duration = Duration::from_millis(160);
pub const EXIT_FADE_TEARDOWN: Duration = Duration::from_millis(220);

/// Clickable approval bar buttons from the last draw. `seq` and `cmd_hash`
/// pin the click to the approval that was on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarHits {
    pub seq: u64,
    pub cmd_hash: u64,
    pub approve: Rect,
    pub deny: Rect,
    pub peek: Rect,
}

/// What the last frame learned about the screen: the transcript viewport,
/// the chat box and the approval buttons. Written while drawing (through
/// `&App`, hence the `Cell`), read when scrolling and clicking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiLayout {
    /// Rows of the answer card (the part under the chat box or approval bar
    /// is not visible: see [`UiLayout::visible`]).
    pub view: u16,
    /// The answer thread was drawn this frame (Answering screen with an answer).
    pub thread_drawn: bool,
    /// Rows of answer text in all.
    pub total: usize,
    /// The answer card (zero-size when no answer is shown).
    pub card: Rect,
    /// The chat box including its border.
    pub chat: Rect,
    /// The text area of the chat box.
    pub input_text: Rect,
    /// Top row of what is docked at the bottom (chat box, approval bar).
    pub dock_top: Option<u16>,
    pub bar: Option<BarHits>,
    /// The queue / stop strip above the chat box (zero-size when hidden).
    pub strip: Rect,
    /// The Stop button inside the strip.
    pub stop: Rect,
    /// Queued messages drawn in the strip, one per row under its first row.
    pub strip_items: u16,
    /// The popup menu (slash commands, `@` files); zero-size when hidden.
    pub popup: Rect,
}

impl UiLayout {
    /// Rows of the answer card really on screen: the card minus whatever the
    /// chat box and approval bar cover (at least one while there is a card).
    pub fn visible(&self) -> usize {
        let bottom = self.card.bottom().min(self.dock_top.unwrap_or(u16::MAX));
        let rows = usize::from(bottom.saturating_sub(self.card.y)).min(usize::from(self.view));
        if self.view == 0 { 0 } else { rows.max(1) }
    }

    pub fn max_scroll(&self) -> usize {
        self.total.saturating_sub(self.visible())
    }
}

#[derive(Clone, Debug)]
pub struct App {
    pub screen: Screen,
    pub t: f32,
    pub paused: bool,
    /// False for `--static` / reduced motion: draw on events only.
    pub animate: bool,
    pub ascii: bool,
    pub tier: ColorTier,
    /// `^b` flips the default cortex size for the current screen.
    pub cortex_toggled: bool,
    /// Disagreement panel expanded (Answering).
    pub expanded: bool,
    pub quit: bool,
    /// How to leave once `quit` is set (default Detach).
    pub exit_mode: ExitMode,
    /// Shift+Q pressed while blurred; a second one within the window tears down.
    pub quit_armed_at: Option<Instant>,
    /// Exit fade in progress: the mode and when it began.
    pub exiting: Option<(ExitMode, Instant)>,
    /// Live telemetry (`--watch`); `None` keeps the sample demo data.
    pub live: Option<Reducer>,
    /// With live telemetry: pick Thinking/Idle from activity until a screen key is pressed.
    pub auto_screen: bool,
    /// Chat target (`--watch` with a session); `None` means no sending.
    pub chat: Option<ChatCfg>,
    /// Pending approvals (the inline bar above the chat box).
    pub approvals: ApprovalState,
    /// Sound cue tracker; `None` unless sound is on.
    cues: Option<crate::sound::CueTracker>,
    /// Peek asked for this half's pane. Kept for compatibility alongside
    /// [`App::peek_jobs`].
    pub peek_request: Option<Half>,
    /// In-TUI Peek overlay state (`^p`).
    pub peek: PeekState,
    peek_jobs: Vec<PeekJob>,
    input: InputBuf,
    input_focused: bool,
    /// The box was left on purpose (Esc on an empty box): single-key shortcuts
    /// (`c`, `x`, `?`, `Q Q`) act. Otherwise, in a chat, typing refocuses the box.
    blur_shortcuts: bool,
    /// A paste was cut at the character limit; the note stays until the box is
    /// sent or emptied.
    paste_trimmed: bool,
    /// `^c` / `^q` pressed once and waiting for the confirming press.
    quit_pending: Option<(char, Instant)>,
    /// One-line notice for the input box (e.g. a paste was trimmed); cleared by the next key.
    input_note: Option<&'static str>,
    /// Counter for `[Image #N]` attachment chips.
    next_image_seq: usize,
    /// Queued background clipboard/image-conversion jobs.
    attachment_jobs: Vec<crate::attachments::AttachmentJob>,
    /// `?` help overlay open.
    help_open: bool,
    /// Where things were drawn last frame (see [`UiLayout`]).
    ui: Cell<UiLayout>,
    /// Per-turn disagreement chip hitboxes recorded during the last draw.
    chip_hits: std::cell::RefCell<Vec<(usize, Rect)>>,
    /// Hitbox of the `↓ new answer` pill recorded during the last draw.
    new_pill: Cell<Rect>,
    /// Bottom-most answered turn visible in the viewport during the last draw.
    visible_copy_turn: Cell<Option<usize>>,
    /// Whether the transcript stays pinned to the bottom as new content arrives.
    follow: bool,
    /// A newer answer arrived while scrolled up (`!follow`).
    new_below: bool,
    send_error: Option<String>,
    outbox: Vec<Outgoing>,
    /// Relay sends whose result has not come back yet.
    inflight: Vec<InFlight>,
    next_send_id: u64,
    /// The message being sent came out of the queue (see `send_message`).
    from_queue: bool,
    /// Popup menu, message queue and interrupt timer (see `composer.rs`).
    pub cx: Composer,
    turns: Vec<Turn>,
    /// Rows scrolled down over the stacked transcript (`usize::MAX` = bottom).
    scroll: usize,
    reveal_start_ms: Option<u64>,
    reveal_skipped: bool,
    answer_chars: usize,
    mo: MotionState,
    /// Polish transitions (see `fx.rs`); idle unless motion is on.
    pub fx: crate::fx::FxHandle,
    /// Monotonic time of the key being handled (for the quit timers).
    now: Instant,
}

impl App {
    pub fn new(screen: Screen, t: f32, animate: bool, ascii: bool, tier: ColorTier) -> Self {
        Self {
            screen,
            t,
            paused: false,
            animate,
            ascii,
            tier,
            cortex_toggled: false,
            expanded: false,
            quit: false,
            exit_mode: ExitMode::Detach,
            quit_armed_at: None,
            exiting: None,
            live: None,
            auto_screen: false,
            chat: None,
            approvals: ApprovalState::new(),
            cues: None,
            peek_request: None,
            peek: PeekState::new(),
            peek_jobs: Vec::new(),
            input: InputBuf::new(),
            input_focused: false,
            blur_shortcuts: false,
            paste_trimmed: false,
            quit_pending: None,
            input_note: None,
            next_image_seq: 1,
            attachment_jobs: Vec::new(),
            help_open: false,
            ui: Cell::new(UiLayout::default()),
            chip_hits: std::cell::RefCell::new(Vec::new()),
            new_pill: Cell::new(Rect::default()),
            visible_copy_turn: Cell::new(None),
            follow: true,
            new_below: false,
            send_error: None,
            outbox: Vec::new(),
            inflight: Vec::new(),
            next_send_id: 1,
            from_queue: false,
            cx: Composer::default(),
            turns: Vec::new(),
            scroll: 0,
            reveal_start_ms: None,
            reveal_skipped: false,
            answer_chars: 0,
            mo: MotionState::new(screen),
            fx: Default::default(),
            now: Instant::now(),
        }
    }

    /// Enable chat for `cfg`: the input box takes focus, so printable keys type.
    pub fn with_chat(mut self, cfg: ChatCfg) -> Self {
        self.approvals =
            std::mem::take(&mut self.approvals).with_audit(&cfg.spool_dir, &cfg.session);
        self.chat = Some(cfg);
        self.input_focused = true;
        self
    }

    /// Switch to live telemetry driven by `reducer`.
    pub fn with_live(mut self, reducer: Reducer) -> Self {
        self.live = Some(reducer);
        self.auto_screen = true;
        self.sync_live(crate::telemetry::now_ms());
        self
    }

    /// Advance the live reducer's clock and, while on auto, choose the screen:
    /// Thinking when any half is working, otherwise Idle.
    pub fn sync_live(&mut self, now_ms: u64) {
        self.approvals.tick(now_ms);
        let has_answer = self.current_answer().is_some();
        let Some(r) = self.live.as_mut() else { return };
        r.tick(now_ms);
        if self.auto_screen {
            // A delivered answer stays on screen until the next prompt, however
            // busy the halves stay afterwards.
            let want = if r.answered() && has_answer {
                Screen::Answering
            } else if r.any_working() {
                Screen::Thinking
            } else if r.answered() {
                Screen::Answering
            } else {
                Screen::Idle
            };
            if want != self.screen {
                self.set_screen(want, now_ms);
            }
        }
        self.track_wings(now_ms);
        self.pump_queue(now_ms);
    }

    /// Live wing text `(line1, line2)` for a half, if telemetry is attached.
    pub fn live_wing(&self, half: Half) -> Option<(String, String)> {
        let (l1, l2) = self.live.as_ref()?.wing_lines(half);
        // The approval bar already shows the command: a clipped copy in the wing
        // ("needs approval: r...") only repeats it.
        if self.approvals.head().is_some()
            && let Some(i) = l1.find("needs approval:")
        {
            return Some((l1[..i + "needs approval".len()].to_string(), l2));
        }
        Some((l1, l2))
    }

    /// True when a wing's second line is an honest-state warning (amber).
    pub fn wing_amber(&self, half: Half) -> bool {
        self.live.as_ref().is_some_and(|r| r.wing_amber(half))
    }

    /// True while a Claude stand-in covers for Neon (live telemetry only).
    pub fn stand_in(&self) -> bool {
        self.live.as_ref().is_some_and(Reducer::stand_in)
    }

    /// Text for the pinned prompt strip: the demo prompt, or in watch mode the
    /// reducer's last real prompt (or a quiet placeholder).
    pub fn prompt_text(&self) -> String {
        match &self.live {
            None => DEMO_PROMPT.to_string(),
            Some(r) => crate::telemetry::footer::clean_prompt(
                r.last_prompt().unwrap_or("watching Big Brain…"),
            ),
        }
    }

    /// Footer limb count text; `None` in demo mode.
    pub fn limb_text(&self) -> Option<String> {
        self.live.as_ref().map(|r| match r.limb_count() {
            0 => "no limbs".to_string(),
            1 => "1 limb".to_string(),
            n => format!("{n} limbs"),
        })
    }

    /// Whether the loop should keep ticking.
    pub fn animating(&self) -> bool {
        self.animate && !self.paused
    }

    /// Only changes redraw (`--static`, reduced motion or paused).
    pub fn change_only(&self) -> bool {
        !self.animating()
    }

    /// An animation is live right now (so the loop runs at full frame rate).
    pub fn motion_live(&self) -> bool {
        self.motion_live_at(crate::telemetry::now_ms())
    }

    /// [`App::motion_live`] at an explicit clock. Includes every in-flight transition.
    pub fn motion_live_at(&self, now_ms: u64) -> bool {
        let base = match &self.live {
            Some(r) => r.motion_live(),
            None => self.screen == Screen::Thinking,
        };
        base || self.reveal_in_progress(now_ms)
            || self.transition_in_flight(now_ms)
            || self.fx.is_active()
    }

    /// Polish transitions may run: motion is on and the terminal is TrueColor.
    pub fn fx_enabled(&self) -> bool {
        self.animating() && self.tier == ColorTier::TrueColor
    }

    /// Any easing transition still moving (never under reduced motion).
    pub fn transition_in_flight(&self, now_ms: u64) -> bool {
        if !self.animating() {
            return false;
        }
        let m = &self.mo;
        in_flight(m.cortex_start, CORTEX_MS, now_ms)
            || in_flight(m.screen_start, self.screen_in_ms(), now_ms)
            || in_flight(m.send_start, SEND_PULSE_MS.max(BORDER_SWEEP_MS), now_ms)
            || in_flight(m.expand_start, EXPAND_MS, now_ms)
            || in_flight(m.chip_start, CHIP_GLOW_MS, now_ms)
            || self.approvals.in_flight(now_ms)
            || m.wing_start
                .iter()
                .any(|s| in_flight(*s, WING_IN_MS, now_ms))
    }

    fn screen_in_ms(&self) -> u64 {
        if self.screen == Screen::Answering {
            SCREEN_IN_ANSWERING_MS
        } else {
            SCREEN_IN_THINKING_MS
        }
    }

    fn hero_target(&self) -> bool {
        (self.screen != Screen::Answering) ^ self.cortex_toggled
    }

    fn cortex_at(&self, now_ms: u64) -> f32 {
        let m = &self.mo;
        match m.cortex_start {
            Some(s) if self.animating() => motion::lerp(
                m.cortex_from,
                m.cortex_to,
                ease_in_out_cubic(progress(s, CORTEX_MS, now_ms)),
            ),
            _ => m.cortex_to,
        }
    }

    /// Start a morph from the current value if the Hero/Compact target changed.
    fn retarget_cortex(&mut self, now_ms: u64) {
        let to = if self.hero_target() { 1.0 } else { 0.0 };
        if (to - self.mo.cortex_to).abs() > f32::EPSILON {
            self.mo.cortex_from = self.cortex_at(now_ms);
            self.mo.cortex_to = to;
            self.mo.cortex_start = Some(now_ms);
        }
    }

    fn expand_at(&self, now_ms: u64) -> f32 {
        let m = &self.mo;
        let to = if self.expanded { 1.0 } else { 0.0 };
        match m.expand_start {
            Some(s) if self.animating() && (m.expand_to - to).abs() < 0.5 => motion::lerp(
                m.expand_from,
                to,
                ease_out_cubic(progress(s, EXPAND_MS, now_ms)),
            ),
            _ => to,
        }
    }

    /// Open or close the Tab panel, animating from wherever it is now.
    fn set_expanded(&mut self, open: bool, now_ms: u64) {
        if open != self.expanded {
            self.mo.expand_from = self.expand_at(now_ms);
            self.mo.expand_to = if open { 1.0 } else { 0.0 };
            self.mo.expand_start = Some(now_ms);
            self.expanded = open;
        }
    }

    /// Restart a half's headline crossfade when its text changed.
    fn track_wings(&mut self, now_ms: u64) {
        for half in [Half::Opus, Half::Neon] {
            let Some((head, _)) = self.live_wing(half) else {
                continue;
            };
            let i = half_idx(half);
            if head != self.mo.wing_head[i] {
                if !self.mo.wing_head[i].is_empty() {
                    self.mo.wing_prev[i] = std::mem::take(&mut self.mo.wing_head[i]);
                    self.mo.wing_start[i] = Some(now_ms);
                }
                self.mo.wing_head[i] = head;
            }
        }
    }

    /// The headline a half showed before its current one (for the crossfade).
    pub fn wing_prev(&self, half: Half) -> &str {
        &self.mo.wing_prev[half_idx(half)]
    }

    /// Every animated value at `now_ms`; pure and deterministic.
    pub fn motion(&self, now_ms: u64) -> Motion {
        let m = &self.mo;
        let settled = Motion {
            cortex: self.cortex_at(now_ms),
            screen_in: 1.0,
            prev_screen: m.prev_screen,
            send_pulse: 0.0,
            border_sweep: 1.0,
            expand: self.expand_at(now_ms),
            chip_glow: 1.0,
            wing_in: [1.0, 1.0],
        };
        if !self.animating() {
            return settled;
        }
        let p = |s: Option<u64>, d: u64| s.map_or(1.0, |s| progress(s, d, now_ms));
        let send = p(m.send_start, SEND_PULSE_MS);
        Motion {
            screen_in: ease_out_cubic(p(m.screen_start, self.screen_in_ms())),
            send_pulse: if m.send_start.is_some() && send < 1.0 {
                send
            } else {
                0.0
            },
            border_sweep: p(m.send_start, BORDER_SWEEP_MS),
            chip_glow: p(m.chip_start, CHIP_GLOW_MS),
            wing_in: [
                ease_out_cubic(p(m.wing_start[0], WING_IN_MS)),
                ease_out_cubic(p(m.wing_start[1], WING_IN_MS)),
            ],
            ..settled
        }
    }

    /// [`App::motion`] at the wall clock.
    pub fn motion_now(&self) -> Motion {
        self.motion(crate::telemetry::now_ms())
    }

    /// Hash of what is on screen (screen choice plus the reducer's view), for
    /// change-only redraws.
    pub fn epoch(&self) -> u64 {
        let live = self.live.as_ref().map_or(0, Reducer::visual_epoch);
        let exp_bits = self.turns.iter().enumerate().fold(0u64, |acc, (i, t)| {
            acc ^ (u64::from(t.expanded) << (i % 32))
        });
        live ^ ((self.screen as u64 + 1) << 56)
            ^ (u64::from(self.cortex_toggled) << 55)
            ^ (u64::from(self.expanded) << 54)
            ^ (u64::from(self.input_focused) << 53)
            ^ ((self.turns.len() as u64) << 32)
            ^ ((self.scroll as u64) << 16)
            ^ (self.input.len() as u64 ^ ((self.input.cursor() as u64) << 8))
            ^ (u64::from(self.help_open) << 52)
            ^ (u64::from(self.new_below) << 51)
            ^ (u64::from(self.input_note().is_some()) << 50)
            ^ (u64::from(self.follow) << 49)
            ^ exp_bits
            ^ u64::from(self.send_error.is_some())
            ^ (self.approvals.epoch(crate::telemetry::now_ms()) << 20)
            ^ self.peek.epoch().rotate_left(7)
    }

    pub fn advance(&mut self, dt: f32) {
        self.t += dt;
        self.fx.tick(dt);
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        self.on_key_at(key, crate::telemetry::now_ms());
    }

    /// Leave with `mode`. `instant` (reduce motion, `--static`, Ctrl+C) skips the fade.
    pub fn request_exit(&mut self, mode: ExitMode, instant: bool, now: Instant) {
        if self.exiting.is_some() || self.quit {
            return;
        }
        self.quit_armed_at = None;
        if instant || !self.animate {
            self.exit_mode = mode;
            self.quit = true;
        } else {
            self.exiting = Some((mode, now));
        }
    }

    /// Advance the quit timers: expire the armed window, finish the exit fade.
    pub fn tick_exit(&mut self, now: Instant) {
        if self.quit_confirm_progress(now).is_none() {
            self.quit_armed_at = None;
        }
        if let Some((mode, at)) = self.exiting {
            let dur = match mode {
                ExitMode::Detach => EXIT_FADE_DETACH,
                ExitMode::Teardown => EXIT_FADE_TEARDOWN,
            };
            if now.saturating_duration_since(at) >= dur {
                self.exit_mode = mode;
                self.quit = true;
            }
        }
    }

    /// True while a quit timer needs the loop to keep ticking.
    pub fn exit_timers_live(&self) -> bool {
        self.quit_armed_at.is_some() || self.exiting.is_some()
    }

    /// Fraction of the 4s confirm window remaining (1.0 down to 0.0); `None` if not armed.
    pub fn quit_confirm_progress(&self, now: Instant) -> Option<f32> {
        let at = self.quit_armed_at?;
        let el = now.saturating_duration_since(at);
        if el >= QUIT_CONFIRM {
            return None;
        }
        Some(1.0 - el.as_secs_f32() / QUIT_CONFIRM.as_secs_f32())
    }

    /// Exit fade progress 0..1; `None` if not exiting.
    pub fn exit_fade(&self, now: Instant) -> Option<(ExitMode, f32)> {
        let (mode, at) = self.exiting?;
        let dur = match mode {
            ExitMode::Detach => EXIT_FADE_DETACH,
            ExitMode::Teardown => EXIT_FADE_TEARDOWN,
        };
        let p = now.saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32();
        Some((mode, p.clamp(0.0, 1.0)))
    }

    /// Handle one key press at time `now_ms` (the time matters for the answer reveal).
    pub fn on_key_at(&mut self, key: KeyEvent, now_ms: u64) {
        self.on_key_when(key, now_ms, Instant::now());
    }

    /// [`App::on_key_at`] with an explicit monotonic clock for the quit timers.
    pub fn on_key_when(&mut self, key: KeyEvent, now_ms: u64, now: Instant) {
        if key.kind == KeyEventKind::Release || self.exiting.is_some() || self.quit {
            return;
        }
        // Any key but q/Q disarms the Shift+Q confirm (Esc still falls through
        // so it can start the approvals chord). Expired windows are cleared too.
        if self.quit_confirm_progress(now).is_none()
            || !matches!(key.code, KeyCode::Char('q' | 'Q'))
            || key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.quit_armed_at = None;
        }
        self.now = now;
        self.input_note = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        // A pending ^c / ^q is forgotten by any other key.
        if !(ctrl && matches!(key.code, KeyCode::Char('c' | 'q'))) {
            self.quit_pending = None;
        }
        // Quit and the cortex toggle work whatever has focus.
        match key.code {
            KeyCode::Char(k @ ('c' | 'q')) if ctrl => {
                self.on_ctrl_quit(k, now_ms, now);
                return;
            }
            KeyCode::Char('b') if ctrl => {
                self.cortex_toggled = !self.cortex_toggled;
                self.retarget_cortex(now_ms);
                return;
            }
            KeyCode::Char('p') if ctrl => {
                self.toggle_peek(now_ms);
                return;
            }
            _ => {}
        }
        if self.peek.open {
            self.on_peek_key(key, now_ms);
            return;
        }
        // The help overlay swallows the key that closes it.
        if self.help_open {
            self.help_open = false;
            return;
        }
        // Esc twice within a second while the halves work: interrupt them both
        // (never quits, never leaves the box). Not while an approval waits: there
        // Esc has its own job. An Esc that closes a menu never counts.
        if key.code == KeyCode::Esc && !ctrl && !alt {
            if self.input_focused && self.popup().is_some() {
                self.cx.forget_esc();
            } else if self.brains_working() && self.approvals.head().is_none() {
                if self.cx.esc_pressed(now) {
                    self.interrupt(now_ms);
                } else {
                    self.cx.set_brief_notice("Esc again to stop", now_ms, 1200);
                }
                return;
            } else {
                self.cx.forget_esc();
            }
        }
        // Approvals: Alt+A/D/P always; Esc focuses the bar, then plain a/d/p.
        // Typing in the chat box can never answer one.
        match self.approvals.on_key(&key, self.input_focused, now_ms) {
            KeyUse::Ignored => {}
            use_ => {
                match use_ {
                    KeyUse::ConsumedBlur => {
                        self.input_focused = false;
                        self.blur_shortcuts = false;
                    }
                    KeyUse::ConsumedFocusInput => self.input_focused = true,
                    _ => {}
                }
                if let Some(h) = self.approvals.take_peek_request() {
                    self.request_peek(h, now_ms);
                }
                return;
            }
        }
        // Any key skips a reveal in progress; Esc does only that.
        if self.reveal_in_progress(now_ms) {
            self.reveal_skipped = true;
            if key.code == KeyCode::Esc {
                return;
            }
        }
        match key.code {
            KeyCode::PageUp => self.scroll_by(-(self.page() as isize), now_ms),
            KeyCode::PageDown => self.scroll_by(self.page() as isize, now_ms),
            // An open menu takes Tab first; the split only toggles when there is one.
            KeyCode::Tab
                if self.screen == Screen::Answering
                    && !(self.input_focused && self.popup().is_some())
                    && self.has_disagreements() =>
            {
                self.toggle_disagreement(now_ms);
            }
            _ if self.input_focused => self.on_input_key(key, ctrl, alt, now_ms),
            _ => self.on_global_key(key, now_ms),
        }
    }

    /// Keys while the chat box has focus: everything printable is text.
    fn on_input_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool, now_ms: u64) {
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let word = ctrl || alt;
        if !ctrl && !alt && self.on_popup_key(key.code) {
            return;
        }
        if !matches!(key.code, KeyCode::Up | KeyCode::Down) {
            self.cx.sel = 0;
        }
        match key.code {
            KeyCode::Esc => {
                self.input_focused = false;
                self.blur_shortcuts = self.chat.is_some() && self.input.is_empty();
            }
            // Alt+Enter while the halves work: steer now. Idle: a newline, as ever.
            KeyCode::Enter if alt && self.brains_working() => self.submit(now_ms, true),
            KeyCode::Enter => {
                if alt || shift || self.backslash_newline() {
                    self.type_char('\n');
                } else if self.input.is_empty() && self.cx.paused && !self.cx.queue.is_empty() {
                    self.cx.paused = false;
                    self.cx.set_notice("queue resumed", now_ms);
                    self.pump_queue(now_ms);
                } else {
                    self.submit(now_ms, false);
                }
            }
            // ^s: steer now without needing Option-as-Alt (macOS).
            KeyCode::Char('s') if ctrl && self.brains_working() => self.submit(now_ms, true),
            KeyCode::Char('x') if ctrl => self.unqueue_last(),
            KeyCode::Char('j') if ctrl => self.type_char('\n'),
            KeyCode::Char('a') if ctrl => self.input.home(),
            KeyCode::Char('e') if ctrl => self.input.end(),
            KeyCode::Char('u') if ctrl => self.input.clear(),
            KeyCode::Char('w') if ctrl => self.input.delete_word_back(),
            KeyCode::Char('k') if ctrl => self.input.kill_to_end(),
            KeyCode::Char('v') if ctrl => self.paste_image(),
            // Option+arrows arrive as Alt+b / Alt+f in many macOS terminals.
            KeyCode::Char('b') if alt && !ctrl => self.input.word_left(),
            KeyCode::Char('f') if alt && !ctrl => self.input.word_right(),
            KeyCode::Char(c) if !ctrl && !alt => self.type_char(c),
            KeyCode::Backspace if word => self.input.delete_word_back(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Left if word => self.input.word_left(),
            KeyCode::Right if word => self.input.word_right(),
            KeyCode::Left => self.input.left(),
            KeyCode::Right => self.input.right(),
            KeyCode::Home if self.input.is_empty() => self.jump_top(),
            KeyCode::End if self.input.is_empty() => self.jump_bottom(),
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Up => {
                let w = self.input_width();
                if !self.input.move_up(w) && !self.input.recall_older() && self.input.is_empty() {
                    self.scroll_by(-1, now_ms);
                }
            }
            KeyCode::Down => {
                let w = self.input_width();
                if !self.input.move_down(w) && !self.input.recall_newer() && self.input.is_empty() {
                    self.scroll_by(1, now_ms);
                }
            }
            _ => {}
        }
    }

    /// Keys while the chat box is blurred. In a chat, typing never gets lost:
    /// any printable key (and Backspace/Delete/Left/Right) refocuses the box and
    /// acts there. The few single-key shortcuts (`c` copy, `x` unqueue, `?` help,
    /// `i`, `Q Q`) only act after a deliberate Esc on an empty box. The demo-only
    /// keys (`q`, `1 2 3`, Space) exist only without live data.
    fn on_global_key(&mut self, key: KeyEvent, now_ms: u64) {
        let chat = self.chat.is_some();
        let live = self.live.is_some();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shortcuts = self.shortcuts_active();
        if chat && !ctrl && !alt {
            let is_shortcut = shortcuts
                && matches!(
                    key.code,
                    KeyCode::Char('c' | 'x' | '?' | 'i' | 'Q') | KeyCode::Enter
                );
            let typing = matches!(
                key.code,
                KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete | KeyCode::Left
            ) || key.code == KeyCode::Right;
            if typing && !is_shortcut {
                self.input_focused = true;
                self.blur_shortcuts = false;
                self.on_input_key(key, ctrl, alt, now_ms);
                return;
            }
        }
        match key.code {
            KeyCode::Char('Q') if shortcuts => self.on_shift_q(),
            KeyCode::Char('q') if shortcuts && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.on_shift_q()
            }
            KeyCode::Char('q') if !chat => self.request_exit(ExitMode::Detach, false, self.now),
            KeyCode::Char('1') if !live => self.manual_screen(Screen::Idle, now_ms),
            KeyCode::Char('2') if !live => self.manual_screen(Screen::Thinking, now_ms),
            KeyCode::Char('3') if !live => self.manual_screen(Screen::Answering, now_ms),
            KeyCode::Char(' ') if !live => self.paused = !self.paused,
            KeyCode::Char('?') if shortcuts => self.help_open = true,
            KeyCode::Enter | KeyCode::Char('i') if shortcuts => {
                self.input_focused = true;
                self.blur_shortcuts = false;
            }
            KeyCode::Char('x') if shortcuts => self.unqueue_last(),
            KeyCode::Char('c') if shortcuts => self.copy_viewed(now_ms),
            KeyCode::Up => self.scroll_by(-1, now_ms),
            KeyCode::Down => self.scroll_by(1, now_ms),
            KeyCode::Home => self.jump_top(),
            KeyCode::End => self.jump_bottom(),
            _ => {}
        }
    }

    /// `^c` / `^q`. In a chat they never throw work away by surprise: `^c` clears
    /// a draft (Up brings it back), else stops a working pair, else needs a second
    /// press; `^q` with a draft needs a second press, otherwise quits.
    fn on_ctrl_quit(&mut self, k: char, now_ms: u64, now: Instant) {
        let confirmed = self
            .quit_pending
            .is_some_and(|(p, at)| p == k && now.saturating_duration_since(at) <= QUIT_PRESS);
        self.quit_pending = None;
        if self.chat.is_none() || confirmed {
            self.request_exit(ExitMode::Detach, k == 'c', now);
            return;
        }
        if k == 'c' {
            if !self.input.is_empty() {
                let text = self.input.expand_chips();
                self.input.remember(text.trim());
                self.input.clear();
                self.cx
                    .set_notice("draft cleared (Up brings it back)", now_ms);
                return;
            }
            if self.brains_working() {
                self.interrupt(now_ms);
                return;
            }
            self.quit_pending = Some((k, now));
            self.cx.set_notice("^c again to quit", now_ms);
        } else if self.input.is_empty() {
            self.request_exit(ExitMode::Detach, false, now);
        } else {
            self.quit_pending = Some((k, now));
            self.cx
                .set_notice("^q again to quit (the draft is lost)", now_ms);
        }
    }

    /// True when the text ends in `\` at the cursor: Enter then makes a newline
    /// (the backslash is removed), as in Claude Code.
    fn backslash_newline(&mut self) -> bool {
        if self.input.cursor() == self.input.len() && self.input.as_str().ends_with('\\') {
            self.input.backspace();
            true
        } else {
            false
        }
    }

    /// Shift+Q while blurred: arm, then a second press inside the window tears down.
    fn on_shift_q(&mut self) {
        let now = self.now;
        match self.quit_armed_at {
            Some(at) if self.quit_confirm_progress(now).is_some() => {
                if now.saturating_duration_since(at) >= QUIT_DEBOUNCE {
                    self.request_exit(ExitMode::Teardown, false, now);
                }
            }
            _ => self.quit_armed_at = Some(now),
        }
    }

    /// Type one char (or a newline); at the limit say so instead of dropping it silently.
    fn type_char(&mut self, c: char) {
        if self.input.insert_char(c) {
            self.send_error = None;
        } else {
            self.input_note = Some("limit reached");
        }
    }

    /// While blurred in a chat: single-key shortcuts act (after a deliberate Esc
    /// on an empty box). Always true outside a chat.
    pub fn shortcuts_active(&self) -> bool {
        self.chat.is_none() || (self.blur_shortcuts && self.input.is_empty())
    }

    /// True when the shown answer has disagreements to inspect (demo: always).
    fn has_disagreements(&self) -> bool {
        match self.current_answer() {
            Some(doc) => !doc.disagreements.is_empty(),
            None => self.live.is_none(),
        }
    }

    /// Text columns of the chat box from the last draw (a sane default before the first).
    fn input_width(&self) -> usize {
        match usize::from(self.ui.get().input_text.width) {
            0 => 60,
            w => w,
        }
    }

    // -- scrolling ----------------------------------------------------------

    /// Rows for PgUp / PgDn: a screenful less one, from the last draw.
    fn page(&self) -> usize {
        match self.ui.get().visible() {
            0 => SCROLL_PAGE,
            v => v.saturating_sub(1).max(1),
        }
    }

    /// Move the stacked transcript by `delta` rows, clamped to `0..=max_scroll`.
    /// Scrolling up sets `follow = false`; reaching the bottom re-enables `follow = true`.
    fn scroll_by(&mut self, delta: isize, _now_ms: u64) {
        let max = self.ui.get().max_scroll();
        let cur = self.scroll_pos();
        let step = delta.unsigned_abs();
        if delta < 0 {
            self.scroll = cur.saturating_sub(step);
            if self.scroll < max {
                self.follow = false;
            }
        } else {
            self.scroll = cur.saturating_add(step).min(max);
            if self.scroll >= max {
                self.follow = true;
                self.new_below = false;
            }
        }
    }

    fn jump_top(&mut self) {
        self.scroll = 0;
        if self.ui.get().max_scroll() > 0 {
            self.follow = false;
        }
    }

    fn jump_bottom(&mut self) {
        self.scroll = usize::MAX;
        self.follow = true;
        self.new_below = false;
    }

    /// Call after each draw: pin to bottom when following, otherwise clamp to
    /// `0..=max_scroll` without jumping.
    pub fn after_draw(&mut self) {
        let max = self.ui.get().max_scroll();
        if self.follow {
            self.scroll = max;
            self.new_below = false;
        } else {
            self.scroll = self.scroll.min(max);
            if self.scroll >= max {
                self.follow = true;
                self.new_below = false;
            }
        }
    }

    /// The layout the last frame recorded (draw functions write it).
    pub fn ui_layout(&self) -> UiLayout {
        self.ui.get()
    }

    /// Record the answer card and its row count (answering screen, while drawing).
    pub fn record_thread(&self, card: Rect, total: usize) {
        self.record_layout(|l| {
            l.card = card;
            l.view = card.height;
            l.total = total;
            l.thread_drawn = true;
        });
    }

    /// Record visible per-turn disagreement chip hitboxes for click handling.
    pub fn record_chip_hits(&self, hits: Vec<(usize, Rect)>) {
        *self.chip_hits.borrow_mut() = hits;
    }

    /// Record the `↓ new answer` pill rect for click handling.
    pub fn record_new_pill(&self, r: Rect) {
        self.new_pill.set(r);
    }

    /// Record the bottom-most answered turn visible in the viewport (for `c` copy).
    pub fn record_copy_turn(&self, idx: Option<usize>) {
        self.visible_copy_turn.set(idx);
    }

    /// Update the recorded layout while drawing.
    pub fn record_layout(&self, f: impl FnOnce(&mut UiLayout)) {
        let mut l = self.ui.get();
        f(&mut l);
        self.ui.set(l);
    }

    /// Scroll position as drawn (pinned to bottom when `follow == true`, else clamped).
    pub fn scroll_pos(&self) -> usize {
        let max = self.ui.get().max_scroll();
        if self.follow {
            max
        } else {
            self.scroll.min(max)
        }
    }

    /// Whether the transcript auto-follows the bottom.
    pub fn follow(&self) -> bool {
        self.follow
    }

    /// True when a newer answer arrived while scrolled up (`!follow`).
    pub fn new_below(&self) -> bool {
        !self.follow && self.new_below
    }
    pub fn help_open(&self) -> bool {
        self.help_open
    }
    /// A short notice for the chat box (`None` when there is none).
    pub fn input_note(&self) -> Option<&'static str> {
        self.input_note.or_else(|| {
            (self.paste_trimmed && !self.input.is_empty())
                .then_some("paste cut at the character limit")
        })
    }

    // -- mouse and paste ----------------------------------------------------

    /// Handle one mouse event: wheel scrolls, a left click focuses, answers an
    /// approval button or blurs.
    pub fn on_mouse(&mut self, ev: MouseEvent, now_ms: u64) {
        if self.exiting.is_some() || self.quit {
            return;
        }
        match ev.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = ev.kind == MouseEventKind::ScrollUp;
                if self.peek.open {
                    let n = WHEEL_ROWS as u16;
                    if up {
                        self.peek.scroll_up(n, PEEK_VIEW_HINT);
                    } else {
                        self.peek.scroll_down(n, PEEK_VIEW_HINT);
                    }
                } else if !self.help_open {
                    let n = WHEEL_ROWS as isize;
                    self.scroll_by(if up { -n } else { n }, now_ms);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => self.on_click(ev.column, ev.row, now_ms),
            _ => {}
        }
    }

    fn on_click(&mut self, x: u16, y: u16, now_ms: u64) {
        if self.peek.open {
            return;
        }
        if self.help_open {
            self.help_open = false;
            return;
        }
        // A click moves focus by hand: the bar gives the keyboard back, so a plain
        // a/d/p can only act after a fresh, explicit Esc into the bar.
        self.approvals.clear_bar_focus();
        let l = self.ui.get();
        let hit = |r: Rect| r.contains(ratatui::layout::Position { x, y });
        if let Some(b) = l.bar {
            let act = if hit(b.approve) {
                Some(BarAction::Approve)
            } else if hit(b.deny) {
                Some(BarAction::Deny)
            } else if hit(b.peek) {
                Some(BarAction::Peek)
            } else {
                None
            };
            if let Some(act) = act {
                // The same code path as the a/d/p keys, pinned to what was drawn.
                self.approvals.on_click(act, b.seq, b.cmd_hash, now_ms);
                if let Some(h) = self.approvals.take_peek_request() {
                    self.request_peek(h, now_ms);
                }
                return;
            }
        }
        if l.popup.width > 0 && hit(l.popup) {
            let start = crate::composer::window_start(
                self.cx.sel,
                self.popup().map_or(0, |p| p.items.len()),
                usize::from(l.popup.height),
            );
            self.pick_popup(start + usize::from(y - l.popup.y));
            self.input_focused = true;
            return;
        }
        if l.stop.width > 0 && hit(l.stop) {
            self.interrupt(now_ms);
            return;
        }
        if l.strip.width > 0 && hit(l.strip) {
            // Rows under the first one are the queued messages; the right-hand
            // cells of a row are its remove mark.
            let row = usize::from(y - l.strip.y);
            if row >= 1 && row <= usize::from(l.strip_items) && x + 4 >= l.strip.right() {
                self.cx.queue.remove(row - 1);
            }
            return;
        }
        let pill = self.new_pill.get();
        if self.new_below() && pill.width > 0 && hit(pill) {
            self.jump_bottom();
            return;
        }
        let chip_hit = self
            .chip_hits
            .borrow()
            .iter()
            .find(|(_, r)| r.width > 0 && hit(*r))
            .map(|(idx, _)| *idx);
        if let Some(idx) = chip_hit {
            if let Some(t) = self.turns.get_mut(idx) {
                t.expanded = !t.expanded;
                self.mo.expand_start = Some(now_ms);
            }
            return;
        }
        if hit(l.chat) {
            self.input_focused = true;
            self.blur_shortcuts = false;
            let t = l.input_text;
            if hit(t) && t.width > 0 {
                let row = usize::from(y - t.y) + self.input.view_top();
                let col = usize::from(x - t.x);
                let idx = self.input.index_at(usize::from(t.width), row, col);
                self.input.set_cursor(idx);
            }
            return;
        }
        // A chat keeps the keyboard where it was: only Esc leaves the box, so a
        // stray click never turns typing into shortcuts.
        if self.chat.is_none() {
            self.input_focused = false;
        }
    }

    /// Bracketed paste: dropped existing file paths become attachment chips;
    /// anything else inserts with newlines intact. Never sends. Ignored unless
    /// the chat box has focus (a paste can never trigger a shortcut).
    pub fn on_paste(&mut self, text: &str) {
        if self.exiting.is_some() || self.quit || self.peek.open || self.help_open {
            return;
        }
        if !self.input_focused {
            // A paste into a blurred chat box focuses it and inserts.
            if self.chat.is_none() {
                return;
            }
            self.input_focused = true;
            self.blur_shortcuts = false;
        }
        self.send_error = None;
        if let Some(paths) = crate::attachments::parse_dropped_paths(text) {
            let dir = self.paste_dir();
            if paths
                .iter()
                .any(|p| crate::attachments::needs_png_conversion(p))
            {
                let start_seq = self.next_image_seq;
                let img_count = paths
                    .iter()
                    .filter(|p| crate::attachments::is_image_ext(p))
                    .count();
                self.next_image_seq += img_count;
                self.attachment_jobs
                    .push(crate::attachments::AttachmentJob::DropBatch {
                        dir,
                        start_seq,
                        paths,
                    });
                self.input_note = Some("converting image…");
                return;
            }
            let mut trimmed = false;
            for path in paths {
                let is_img = crate::attachments::is_image_ext(&path);
                let label = crate::attachments::chip_label(&path, is_img, self.next_image_seq);
                if self.input.insert_chip(&label, path, is_img) {
                    if is_img {
                        self.next_image_seq += 1;
                    }
                } else {
                    trimmed = true;
                }
            }
            self.input_note = trimmed.then_some("limit reached");
            return;
        }
        if self.input.is_empty() {
            self.paste_trimmed = false;
        }
        if self.input.insert_str(text) {
            self.paste_trimmed = true;
        }
    }

    fn paste_dir(&self) -> PathBuf {
        match &self.chat {
            Some(cfg) => crate::attachments::paste_dir(&cfg.spool_dir, &cfg.session),
            None => crate::attachments::paste_dir(&crate::telemetry::spool_dir(), "default"),
        }
    }

    /// `Ctrl+V`: queue a background clipboard image read so the UI thread never blocks.
    fn paste_image(&mut self) {
        let dir = self.paste_dir();
        let seq = self.next_image_seq;
        self.next_image_seq += 1;
        self.attachment_jobs
            .push(crate::attachments::AttachmentJob::Clipboard { dir, seq });
        self.input_note = Some("reading clipboard…");
    }

    /// Take queued background attachment jobs (called by the event loop).
    pub fn take_attachment_jobs(&mut self) -> Vec<crate::attachments::AttachmentJob> {
        std::mem::take(&mut self.attachment_jobs)
    }

    /// Apply a finished background attachment job to the input box.
    pub fn on_attachment_result(&mut self, res: crate::attachments::AttachmentResult) {
        use crate::attachments::{AttachmentResult, chip_label};
        match res {
            AttachmentResult::Clipboard(Ok(item)) => {
                let label = chip_label(&item.path, item.is_image, item.seq);
                if self.input.insert_chip(&label, item.path, item.is_image) {
                    self.send_error = None;
                    self.input_note = None;
                } else {
                    self.input_note = Some("limit reached");
                }
            }
            AttachmentResult::Clipboard(Err(e)) if e.contains("timed out") => {
                self.input_note = Some("clipboard timed out");
            }
            AttachmentResult::Clipboard(Err(e)) if e.contains("not found") => {
                self.input_note = Some("clipboard tool not found");
            }
            AttachmentResult::Clipboard(Err(_)) => {
                self.input_note = Some("no image on clipboard");
            }
            AttachmentResult::DropBatch { items, failed_conv } => {
                let mut trimmed = false;
                for item in items {
                    let label = chip_label(&item.path, item.is_image, item.seq);
                    if !self.input.insert_chip(&label, item.path, item.is_image) {
                        trimmed = true;
                    }
                }
                self.input_note = if trimmed {
                    Some("limit reached")
                } else if failed_conv {
                    Some("image conversion failed")
                } else {
                    None
                };
            }
        }
    }

    /// Send the input: a slash command runs at once; a message while the
    /// halves work waits in the queue (or steers with `steer_now`); otherwise
    /// it is echoed, the screen moves to Thinking and it goes to the relay.
    fn submit(&mut self, now_ms: u64, steer_now: bool) {
        let text = self.input.expand_chips().trim().to_string();
        if text.is_empty() {
            return;
        }
        if slash::is_command(&text) {
            self.input.remember(&text);
            self.input.clear();
            self.send_error = None;
            self.run_slash(&text, now_ms);
            return;
        }
        if self.chat.is_some() && !steer_now && self.brains_working() {
            if self.cx.enqueue(text.clone()) {
                self.input.remember(&text);
                self.input.clear();
                self.send_error = None;
                // The queue strip already lists it; the badge is for screens without one.
                if self.ui.get().strip.width == 0 {
                    self.cx.set_notice("queued", now_ms);
                }
            } else {
                self.cx.set_notice("queue is full", now_ms);
            }
            return;
        }
        self.input.remember(&text);
        self.input.clear();
        self.send_error = None;
        self.send_message(text, steer_now, now_ms);
    }

    /// Echo `text` as a new turn and queue it for the relay.
    fn send_message(&mut self, text: String, steer: bool, now_ms: u64) {
        // Sending is an explicit act: a paused queue (after Stop) goes on.
        self.cx.paused = false;
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        let gist = sanitize_summary(first, 80);
        // Keep user prompt paragraphs intact (up to INPUT_MAX_CHARS), normalizing CRLF.
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let own: String = normalized.chars().take(INPUT_MAX_CHARS).collect();
        self.turns.push(Turn {
            prompt: own,
            answer: None,
            sent_ms: now_ms,
            expanded: false,
        });
        self.follow = true;
        self.new_below = false;
        self.reset_reveal();
        self.scroll = usize::MAX;
        self.set_expanded(false, now_ms);
        self.mo.send_start = Some(now_ms);
        if self.chat.is_some() {
            let id = self.next_send_id;
            self.next_send_id += 1;
            self.inflight.push(InFlight {
                id,
                text: text.clone(),
                sent_ms: now_ms,
                from_queue: std::mem::take(&mut self.from_queue),
            });
            self.outbox.push(Outgoing {
                id,
                text,
                steer,
                dest: Dest::Relay,
            });
        }
        if let Some(r) = self.live.as_mut() {
            r.begin_turn();
            for event in [
                Event::UserPrompt { gist },
                Event::Working { half: Half::Opus },
            ] {
                r.apply(&Envelope {
                    ts_ms: now_ms,
                    event,
                });
            }
            self.sync_live(now_ms);
        }
        if self.auto_screen || self.live.is_none() {
            self.set_screen(Screen::Thinking, now_ms);
        }
        self.track_wings(now_ms);
    }

    // -- slash commands, popup, queue, interrupt -------------------------------

    /// True while either half is working on a turn.
    pub fn brains_working(&self) -> bool {
        self.live.as_ref().is_some_and(|r| r.any_working())
    }

    /// Messages waiting for the halves to go idle.
    pub fn queued(&self) -> &[String] {
        &self.cx.queue
    }

    /// The queue is held after Stop until the user sends or resumes.
    pub fn queue_paused(&self) -> bool {
        self.cx.paused && !self.cx.queue.is_empty()
    }

    /// A short dynamic notice (queued, stopped, unknown command...).
    pub fn notice_at(&self, now_ms: u64) -> Option<&str> {
        self.cx.notice(now_ms)
    }

    /// The popup menu for the input as it is now.
    pub fn popup(&self) -> Option<Popup> {
        if !self.input_focused {
            return None;
        }
        self.cx.popup(&self.input)
    }

    /// A one-line status for an `@` word with no matches (indexing / none).
    pub fn popup_status(&self) -> Option<&'static str> {
        if !self.input_focused {
            return None;
        }
        self.cx.mention_status(&self.input)
    }

    /// Popup keys: Up/Down move, Enter/Tab pick, Esc closes. True when handled.
    fn on_popup_key(&mut self, code: KeyCode) -> bool {
        let Some(p) = self.popup() else { return false };
        match code {
            KeyCode::Up => self.cx.move_sel(-1, p.items.len()),
            KeyCode::Down => self.cx.move_sel(1, p.items.len()),
            KeyCode::Enter | KeyCode::Tab => self.pick_popup(self.cx.sel),
            KeyCode::Esc => self.cx.dismiss(self.input.as_str()),
            _ => return false,
        }
        true
    }

    /// Put popup row `idx` in the box in place of what was typed.
    fn pick_popup(&mut self, idx: usize) {
        let Some(p) = self.popup() else { return };
        let Some(item) = p.items.get(idx.min(p.items.len().saturating_sub(1))) else {
            return;
        };
        let cursor = self.input.cursor();
        self.input.set_cursor(cursor.max(p.from));
        for _ in p.from..cursor {
            self.input.backspace();
        }
        self.input.insert_str(&item.insert);
        self.cx.sel = 0;
        // A picked file may be the end of the word: nothing else pops up.
        if p.kind == PopupKind::Mention && item.insert.ends_with(' ') {
            self.cx.dismiss(self.input.as_str());
        }
    }

    /// Run a submitted slash command (see `slash.rs` for the routing table).
    fn run_slash(&mut self, text: &str, now_ms: u64) {
        match slash::route(text) {
            slash::Route::Local(slash::Local::Help) => self.help_open = true,
            slash::Route::Local(slash::Local::Quit) => {
                self.request_exit(ExitMode::Detach, false, self.now)
            }
            slash::Route::Local(slash::Local::Cls) => self.clear_view(),
            slash::Route::Notice(n) => self.cx.set_notice(n, now_ms),
            slash::Route::Send { sends, notice } => {
                if self.chat.is_none() {
                    self.cx.set_notice("chat is off: nothing sent", now_ms);
                    return;
                }
                if text.trim().eq_ignore_ascii_case("/clear")
                    || text.trim().to_ascii_lowercase().starts_with("/clear ")
                {
                    self.clear_view();
                }
                for (half, t) in sends {
                    self.outbox.push(Outgoing {
                        id: 0,
                        text: t,
                        steer: false,
                        dest: Dest::Raw(half),
                    });
                }
                let n = notice.unwrap_or_else(|| "sent · ^p shows the pane".to_string());
                self.cx.set_notice(n, now_ms);
            }
        }
    }

    /// Forget the transcript on screen (not the halves).
    fn clear_view(&mut self) {
        self.turns.clear();
        self.scroll = 0;
        self.follow = true;
        self.new_below = false;
        self.expanded = false;
        self.chip_hits.borrow_mut().clear();
        self.visible_copy_turn.set(None);
        self.reset_reveal();
    }

    /// Stop both halves' active turn (never quits the TUI).
    pub fn interrupt(&mut self, now_ms: u64) {
        if self.chat.is_none() || !self.brains_working() {
            return;
        }
        self.cx.interrupts += 1;
        self.cx.forget_esc();
        if let Some(r) = self.live.as_mut() {
            for half in [Half::Opus, Half::Neon] {
                r.apply(&Envelope {
                    ts_ms: now_ms,
                    event: Event::Idle { half },
                });
            }
        }
        if self.cx.queue.is_empty() {
            self.cx.set_notice("stopped", now_ms);
        } else {
            // Stopped means stopped: queued follow-ups wait for the user.
            self.cx.paused = true;
            self.cx
                .set_notice("stopped · queue paused (Enter resumes)", now_ms);
        }
        self.sync_live(now_ms);
    }

    /// Interrupts asked for since the last call (the event loop presses the keys).
    pub fn take_interrupts(&mut self) -> u32 {
        std::mem::take(&mut self.cx.interrupts)
    }

    /// `c` while blurred: copy the bottom-most answered turn visible in the
    /// viewport (falling back to the newest answered turn, or newest prompt).
    fn copy_viewed(&mut self, now_ms: u64) {
        let idx = self
            .visible_copy_turn
            .get()
            .filter(|&i| i < self.turns.len())
            .or_else(|| self.turns.iter().rposition(|t| t.answer.is_some()))
            .or_else(|| self.turns.len().checked_sub(1));
        let text = idx.and_then(|i| {
            let t = &self.turns[i];
            t.answer
                .as_ref()
                .map(|a| a.markdown.clone())
                .filter(|m| !m.trim().is_empty())
                .or_else(|| Some(t.prompt.clone()).filter(|p| !p.is_empty()))
        });
        let Some(text) = text else {
            self.cx.set_notice("nothing to copy", now_ms);
            return;
        };
        match crate::clip::copy(&text) {
            Ok(_) => self.cx.set_notice("copied", now_ms),
            Err(e) => self.cx.set_notice(e, now_ms),
        }
    }

    /// `Tab` on the Answering screen: toggle the newest visible turn with a
    /// disagreement (falling back to the latest turn with one), or the demo panel.
    fn toggle_disagreement(&mut self, now_ms: u64) {
        if self.turns.is_empty() {
            if self.live.is_none() {
                self.set_expanded(!self.expanded, now_ms);
            }
            return;
        }
        let target = self
            .chip_hits
            .borrow()
            .iter()
            .map(|(i, _)| *i)
            .filter(|&i| {
                self.turns
                    .get(i)
                    .and_then(|t| t.answer.as_ref())
                    .is_some_and(|a| !a.disagreements.is_empty())
            })
            .max()
            .or_else(|| {
                self.turns.iter().rposition(|t| {
                    t.answer
                        .as_ref()
                        .is_some_and(|a| !a.disagreements.is_empty())
                })
            });
        if let Some(idx) = target {
            let open = !self.turns[idx].expanded;
            self.turns[idx].expanded = open;
            self.mo.expand_from = self.expand_at(now_ms);
            self.mo.expand_to = if open { 1.0 } else { 0.0 };
            self.mo.expand_start = Some(now_ms);
            self.expanded = open;
        }
    }

    /// True when either half's wing reads as offline (no pair, or it left).
    fn any_half_offline(&self) -> bool {
        use crate::honest::{WingTone, wing_tone};
        let tone = |half: Half| {
            self.live_wing(half).map(|(l, h)| {
                wing_tone(
                    &l,
                    &h,
                    half == Half::Neon && self.stand_in(),
                    self.wing_amber(half),
                )
            })
        };
        tone(Half::Opus) == Some(WingTone::Offline) || tone(Half::Neon) == Some(WingTone::Offline)
    }

    /// Remove the newest queued message.
    fn unqueue_last(&mut self) {
        self.cx.queue.pop();
    }

    /// Deliver the oldest queued message once both halves are idle.
    fn pump_queue(&mut self, now_ms: u64) {
        if self.cx.queue.is_empty() || self.live.is_none() {
            self.cx.paused = false;
            return;
        }
        if self.any_half_offline() {
            self.cx.queue.clear();
            self.cx
                .set_notice("a half went offline: queue cleared", now_ms);
            return;
        }
        if self.chat.is_none() {
            return;
        }
        if self.cx.paused || self.brains_working() || self.exiting.is_some() {
            return;
        }
        let text = self.cx.queue.remove(0);
        self.from_queue = true;
        self.send_message(text, false, now_ms);
        self.from_queue = false;
    }

    /// Toggle the in-TUI Peek overlay (`^p`).
    pub fn toggle_peek(&mut self, now_ms: u64) {
        if self.peek.open {
            self.peek.close();
        } else {
            self.peek.open_overlay(self.peek.half, now_ms);
            self.peek_jobs.push(PeekJob::Read {
                half: self.peek.half,
            });
        }
    }

    fn on_peek_key(&mut self, key: KeyEvent, now_ms: u64) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.peek.close(),
            KeyCode::Tab => {
                let next = match self.peek.half {
                    Half::Opus => Half::Neon,
                    Half::Neon => Half::Opus,
                };
                self.peek.switch_half(next, now_ms);
                self.peek_jobs.push(PeekJob::Read { half: next });
            }
            KeyCode::Char('1') => {
                self.peek.switch_half(Half::Opus, now_ms);
                self.peek_jobs.push(PeekJob::Read { half: Half::Opus });
            }
            KeyCode::Char('2') => {
                self.peek.switch_half(Half::Neon, now_ms);
                self.peek_jobs.push(PeekJob::Read { half: Half::Neon });
            }
            KeyCode::Up | KeyCode::Char('k') => self.peek.scroll_up(1, PEEK_VIEW_HINT),
            KeyCode::Down | KeyCode::Char('j') => self.peek.scroll_down(1, PEEK_VIEW_HINT),
            KeyCode::PageUp => self.peek.scroll_up(PEEK_PAGE, PEEK_VIEW_HINT),
            KeyCode::PageDown => self.peek.scroll_down(PEEK_PAGE, PEEK_VIEW_HINT),
            KeyCode::Home | KeyCode::Char('g') => self.peek.jump_top(),
            KeyCode::End | KeyCode::Char('G') => self.peek.jump_bottom(),
            // One read at a time: ignore while one is in flight.
            KeyCode::Char('r') if !self.peek.loading => {
                self.peek.loading = true;
                self.peek.last_poll_ms = now_ms;
                self.peek_jobs.push(PeekJob::Read {
                    half: self.peek.half,
                });
            }
            KeyCode::Char('o') => {
                self.peek.loading = true;
                self.peek_jobs.push(PeekJob::OpenInHerdr {
                    half: self.peek.half,
                });
            }
            _ => {}
        }
    }

    /// Ask for a look at `half`'s real pane (`Alt+P` / bar `p`).
    pub fn request_peek(&mut self, half: Half, now_ms: u64) {
        self.peek_request = Some(half);
        self.peek_jobs.push(PeekJob::FocusOrOverlay { half });
        self.approvals.set_hint("opening pane...", now_ms);
    }

    /// Peek work (pane reads, Herdr focus) for the event loop to run on workers.
    pub fn take_peek_jobs(&mut self) -> Vec<PeekJob> {
        std::mem::take(&mut self.peek_jobs)
    }

    /// Queue a background refresh when the Peek overlay is open and due.
    pub fn poll_peek(&mut self, now_ms: u64) {
        if self.peek.needs_refresh(now_ms) {
            self.peek.loading = true;
            self.peek.last_poll_ms = now_ms;
            self.peek_jobs.push(PeekJob::Read {
                half: self.peek.half,
            });
        }
    }

    /// A worker finished a Peek job.
    pub fn on_peek_result(&mut self, res: PeekResult, now_ms: u64) {
        if let Some(hint) = self.peek.on_result(res, now_ms) {
            self.approvals.set_hint(&hint, now_ms);
        }
    }

    /// Approval work (pane reads, key sends) for the event loop to run on
    /// worker threads with [`crate::approval::run_job`].
    pub fn take_approval_jobs(&mut self) -> Vec<ApprovalJob> {
        self.approvals.take_jobs()
    }

    /// A worker finished an approval job.
    pub fn on_approval_result(&mut self, res: ApprovalResult, now_ms: u64) {
        self.approvals.on_result(res, now_ms);
    }

    /// Messages queued for the relay since the last call.
    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.outbox)
    }

    /// A relay send (see [`Outgoing::id`]) finished. On failure the message is
    /// not lost: its ghost turn goes away and the text comes back into the box
    /// (or to the front of the paused queue), with the error shown.
    pub fn on_send_done(&mut self, id: u64, res: Result<(), String>, now_ms: u64) {
        let sent = self
            .inflight
            .iter()
            .position(|f| f.id == id)
            .map(|i| self.inflight.remove(i));
        let Err(e) = res else { return };
        let mut note = e;
        if let Some(f) = sent {
            if let Some(i) = self
                .turns
                .iter()
                .rposition(|t| t.sent_ms == f.sent_ms && t.answer.is_none())
            {
                self.turns.remove(i);
                self.scroll = 0;
                self.follow = true;
            }
            if f.from_queue {
                self.cx.queue.insert(0, f.text);
                self.cx.paused = true;
                note.push_str(" · back in the queue (Enter retries)");
            } else if self.input.is_empty() {
                self.input.insert_str(&f.text);
                note.push_str(" · not sent, Enter retries");
            } else {
                note.push_str(" · not sent, Up recalls it");
            }
        }
        self.on_send_result(Err(note), now_ms);
    }

    /// The background send finished: show the error, or nothing on success.
    pub fn on_send_result(&mut self, res: Result<(), String>, now_ms: u64) {
        let Err(e) = res else { return };
        self.send_error = Some(e);
        // Nothing is working on it after all.
        if let Some(r) = self.live.as_mut() {
            r.apply(&Envelope {
                ts_ms: now_ms,
                event: Event::Idle { half: Half::Opus },
            });
        }
        self.sync_live(now_ms);
    }

    /// Feed one telemetry event: the reducer sees it, and a delivered answer is loaded.
    pub fn on_telemetry(&mut self, env: &Envelope) {
        self.on_telemetry_at(env, crate::telemetry::now_ms());
    }

    /// [`App::on_telemetry`] with an explicit clock (the reveal starts at `now_ms`).
    pub fn on_telemetry_at(&mut self, env: &Envelope, now_ms: u64) {
        if let Some(r) = self.live.as_mut() {
            r.apply(env);
        }
        self.approvals.on_event(&env.event, now_ms);
        if let Some(c) = self.cues.as_mut() {
            let head = self.approvals.head().map(|h| (h.half, h.seq));
            c.observe(env, head, now_ms);
        }
        if let Event::AnswerReady {
            id,
            gist,
            disagreement_count,
            ..
        } = &env.event
        {
            self.on_answer_ready(id, gist, *disagreement_count, env.ts_ms, now_ms);
        }
        self.track_wings(now_ms);
        self.pump_queue(now_ms);
    }

    /// Start collecting sound cues from live telemetry (sound is on).
    pub fn enable_cues(&mut self) {
        self.cues = Some(crate::sound::CueTracker::default());
    }

    /// Cues gathered since the last call (always empty when sound is off).
    pub fn take_cues(&mut self) -> Vec<crate::sound::Cue> {
        self.cues.as_mut().map(|c| c.take()).unwrap_or_default()
    }

    /// Load a previously delivered answer (startup replay) without touching
    /// the reducer.
    pub fn load_answer(&mut self, env: &Envelope, now_ms: u64) {
        if let Event::AnswerReady {
            id,
            gist,
            disagreement_count,
            ..
        } = &env.event
        {
            self.on_answer_ready(id, gist, *disagreement_count, env.ts_ms, now_ms);
        }
    }

    fn on_answer_ready(
        &mut self,
        id: &str,
        gist: &str,
        disagreement_count: u32,
        ts_ms: u64,
        now_ms: u64,
    ) {
        let loaded = self
            .chat
            .as_ref()
            .map(|c| load_answer(&c.spool_dir, &c.session, id));
        let doc = match loaded {
            Some(Ok(d)) => d,
            other => {
                if let Some(Err(e)) = other {
                    self.send_error = Some(format!("answer unreadable: {e}"));
                }
                AnswerDoc {
                    id: id.to_string(),
                    ts_ms,
                    prompt: String::new(),
                    markdown: crate::telemetry::answer::strip_escapes(gist),
                    disagreements: vec![],
                }
            }
        };
        // Follow the new answer unless the reader scrolled up (`!follow`).
        let reading_elsewhere = !self.follow;
        let last_idx = self.turns.len().saturating_sub(1);
        let refresh = self
            .turns
            .last()
            .and_then(|t| t.answer.as_ref())
            .is_some_and(|a| a.id == doc.id);
        let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let wanted = norm(&doc.prompt);
        let target = if refresh {
            Some(last_idx)
        } else {
            let by_prompt = (!wanted.is_empty())
                .then(|| {
                    self.turns
                        .iter()
                        .position(|t| t.answer.is_none() && norm(&t.prompt) == wanted)
                })
                .flatten();
            by_prompt.or_else(|| self.turns.iter().position(|t| t.answer.is_none()))
        };
        if let Some(idx) = target.filter(|&i| i != last_idx) {
            // An earlier unanswered turn: fill it quietly, the view stays put.
            self.turns[idx].answer = Some(doc);
            if disagreement_count > 0 {
                self.mo.chip_start = Some(now_ms);
            }
            if reading_elsewhere && !refresh {
                self.new_below = true;
            }
            return;
        }
        match self.turns.last_mut() {
            Some(t) if t.answer.is_none() => t.answer = Some(doc),
            // Already loaded from history: refresh it, no duplicate turn.
            Some(t) if refresh => t.answer = Some(doc),
            _ => {
                self.turns.push(Turn {
                    prompt: doc.prompt.clone(),
                    answer: Some(doc),
                    sent_ms: ts_ms,
                    expanded: false,
                });
            }
        }
        self.answer_chars = self
            .turns
            .last()
            .and_then(|t| t.answer.as_ref())
            .map_or(0, |a| a.markdown.chars().count());
        if reading_elsewhere {
            // No reveal and no jump: it plays out of sight and lights the pill.
            self.reveal_start_ms = None;
            self.new_below = !refresh;
        } else {
            self.reveal_start_ms = Some(now_ms);
            self.reveal_skipped = false;
            self.scroll = usize::MAX;
            self.new_below = false;
        }
        if disagreement_count > 0 {
            self.mo.chip_start = Some(now_ms);
        }
        if self.auto_screen {
            self.set_screen(Screen::Answering, now_ms);
        }
    }

    fn reset_reveal(&mut self) {
        self.reveal_start_ms = None;
        self.reveal_skipped = false;
        self.answer_chars = 0;
    }

    // -- accessors for the screens (answering.rs, brain tension) ------------

    /// The input buffer, its cursor (in chars) and whether it has focus.
    pub fn input(&self) -> &str {
        self.input.as_str()
    }
    pub fn cursor(&self) -> usize {
        self.input.cursor()
    }
    /// The editor itself (wrapped rows, scroll position) for the renderer.
    pub fn input_buf(&self) -> &InputBuf {
        &self.input
    }
    #[cfg(test)]
    pub(crate) fn input_buf_mut(&mut self) -> &mut InputBuf {
        &mut self.input
    }
    pub fn input_focused(&self) -> bool {
        self.input_focused
    }
    #[cfg(test)]
    pub(crate) fn set_input_focused_for_test(&mut self, focused: bool) {
        self.input_focused = focused;
    }
    /// One-line error for the input area (`None` when fine).
    pub fn send_error(&self) -> Option<&str> {
        self.send_error.as_deref()
    }
    /// The chat so far, oldest first.
    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }
    /// The latest answer (`None` while the newest prompt is still unanswered).
    pub fn current_answer(&self) -> Option<&AnswerDoc> {
        self.turns.last().and_then(|t| t.answer.as_ref())
    }
    /// After a history-only attach: show the newest earlier answer (no reveal)
    /// unless the halves are busy with a newer prompt.
    pub fn show_history(&mut self, now_ms: u64) {
        let busy = self.live.as_ref().is_some_and(|r| r.any_working());
        let has = self.turns.last().is_some_and(|t| t.answer.is_some());
        if has && !busy && self.auto_screen {
            self.reveal_start_ms = None;
            self.set_screen(Screen::Answering, now_ms);
        }
    }
    /// Load earlier answers (oldest first) into the chat without a reveal or
    /// a screen change. Call before loading the newest answer.
    pub fn load_history(&mut self, docs: Vec<AnswerDoc>) {
        for doc in docs {
            if self
                .turns
                .iter()
                .any(|t| t.answer.as_ref().is_some_and(|a| a.id == doc.id))
            {
                continue;
            }
            self.turns.push(Turn {
                prompt: doc.prompt.clone(),
                sent_ms: doc.ts_ms,
                answer: Some(doc),
                expanded: false,
            });
        }
        if let Some(a) = self.turns.last().and_then(|t| t.answer.as_ref()) {
            self.answer_chars = a.markdown.chars().count();
        }
    }
    /// Lines scrolled down over the stacked transcript (`usize::MAX` = bottom;
    /// the renderer clamps).
    pub fn scroll(&self) -> usize {
        self.scroll
    }
    /// Disagreement panel open on the latest turn (or demo screen).
    pub fn expanded(&self) -> bool {
        self.turns.last().is_some_and(|t| t.expanded) || self.expanded
    }

    /// Characters of the newest answer to show at `now_ms` (all of them when
    /// motion is off, after a keypress skip, or once the reveal has run).
    pub fn revealed_chars(&self, now_ms: u64) -> usize {
        let total = self.answer_chars;
        let Some(start) = self.reveal_start_ms else {
            return total;
        };
        if self.current_answer().is_none() || self.reveal_skipped || !self.animating() {
            return total;
        }
        let rate = REVEAL_CPS.max(total as f64 / REVEAL_MAX_SECS);
        let shown = now_ms.saturating_sub(start) as f64 / 1000.0 * rate;
        (shown as usize).min(total)
    }

    /// True while the newest answer is still being revealed.
    pub fn reveal_in_progress(&self, now_ms: u64) -> bool {
        self.current_answer().is_some() && self.revealed_chars(now_ms) < self.answer_chars
    }

    /// Brain tension: a live disagreement while Thinking, else a residual from
    /// the delivered answer (higher while any disagreement panel is open).
    pub fn tension(&self) -> f32 {
        if self.screen == Screen::Thinking
            && self
                .live
                .as_ref()
                .is_some_and(|r| r.open_disagreements() > 0)
        {
            return TENSION_LIVE;
        }
        let residual = self.current_answer().map_or(0, |a| a.disagreements.len());
        let residual = residual.max(
            self.live
                .as_ref()
                .filter(|_| self.current_answer().is_some())
                .map_or(0, |r| r.residual_disagreements() as usize),
        );
        let any_expanded = self.turns.iter().any(|t| t.expanded) || self.expanded;
        match (residual > 0, any_expanded) {
            (false, _) => 0.0,
            (true, false) => TENSION_RESIDUAL,
            (true, true) => TENSION_EXPANDED,
        }
    }

    fn manual_screen(&mut self, s: Screen, now_ms: u64) {
        self.auto_screen = false;
        self.set_screen(s, now_ms);
    }

    /// Change screen: starts the entrance, and the cortex morph wherever
    /// Hero/Compact flips (Idle/Thinking <-> Answering, or a reset `^b`).
    fn set_screen(&mut self, s: Screen, now_ms: u64) {
        if s != self.screen {
            self.mo.prev_screen = self.screen;
            self.mo.screen_start = Some(now_ms);
        }
        self.screen = s;
        if s == Screen::Thinking {
            self.new_below = false;
        }
        self.cortex_toggled = false;
        self.set_expanded(false, now_ms);
        self.retarget_cortex(now_ms);
    }

    /// Sample brain state for the current screen.
    pub fn brain_state(&self, mode: BrainMode, show_wordmark: bool) -> BrainState {
        let wave = (self.t * 1.5).sin() * 0.5 + 0.5;
        let (left, right, spark, limbs) = match self.screen {
            Screen::Idle => (0.25 + 0.1 * wave, 0.25 + 0.1 * wave, None, vec![]),
            Screen::Thinking => (
                0.6 + 0.4 * wave,
                0.6 + 0.4 * (1.0 - wave),
                Some(Spark {
                    dir: SparkDir::LeftToRight,
                    progress: (self.t * 0.35).fract(),
                    gist: Some("hooks, not scraping".into()),
                }),
                sample_limbs(),
            ),
            Screen::Answering => (0.15, 0.15, None, vec![]),
        };
        let base = BrainState {
            mode,
            t: self.t,
            left_activity: left,
            right_activity: right,
            spark,
            limbs,
            show_wordmark,
            stand_in: false,
            tension: 0.0,
            morph: None,
            wake_pulse: 0.0,
            caps: RenderCaps {
                color: self.tier,
                ascii_only: self.ascii,
            },
        };
        let mut st = match &self.live {
            Some(r) => r.brain_state(&base),
            None => base,
        };
        st.tension = self.tension();
        let m = self.motion_now();
        st.morph = (m.cortex > 0.0 && m.cortex < 1.0).then_some(m.cortex);
        st.wake_pulse = m.send_pulse;
        st
    }
}

fn sample_limbs() -> Vec<Limb> {
    let l = |pool, model: &str, job: &str, e, p, done, featured| Limb {
        pool,
        model: model.into(),
        job: job.into(),
        elapsed_secs: e,
        progress: p,
        done,
        featured,
    };
    vec![
        l(
            Pool::Claude,
            "haiku",
            "scan hook docs",
            1.2,
            0.5,
            false,
            false,
        ),
        l(
            Pool::AgyClaude,
            "sonnet-5.6",
            "cell shader",
            3.8,
            0.7,
            false,
            true,
        ),
        l(
            Pool::Gemini,
            "flash-lite",
            "tos check",
            2.1,
            1.0,
            true,
            false,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn first_frame_always_draws() {
        for (m, c) in [(false, false), (true, false), (false, true), (true, true)] {
            assert!(should_redraw(true, m, c, Duration::MAX));
        }
        assert!(should_redraw(false, false, false, Duration::MAX));
    }

    #[test]
    fn never_faster_than_60fps_even_when_dirty() {
        assert!(!should_redraw(true, true, false, MS(10)));
        assert!(should_redraw(true, true, false, MS(16)));
    }

    #[test]
    fn animating_runs_at_60fps_calm_at_30fps() {
        assert!(!should_redraw(false, true, false, MS(10)));
        assert!(should_redraw(false, true, false, MS(17)));
        assert!(!should_redraw(false, false, false, MS(20)));
        assert!(!should_redraw(false, false, false, MS(32)));
        assert!(should_redraw(false, false, false, MS(33)));
    }

    #[test]
    fn change_only_redraws_only_when_dirty() {
        assert!(!should_redraw(false, true, true, Duration::from_secs(60)));
        assert!(should_redraw(true, true, true, Duration::from_secs(60)));
    }

    #[test]
    fn deadlines_follow_the_frame_rate_and_never_busy_wait() {
        // Animating: next frame at 16ms.
        assert_eq!(next_deadline(false, true, false, true, MS(10)), Some(MS(6)));
        // Calm: next breathing tick at 33ms.
        assert_eq!(
            next_deadline(false, false, false, false, MS(25)),
            Some(MS(8))
        );
        // Overdue never gives a zero wait loop: at least until the min frame.
        assert_eq!(
            next_deadline(false, true, false, true, MS(500)),
            Some(Duration::ZERO)
        );
        // Dirty waits only for the 60fps gate.
        assert_eq!(next_deadline(true, false, false, true, MS(5)), Some(MS(11)));
        // Change-only with no telemetry: sleep until an event.
        assert_eq!(next_deadline(false, false, true, false, MS(5)), None);
        assert_eq!(next_deadline(false, true, true, false, MS(5)), None);
        // Change-only live: look occasionally, faster while things move.
        assert_eq!(
            next_deadline(false, false, true, true, MS(5)),
            Some(WATCH_POLL)
        );
        assert_eq!(
            next_deadline(false, true, true, true, MS(5)),
            Some(STATIC_POLL)
        );
    }

    #[test]
    fn static_and_paused_are_change_only() {
        let mut a = App::new(Screen::Thinking, 0.0, false, false, ColorTier::TrueColor);
        assert!(a.change_only());
        a.animate = true;
        assert!(!a.change_only());
        a.on_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(a.change_only());
    }

    #[test]
    fn epoch_changes_with_screen() {
        let mut a = App::new(Screen::Idle, 0.0, true, false, ColorTier::TrueColor);
        let e = a.epoch();
        a.on_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        assert_ne!(e, a.epoch());
    }

    // -- M3: chat input, answers, reveal, tension ---------------------------

    use crate::telemetry::answer::{Disagreement, save_answer};

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    fn chat_app(dir: &std::path::Path) -> App {
        let mut a = App::new(Screen::Idle, 0.0, true, false, ColorTier::TrueColor)
            .with_live(Reducer::new());
        a = a.with_chat(ChatCfg {
            session: "s1".into(),
            spool_dir: dir.to_path_buf(),
            relay: Some("t1".into()),
        });
        a
    }

    fn type_str(a: &mut App, s: &str) {
        for c in s.chars() {
            a.on_key_at(key(KeyCode::Char(c)), 0);
        }
    }

    fn envl(ts_ms: u64, event: Event) -> Envelope {
        Envelope { ts_ms, event }
    }

    fn ready(id: &str, n: u32) -> Event {
        Event::AnswerReady {
            id: id.into(),
            gist: "g".into(),
            disagreement_count: n,
            top_topic: None,
        }
    }

    fn save(dir: &std::path::Path, id: &str, md: &str, d: usize) {
        let doc = AnswerDoc {
            id: id.into(),
            ts_ms: 1,
            prompt: "p".into(),
            markdown: md.into(),
            disagreements: vec![Disagreement::default(); d],
        };
        save_answer(dir, "s1", &doc).unwrap();
    }

    #[test]
    fn typing_q_while_focused_does_not_quit() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "quit 123 q");
        assert!(!a.quit);
        assert_eq!(a.input(), "quit 123 q");
        assert_eq!(a.screen, Screen::Idle);
        // ^c with a draft clears it first; on an empty box it needs a second press.
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        a.on_key_at(ctrl_c, 0);
        assert!(!a.quit && a.input().is_empty());
        a.on_key_at(ctrl_c, 0);
        assert!(!a.quit, "first ^c on an empty box only arms the quit");
        a.on_key_at(ctrl_c, 0);
        assert!(a.quit);
        let mut b = chat_app(dir.path());
        b.on_key_at(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL), 0);
        assert!(b.quit || b.exiting.is_some());
    }

    fn doc(id: &str, ts: u64, prompt: &str) -> AnswerDoc {
        AnswerDoc {
            id: id.into(),
            ts_ms: ts,
            prompt: prompt.into(),
            markdown: format!("answer {id}"),
            disagreements: vec![],
        }
    }

    #[test]
    fn users_own_question_is_kept_over_the_relays_rewording() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "In one short paragraph: a name?");
        a.on_key_at(key(KeyCode::Enter), 10);
        crate::telemetry::answer::save_answer(dir.path(), "s1", &doc("a1", 20, "A name?")).unwrap();
        a.on_telemetry_at(
            &Envelope {
                ts_ms: 20,
                event: Event::AnswerReady {
                    id: "a1".into(),
                    gist: "g".into(),
                    disagreement_count: 0,
                    top_topic: None,
                },
            },
            20,
        );
        assert_eq!(a.turns().len(), 1);
        assert_eq!(
            a.turns().last().unwrap().prompt,
            "In one short paragraph: a name?"
        );
    }

    #[test]
    fn history_loads_oldest_first_and_dedupes() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        a.load_history(vec![doc("a1", 1, "q1"), doc("a2", 2, "q2")]);
        a.load_history(vec![doc("a2", 2, "q2")]);
        assert_eq!(a.turns().len(), 2);
        assert_eq!(a.turns()[0].answer.as_ref().unwrap().id, "a1");
        assert_eq!(a.current_answer().unwrap().id, "a2");
    }

    #[test]
    fn blurred_q_types_in_a_chat_and_enter_refocuses() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        a.on_key_at(key(KeyCode::Esc), 0);
        assert!(!a.input_focused());
        a.on_key_at(key(KeyCode::Enter), 0);
        assert!(a.input_focused());
        a.on_key_at(key(KeyCode::Esc), 0);
        a.on_key_at(key(KeyCode::Char('q')), 0);
        assert!(!a.quit && a.exiting.is_none(), "q never quits a chat");
        assert!(a.input_focused());
        assert_eq!(a.input(), "q");
        // Watch-only and demo keep `q` as detach.
        let mut d = mapp(Screen::Idle);
        d.on_key_at(key(KeyCode::Char('q')), 0);
        assert!(d.quit || d.exiting.is_some());
    }

    #[test]
    fn editing_cursor_and_unicode() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "héllo");
        a.on_key_at(key(KeyCode::Left), 0);
        a.on_key_at(key(KeyCode::Backspace), 0);
        assert_eq!(a.input(), "hélo");
        assert_eq!(a.cursor(), 3);
        a.on_key_at(key(KeyCode::Home), 0);
        a.on_key_at(key(KeyCode::Delete), 0);
        assert_eq!(a.input(), "élo");
    }

    #[test]
    fn enter_sends_echoes_and_moves_to_thinking() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "build it");
        a.on_key_at(key(KeyCode::Enter), 5);
        assert_eq!(a.input(), "");
        assert_eq!(a.screen, Screen::Thinking);
        assert_eq!(a.prompt_text(), "build it");
        assert_eq!(a.turns().len(), 1);
        let out = a.take_outbox();
        assert_eq!(
            out,
            vec![Outgoing {
                id: out[0].id,
                text: "build it".into(),
                steer: false,
                dest: Dest::Relay
            }]
        );
        // The halves are working now: a plain Enter queues instead of sending.
        type_str(&mut a, "use rust");
        a.on_key_at(key(KeyCode::Enter), 6);
        assert!(a.take_outbox().is_empty());
        assert_eq!(a.queued(), ["use rust".to_string()]);
        // Empty Enter sends nothing.
        a.on_key_at(key(KeyCode::Enter), 7);
        assert!(a.take_outbox().is_empty());
    }

    #[test]
    fn send_failure_shows_error_and_calms_down() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "hi");
        a.on_key_at(key(KeyCode::Enter), 5);
        a.on_send_result(Err("no relay pane found".into()), 6);
        assert_eq!(a.send_error(), Some("no relay pane found"));
        assert_eq!(a.screen, Screen::Idle);
        type_str(&mut a, "x");
        assert_eq!(a.send_error(), None);
    }

    #[test]
    fn answer_ready_loads_doc_and_reveals() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", &"x".repeat(100), 0);
        let mut a = chat_app(dir.path());
        type_str(&mut a, "q");
        a.on_key_at(key(KeyCode::Enter), 0);
        a.on_telemetry_at(&envl(10, ready("a1", 0)), 1000);
        a.sync_live(1000);
        assert_eq!(a.screen, Screen::Answering);
        assert_eq!(a.turns().len(), 1);
        assert_eq!(a.current_answer().unwrap().id, "a1");
        // 200 chars/s from the start of the reveal.
        assert_eq!(a.revealed_chars(1000), 0);
        assert_eq!(a.revealed_chars(1250), 50);
        assert_eq!(a.revealed_chars(1500), 100);
        assert_eq!(a.revealed_chars(9999), 100);
        assert!(a.reveal_in_progress(1100));
        assert!(!a.reveal_in_progress(1600));
    }

    #[test]
    fn reveal_is_capped_at_two_and_a_half_seconds() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", &"x".repeat(5000), 0);
        let mut a = chat_app(dir.path());
        a.on_telemetry_at(&envl(1, ready("a1", 0)), 0);
        assert!(a.revealed_chars(2400) < 5000);
        assert_eq!(a.revealed_chars(2500), 5000);
    }

    #[test]
    fn keypress_or_reduce_motion_skips_the_reveal() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", &"x".repeat(1000), 0);
        let mut a = chat_app(dir.path());
        a.on_telemetry_at(&envl(1, ready("a1", 0)), 0);
        assert!(a.reveal_in_progress(100));
        a.on_key_at(key(KeyCode::Esc), 100);
        assert!(!a.reveal_in_progress(100));
        assert!(a.input_focused(), "first Esc only skips the reveal");
        a.on_key_at(key(KeyCode::Esc), 100);
        assert!(!a.input_focused());
        let mut b = chat_app(dir.path());
        b.animate = false;
        b.on_telemetry_at(&envl(1, ready("a1", 0)), 0);
        assert_eq!(b.revealed_chars(0), 1000);
        // A key typed mid-reveal skips it and still types.
        let mut c = chat_app(dir.path());
        c.on_telemetry_at(&envl(1, ready("a1", 0)), 0);
        c.on_key_at(key(KeyCode::Char('a')), 50);
        assert_eq!(c.input(), "a");
        assert_eq!(c.revealed_chars(50), 1000);
    }

    #[test]
    fn reveal_counts_as_motion_then_calms() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", "short", 0);
        let mut a = chat_app(dir.path());
        let now = crate::telemetry::now_ms();
        a.on_telemetry_at(&envl(1, ready("a1", 0)), now);
        assert!(a.motion_live_at(now));
        a.on_key_at(key(KeyCode::Esc), now);
        // The reveal is skipped; only the (finite) screen transitions remain.
        assert!(!a.motion_live_at(now + 5000));
    }

    #[test]
    fn missing_answer_doc_falls_back_to_the_gist() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        a.on_telemetry_at(&envl(1, ready("nope", 0)), 0);
        assert_eq!(a.current_answer().unwrap().markdown, "g");
        assert!(a.send_error().is_some());
    }

    #[test]
    fn scroll_keys_clamp_to_what_was_drawn() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        // Nothing drawn yet: there is nothing to scroll, so nothing runs ahead.
        a.on_key_at(key(KeyCode::PageDown), 0);
        a.on_key_at(key(KeyCode::Down), 0);
        assert_eq!(a.scroll(), 0);
        // A frame with 30 rows in a 12-row window (auto-follow starts at max = 18).
        a.record_thread(Rect::new(0, 0, 40, 12), 30);
        assert_eq!(a.scroll_pos(), 18, "auto-follow pins to bottom");
        a.on_key_at(key(KeyCode::PageUp), 1000);
        assert_eq!(a.scroll(), 7, "PgUp moves at once from the bottom");
        a.on_key_at(key(KeyCode::PageDown), 1010);
        assert_eq!(a.scroll(), 18, "stops at the last row");
        a.on_key_at(key(KeyCode::PageUp), 1030);
        assert_eq!(a.scroll(), 7);
        // Up/Down with text in the box do not scroll.
        type_str(&mut a, "x");
        a.on_key_at(key(KeyCode::Down), 0);
        assert_eq!(a.scroll(), 7);
    }

    fn unanswered_after_answered(dir: &std::path::Path) -> App {
        save(dir, "a1", "earlier answer", 0);
        let mut a = chat_app(dir);
        a.on_telemetry_at(&envl(1, ready("a1", 0)), 1);
        type_str(&mut a, "next");
        a.on_key_at(key(KeyCode::Enter), 2);
        a.screen = Screen::Answering;
        a
    }

    fn draw_app(a: &App, w: u16, h: u16) -> String {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        t.draw(|f| crate::ui::draw(f, a)).unwrap();
        t.backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn unanswered_last_turn_stacks_cleanly_above_earlier_answer() {
        let dir = tempfile::tempdir().unwrap();
        let a = unanswered_after_answered(dir.path());
        assert_eq!(a.turns().len(), 2);
        let text = draw_app(&a, 140, 40);
        assert!(text.contains("Waiting for answer"), "{text}");
        assert!(!text.contains("No answer yet"), "{text}");
        assert!(!text.contains("turn 2 of 2"), "{text}");
        assert!(!text.contains("for earlier"), "{text}");
    }

    #[test]
    fn wheel_up_scrolls_and_disables_follow() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = unanswered_after_answered(dir.path());
        draw_app(&a, 140, 40);
        a.on_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 10,
                row: 10,
                modifiers: KeyModifiers::NONE,
            },
            5000,
        );
        assert_eq!(a.scroll(), 0);
    }

    #[test]
    fn stepping_turns_keeps_fx_answer_key_but_a_new_answer_changes_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = unanswered_after_answered(dir.path());
        save(dir.path(), "a2", "next answer", 0);
        a.on_telemetry_at(&envl(2, ready("a2", 0)), 3);
        assert_eq!(a.turns().len(), 2);
        let k0 = crate::fx::Obs::of(&a).answer_key;
        assert_ne!(k0, 0);
        a.scroll_by(-10, 3);
        assert_eq!(crate::fx::Obs::of(&a).answer_key, k0, "scrolled up");
        a.scroll_by(10, 3);
        assert_eq!(crate::fx::Obs::of(&a).answer_key, k0, "scrolled back down");
        type_str(&mut a, "third");
        a.on_key_at(key(KeyCode::Enter), 4);
        save(dir.path(), "a3", "third answer", 0);
        a.on_telemetry_at(&envl(3, ready("a3", 0)), 5);
        assert_ne!(crate::fx::Obs::of(&a).answer_key, k0, "new answer");
    }

    fn send(a: &mut App, text: &str, now: u64) {
        a.send_message(text.to_string(), false, now);
    }

    fn save_for(dir: &std::path::Path, id: &str, prompt: &str) {
        let doc = AnswerDoc {
            id: id.into(),
            ts_ms: 1,
            prompt: prompt.into(),
            markdown: format!("answer {id}"),
            disagreements: vec![],
        };
        save_answer(dir, "s1", &doc).unwrap();
    }

    #[test]
    fn answers_match_their_turn_in_order() {
        let dir = tempfile::tempdir().unwrap();
        save_for(dir.path(), "a1", "one");
        save_for(dir.path(), "a2", "two");
        let mut a = chat_app(dir.path());
        send(&mut a, "one", 1);
        send(&mut a, "two", 2);
        a.on_telemetry_at(&envl(3, ready("a1", 0)), 3);
        a.on_telemetry_at(&envl(4, ready("a2", 0)), 4);
        assert_eq!(a.turns().len(), 2);
        assert_eq!(a.turns()[0].answer.as_ref().unwrap().id, "a1");
        assert_eq!(a.turns()[1].answer.as_ref().unwrap().id, "a2");
    }

    #[test]
    fn answers_match_their_turn_out_of_order() {
        let dir = tempfile::tempdir().unwrap();
        save_for(dir.path(), "a1", "one");
        save_for(dir.path(), "a2", "two");
        let mut a = chat_app(dir.path());
        send(&mut a, "one", 1);
        send(&mut a, "two", 2);
        a.on_telemetry_at(&envl(3, ready("a2", 0)), 3);
        a.on_telemetry_at(&envl(4, ready("a1", 0)), 4);
        assert_eq!(a.turns().len(), 2);
        assert_eq!(a.turns()[0].answer.as_ref().unwrap().id, "a1");
        assert_eq!(a.turns()[1].answer.as_ref().unwrap().id, "a2");
    }

    #[test]
    fn answer_without_prompt_goes_to_oldest_unanswered_turn() {
        let dir = tempfile::tempdir().unwrap();
        save_for(dir.path(), "a1", "");
        let mut a = chat_app(dir.path());
        send(&mut a, "one", 1);
        send(&mut a, "two", 2);
        a.on_telemetry_at(&envl(3, ready("a1", 0)), 3);
        assert_eq!(a.turns()[0].answer.as_ref().unwrap().id, "a1");
        assert!(a.turns()[1].answer.is_none());
    }

    #[test]
    fn unanswered_turn_draws_at_tiny_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let a = unanswered_after_answered(dir.path());
        for (w, h) in [(0, 0), (1, 1), (20, 5)] {
            draw_app(&a, w, h);
        }
    }

    #[test]
    fn tension_transitions() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", "ans", 2);
        let mut a = chat_app(dir.path());
        assert_eq!(a.tension(), 0.0);
        type_str(&mut a, "go");
        a.on_key_at(key(KeyCode::Enter), 1);
        assert_eq!(a.screen, Screen::Thinking);
        a.on_telemetry_at(
            &envl(
                2,
                Event::Disagree {
                    half: Half::Opus,
                    topic: "x".into(),
                },
            ),
            2,
        );
        assert_eq!(a.tension(), TENSION_LIVE);
        a.on_telemetry_at(&envl(3, Event::DisagreeClear { half: Half::Opus }), 3);
        assert_eq!(a.tension(), 0.0);
        a.on_telemetry_at(
            &envl(
                4,
                Event::Disagree {
                    half: Half::Neon,
                    topic: "y".into(),
                },
            ),
            4,
        );
        a.on_telemetry_at(&envl(5, ready("a1", 2)), 5);
        a.sync_live(5);
        assert_eq!(a.screen, Screen::Answering);
        assert_eq!(a.tension(), TENSION_RESIDUAL);
        a.on_key_at(key(KeyCode::Tab), 6);
        assert!(a.expanded());
        assert_eq!(a.tension(), TENSION_EXPANDED);
        assert_eq!(
            a.brain_state(BrainMode::Compact, false).tension,
            TENSION_EXPANDED
        );
        // A new prompt clears it.
        type_str(&mut a, "again");
        a.on_key_at(key(KeyCode::Enter), 7);
        assert_eq!(a.tension(), 0.0);
    }

    #[test]
    fn answer_without_disagreements_has_no_tension() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", "ans", 0);
        let mut a = chat_app(dir.path());
        a.on_telemetry_at(&envl(1, ready("a1", 0)), 1);
        assert_eq!(a.tension(), 0.0);
    }

    #[test]
    fn answer_stays_visible_through_relay_activity_until_new_prompt() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", "answer", 0);
        let mut a = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor)
            .with_live(Reducer::new())
            .with_chat(ChatCfg {
                session: "s1".into(),
                spool_dir: dir.path().to_path_buf(),
                relay: None,
            });
        a.on_telemetry_at(&envl(1, Event::UserPrompt { gist: "q".into() }), 1);
        a.on_telemetry_at(&envl(2, ready("a1", 0)), 2);
        assert_eq!(a.screen, Screen::Answering);
        a.on_telemetry_at(&envl(3, Event::Working { half: Half::Opus }), 3);
        a.on_telemetry_at(
            &envl(
                4,
                Event::HalfStatus {
                    half: Half::Opus,
                    line: "Bash: ls".into(),
                },
            ),
            4,
        );
        a.sync_live(5);
        assert_eq!(a.screen, Screen::Answering);
        a.on_telemetry_at(
            &envl(
                6,
                Event::UserPrompt {
                    gist: "next".into(),
                },
            ),
            6,
        );
        a.sync_live(7);
        assert_eq!(a.screen, Screen::Thinking);
    }

    // -- motion layer --------------------------------------------------------

    fn mapp(screen: Screen) -> App {
        App::new(screen, 0.0, true, false, ColorTier::TrueColor)
    }

    fn live_app(screen: Screen) -> App {
        let mut a = mapp(screen).with_live(Reducer::new());
        a.auto_screen = false;
        a
    }

    #[test]
    fn spinner_cycles_and_falls_back() {
        let seq: Vec<_> = (0..4)
            .map(|i| spinner_glyph(i as f32 / 6.0 + 0.01, true, false))
            .collect();
        assert_eq!(seq, ["◐", "◓", "◑", "◒"]);
        let asc: Vec<_> = (0..4)
            .map(|i| spinner_glyph(i as f32 / 6.0 + 0.01, true, true))
            .collect();
        assert_eq!(asc, ["|", "/", "-", "\\"]);
        assert_eq!(spinner_glyph(0.5, false, false), "◐");
        assert_eq!(spinner_glyph(f32::NAN, true, false), "◐");
        assert_eq!(cursor_pulse(0.3, false), 0.0);
        assert!(cursor_pulse(0.3, true) > 0.9);
    }

    #[test]
    fn fresh_app_is_settled() {
        let a = mapp(Screen::Thinking);
        let m = a.motion(5);
        assert_eq!(m.cortex, 1.0);
        assert_eq!(m.screen_in, 1.0);
        assert_eq!(m.send_pulse, 0.0);
        assert_eq!(m.border_sweep, 1.0);
        assert_eq!(m.expand, 0.0);
        assert_eq!(m.chip_glow, 1.0);
        assert_eq!(m.wing_in, [1.0, 1.0]);
        assert_eq!(mapp(Screen::Answering).motion(0).cortex, 0.0);
        assert!(!a.transition_in_flight(5));
    }

    #[test]
    fn screen_change_morphs_cortex_and_enters() {
        let mut a = mapp(Screen::Thinking);
        a.on_key_at(key(KeyCode::Char('3')), 1000);
        assert_eq!(a.screen, Screen::Answering);
        let (m0, mid, end) = (a.motion(1000), a.motion(1210), a.motion(1420));
        assert_eq!(m0.cortex, 1.0);
        assert_eq!(m0.screen_in, 0.0);
        assert_eq!(m0.prev_screen, Screen::Thinking);
        assert!((mid.cortex - 0.5).abs() < 1e-3, "{}", mid.cortex);
        assert!(mid.screen_in > 0.5 && mid.screen_in < 1.0);
        assert_eq!((end.cortex, end.screen_in), (0.0, 1.0));
        assert!(a.motion_live_at(1100));
        assert!(!a.motion_live_at(1421));
        // Idle <-> Thinking keeps the cortex put but still enters.
        let mut b = mapp(Screen::Idle);
        b.on_key_at(key(KeyCode::Char('2')), 0);
        assert_eq!(b.motion(50).cortex, 1.0);
        assert!(b.motion(50).screen_in < 1.0);
        assert!(b.transition_in_flight(100) && !b.transition_in_flight(241));
    }

    #[test]
    fn cortex_toggle_morphs_and_reverses_midway() {
        let mut a = mapp(Screen::Idle);
        let ctrl_b = KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL);
        a.on_key_at(ctrl_b, 0);
        assert!((a.motion(210).cortex - 0.5).abs() < 1e-3);
        assert_eq!(a.motion(420).cortex, 0.0);
        assert!(!a.motion_live_at(421));
        // Toggle back mid-way: starts from the current value, no jump.
        let mut b = mapp(Screen::Idle);
        b.on_key_at(ctrl_b, 0);
        let at = b.motion(210).cortex;
        b.on_key_at(ctrl_b, 210);
        assert!((b.motion(210).cortex - at).abs() < 1e-3);
        assert_eq!(b.motion(630).cortex, 1.0);
    }

    #[test]
    fn reduce_motion_is_instantly_settled() {
        let mut a = mapp(Screen::Thinking);
        a.animate = false;
        a.on_key_at(key(KeyCode::Char('3')), 0);
        let ctrl_b = KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL);
        a.on_key_at(ctrl_b, 0);
        a.on_key_at(key(KeyCode::Tab), 0);
        let m = a.motion(1);
        assert_eq!(m.cortex, 1.0, "answering default compact ^ toggled = hero");
        assert_eq!((m.screen_in, m.send_pulse, m.border_sweep), (1.0, 0.0, 1.0));
        assert_eq!(m.expand, 1.0);
        assert!(!a.motion_live_at(1));
        let st = a.brain_state(BrainMode::Hero, false);
        assert_eq!((st.morph, st.wake_pulse), (None, 0.0));
    }

    #[test]
    fn expand_eases_and_reverses_from_current_value() {
        let mut a = mapp(Screen::Answering);
        let tab = key(KeyCode::Tab);
        a.on_key_at(tab, 0);
        assert_eq!(a.motion(0).expand, 0.0);
        let mid = a.motion(110).expand;
        assert!(mid > 0.5 && mid < 1.0);
        assert_eq!(a.motion(220).expand, 1.0);
        let mut b = mapp(Screen::Answering);
        b.on_key_at(tab, 0);
        b.on_key_at(tab, 110);
        assert!((b.motion(110).expand - mid).abs() < 1e-3);
        assert!(b.motion(200).expand < mid);
        assert_eq!(b.motion(330).expand, 0.0);
        assert!(b.motion_live_at(200) && !b.motion_live_at(331));
    }

    #[test]
    fn send_pulse_and_border_sweep_after_enter() {
        let mut a = live_app(Screen::Idle).with_chat(ChatCfg {
            session: "s".into(),
            spool_dir: std::env::temp_dir(),
            relay: Some("t".into()),
        });
        for c in "hi".chars() {
            a.on_key_at(key(KeyCode::Char(c)), 0);
        }
        a.on_key_at(key(KeyCode::Enter), 1000);
        let mid = a.motion(1210);
        assert!(mid.send_pulse > 0.3 && mid.send_pulse < 0.6);
        assert!(mid.border_sweep > 0.4 && mid.border_sweep < 0.6);
        let st = a.brain_state(BrainMode::Hero, false);
        assert!(st.wake_pulse >= 0.0);
        assert_eq!(a.motion(1421).border_sweep, 1.0);
        assert!(a.motion(1421).send_pulse > 0.0);
        assert_eq!(a.motion(1500).send_pulse, 0.0);
        assert!(a.motion_live_at(1450) && !a.motion_live_at(1501));
    }

    #[test]
    fn chip_glow_only_for_disagreeing_answers() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), "a1", "text", 0);
        let mut a = chat_app(dir.path());
        a.on_telemetry_at(&envl(1, ready("a1", 0)), 1000);
        assert_eq!(a.motion(1100).chip_glow, 1.0);
        let mut b = chat_app(dir.path());
        b.on_telemetry_at(&envl(1, ready("a1", 2)), 1000);
        assert!(b.motion(1190).chip_glow > 0.4 && b.motion(1190).chip_glow < 0.6);
        assert_eq!(b.motion(1380).chip_glow, 1.0);
    }

    #[test]
    fn wing_in_restarts_when_headline_changes() {
        let mut a = live_app(Screen::Thinking);
        a.sync_live(1000);
        assert_eq!(
            a.motion(1000).wing_in,
            [1.0, 1.0],
            "first sighting is silent"
        );
        a.on_telemetry_at(&envl(1100, Event::Working { half: Half::Opus }), 1100);
        let m = a.motion(1100);
        assert_eq!(m.wing_in[0], 0.0);
        assert_eq!(m.wing_in[1], 1.0, "other half untouched");
        assert_eq!(a.wing_prev(Half::Opus), "Opus · ready");
        assert!(a.motion_live_at(1150));
        assert_eq!(a.motion(1320).wing_in[0], 1.0);
        // Same headline again: no restart.
        a.sync_live(1400);
        assert_eq!(a.motion(1400).wing_in[0], 1.0);
        // A later change restarts it.
        a.on_telemetry_at(&envl(2000, Event::Idle { half: Half::Opus }), 2000);
        assert_eq!(a.motion(2000).wing_in[0], 0.0);
    }

    #[test]
    fn app_cues_live_approval_once_and_stays_quiet_when_off() {
        let ap = |ts| {
            envl(
                ts,
                Event::ApprovalNeeded {
                    half: Half::Opus,
                    cmd: "ls".into(),
                },
            )
        };
        let mut off = chat_app(&std::env::temp_dir());
        off.on_telemetry_at(&ap(1000), 1000);
        assert!(off.take_cues().is_empty());
        let mut a = chat_app(&std::env::temp_dir());
        a.enable_cues();
        a.on_telemetry_at(&ap(1000), 1000);
        a.on_telemetry_at(&ap(1100), 1100); // same head again
        assert_eq!(a.take_cues(), vec![crate::sound::Cue::ApprovalNeeded]);
        let mut old = chat_app(&std::env::temp_dir());
        old.enable_cues();
        old.on_telemetry_at(&ap(1000), 1000 + crate::sound::STALE_MS + 1);
        assert!(old.take_cues().is_empty(), "replayed approval is quiet");
    }

    // -- approvals ------------------------------------------------------------

    use crate::approval::{ActOutcome, ApprovalJob, ApprovalResult, Classified, PromptShape};

    fn with_approval(cmd: &str, risky: Option<&str>) -> App {
        let dir = std::env::temp_dir();
        let mut a = chat_app(&dir);
        a.on_telemetry_at(
            &envl(
                1000,
                Event::ApprovalNeeded {
                    half: Half::Opus,
                    cmd: cmd.into(),
                },
            ),
            1000,
        );
        let jobs = a.take_approval_jobs();
        let seq = match &jobs[0] {
            ApprovalJob::Classify { seq, .. } => *seq,
            ApprovalJob::Act { .. } => panic!("unexpected job"),
        };
        a.on_approval_result(
            ApprovalResult::Classified {
                seq,
                terminal: Some("t1".into()),
                outcome: Ok(Classified {
                    shape: PromptShape::Standard {
                        approve_keys: vec!["1".into()],
                        deny_keys: vec!["esc".into()],
                    },
                    fingerprint: 5,
                    preview: Some(cmd.into()),
                    risk: risky.map(str::to_string),
                    cmd_hash: Some(crate::approval::fnv1a(cmd)),
                }),
            },
            1010,
        );
        a
    }

    fn alt(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
    }

    const LATER: u64 = 2000;

    #[test]
    fn typing_a_d_p_in_the_chat_box_only_types() {
        let mut a = with_approval("git push origin main", Some("push"));
        type_str(&mut a, "adpAD");
        assert_eq!(a.input(), "adpAD");
        assert!(a.take_approval_jobs().is_empty());
        assert!(a.peek_request.is_none());
        assert!(!a.approvals.is_armed(LATER));
    }

    #[test]
    fn alt_a_works_even_while_typing_and_leaves_the_text_alone() {
        let mut a = with_approval("ls", None);
        type_str(&mut a, "hi");
        a.on_key_at(alt('a'), LATER);
        assert_eq!(a.input(), "hi");
        let jobs = a.take_approval_jobs();
        assert!(matches!(jobs[..], [ApprovalJob::Act { .. }]));
    }

    #[test]
    fn esc_focuses_the_bar_then_plain_keys_act() {
        let mut a = with_approval("ls", None);
        a.on_key_at(key(KeyCode::Esc), LATER);
        assert!(!a.input_focused());
        assert!(a.approvals.bar_focused());
        a.on_key_at(key(KeyCode::Char('d')), LATER);
        let jobs = a.take_approval_jobs();
        assert!(matches!(jobs[..], [ApprovalJob::Act { .. }]));
        assert_eq!(a.input(), "");
    }

    #[test]
    fn enter_hands_the_keyboard_back_to_the_chat_box() {
        let mut a = with_approval("ls", None);
        a.on_key_at(key(KeyCode::Esc), LATER);
        a.on_key_at(key(KeyCode::Enter), LATER);
        assert!(a.input_focused() && !a.approvals.bar_focused());
        type_str(&mut a, "a");
        assert_eq!(a.input(), "a");
        assert!(a.take_approval_jobs().is_empty());
    }

    #[test]
    fn blurred_without_esc_on_the_bar_plain_a_does_nothing() {
        let mut a = with_approval("ls", None);
        // The chat box was blurred before the approval showed up: not enough.
        a.input_focused = false;
        a.on_key_at(key(KeyCode::Char('a')), LATER);
        assert!(a.take_approval_jobs().is_empty());
    }

    #[test]
    fn risky_approval_needs_two_presses_and_quit_keys_still_work() {
        let mut a = with_approval("git push origin main", Some("push"));
        a.on_key_at(alt('a'), LATER);
        assert!(a.take_approval_jobs().is_empty());
        a.on_key_at(alt('a'), LATER + 600);
        assert!(matches!(
            a.take_approval_jobs()[..],
            [ApprovalJob::Act { .. }]
        ));
        a.on_key_at(
            KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL),
            LATER + 700,
        );
        assert!(a.quit || a.exiting.is_some());
    }

    #[test]
    fn ambiguous_never_sends_and_peek_sets_the_request() {
        let dir = std::env::temp_dir();
        let mut a = chat_app(&dir);
        a.on_telemetry_at(
            &envl(
                1000,
                Event::ApprovalNeeded {
                    half: Half::Neon,
                    cmd: "run ls".into(),
                },
            ),
            1000,
        );
        let _ = a.take_approval_jobs();
        a.on_key_at(alt('a'), LATER);
        a.on_key_at(alt('d'), LATER);
        assert!(a.take_approval_jobs().is_empty());
        a.on_key_at(alt('p'), LATER);
        assert_eq!(a.peek_request, Some(Half::Neon));
        assert_eq!(a.peek_request.take(), Some(Half::Neon));
    }

    #[test]
    fn sent_result_and_clear_event_finish_the_approval() {
        let mut a = with_approval("ls", None);
        a.on_key_at(alt('a'), LATER);
        let ApprovalJob::Act { seq, .. } = a.take_approval_jobs().remove(0) else {
            panic!("expected an act job");
        };
        a.on_approval_result(
            ApprovalResult::Acted {
                seq,
                action: crate::approval::Action::Approve,
                outcome: ActOutcome::Sent,
            },
            LATER + 10,
        );
        assert!(a.approvals.head().unwrap().sent_ms.is_some());
        a.on_telemetry_at(
            &envl(LATER + 50, Event::ApprovalCleared { half: Half::Opus }),
            LATER + 50,
        );
        assert!(a.approvals.head().is_none());
    }

    #[test]
    fn bar_slide_counts_as_motion_only_in_flight() {
        let mut a = with_approval("ls", None);
        assert!(a.transition_in_flight(1100));
        assert!(!a.transition_in_flight(5000));
        a.animate = false;
        assert!(!a.transition_in_flight(1100), "reduced motion is settled");
    }

    #[test]
    fn ctrl_p_toggles_peek_and_swallows_typing() {
        let dir = std::env::temp_dir();
        let mut a = chat_app(&dir);
        let e0 = a.epoch();
        a.on_key_at(
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
            100,
        );
        assert!(a.peek.open);
        assert_ne!(a.epoch(), e0);
        assert_eq!(a.take_peek_jobs(), vec![PeekJob::Read { half: Half::Opus }]);

        type_str(&mut a, "xyz");
        assert_eq!(a.input(), "", "typing must not leak behind peek overlay");

        a.on_key_at(key(KeyCode::Tab), 150);
        assert_eq!(a.peek.half, Half::Neon);
        assert_eq!(a.take_peek_jobs(), vec![PeekJob::Read { half: Half::Neon }]);

        a.on_key_at(key(KeyCode::Char('o')), 200);
        assert_eq!(
            a.take_peek_jobs(),
            vec![PeekJob::OpenInHerdr { half: Half::Neon }]
        );

        a.on_key_at(key(KeyCode::Esc), 250);
        assert!(!a.peek.open);
    }

    fn alt_enter() -> KeyEvent {
        KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)
    }

    fn idle_both(a: &mut App, ms: u64) {
        for half in [Half::Opus, Half::Neon] {
            a.on_telemetry_at(
                &Envelope {
                    ts_ms: ms,
                    event: Event::Idle { half },
                },
                ms,
            );
        }
    }

    #[test]
    fn queued_message_is_delivered_in_order_when_both_halves_idle() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "first");
        a.on_key_at(key(KeyCode::Enter), 1);
        a.take_outbox();
        for (i, m) in ["second", "third"].iter().enumerate() {
            type_str(&mut a, m);
            a.on_key_at(key(KeyCode::Enter), 2 + i as u64);
        }
        assert_eq!(a.queued().len(), 2);
        assert!(a.take_outbox().is_empty());
        idle_both(&mut a, 10);
        let out = a.take_outbox();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "second");
        assert_eq!(a.queued(), ["third".to_string()]);
        // The delivered one makes the halves work again, so "third" keeps waiting.
        assert!(a.brains_working());
        idle_both(&mut a, 20);
        assert_eq!(a.take_outbox()[0].text, "third");
        assert!(a.queued().is_empty());
    }

    #[test]
    fn alt_enter_steers_now_and_ctrl_x_unqueues() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "go");
        a.on_key_at(key(KeyCode::Enter), 1);
        a.take_outbox();
        type_str(&mut a, "wait, use rust");
        a.on_key_at(alt_enter(), 2);
        let out = a.take_outbox();
        assert!(out[0].steer && out[0].dest == Dest::Relay);
        assert!(a.queued().is_empty());
        type_str(&mut a, "later");
        a.on_key_at(key(KeyCode::Enter), 3);
        assert_eq!(a.queued().len(), 1);
        a.on_key_at(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL), 4);
        assert!(a.queued().is_empty());
    }

    #[test]
    fn idle_alt_enter_is_still_a_newline() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "a");
        a.on_key_at(alt_enter(), 1);
        type_str(&mut a, "b");
        assert_eq!(a.input(), "a\nb");
        assert!(a.take_outbox().is_empty());
    }

    #[test]
    fn double_esc_interrupts_while_working_and_never_quits() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "go");
        a.on_key_at(key(KeyCode::Enter), 1);
        a.take_outbox();
        let t0 = Instant::now();
        a.on_key_when(key(KeyCode::Esc), 2, t0);
        assert!(
            a.input_focused(),
            "first Esc arms the stop, box stays focused"
        );
        assert_eq!(a.notice_at(2), Some("Esc again to stop"));
        assert_eq!(a.take_interrupts(), 0);
        a.on_key_when(key(KeyCode::Esc), 3, t0 + Duration::from_millis(400));
        assert_eq!(a.take_interrupts(), 1);
        assert!(!a.brains_working());
        assert!(!a.quit);
        assert_eq!(a.notice_at(3), Some("stopped"));
        assert!(a.input_focused(), "stopping keeps the box focused");
    }

    #[test]
    fn slow_double_esc_or_idle_halves_do_not_interrupt() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        let t0 = Instant::now();
        a.on_key_when(key(KeyCode::Esc), 1, t0);
        a.on_key_when(key(KeyCode::Esc), 2, t0 + Duration::from_millis(100));
        assert_eq!(a.take_interrupts(), 0);
        type_str(&mut a, "x");
        a.on_key_at(key(KeyCode::Enter), 3);
        a.on_key_when(key(KeyCode::Esc), 4, t0 + Duration::from_secs(10));
        a.on_key_when(key(KeyCode::Esc), 5, t0 + Duration::from_secs(12));
        assert_eq!(a.take_interrupts(), 0);
    }

    #[test]
    fn slash_commands_route_without_touching_the_chat_turns() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "/usage");
        a.on_key_at(key(KeyCode::Enter), 1);
        let out = a.take_outbox();
        assert_eq!(
            out.iter()
                .map(|o| (o.dest, o.text.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (Dest::Raw(Half::Opus), "/usage"),
                (Dest::Raw(Half::Neon), "/quota")
            ]
        );
        assert!(a.turns().is_empty() && a.screen == Screen::Idle);
        type_str(&mut a, "/frob");
        a.on_key_at(key(KeyCode::Enter), 2);
        assert!(a.take_outbox().is_empty());
        assert!(a.notice_at(2).unwrap().contains("nothing sent"));
        type_str(&mut a, "/help");
        a.on_key_at(key(KeyCode::Enter), 3);
        assert!(a.help_open());
    }

    #[test]
    fn cls_clears_the_view_only_and_clear_also_sends_to_both() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "hi");
        a.on_key_at(key(KeyCode::Enter), 1);
        a.take_outbox();
        idle_both(&mut a, 5);
        type_str(&mut a, "/cls");
        a.on_key_at(key(KeyCode::Enter), 6);
        assert!(a.turns().is_empty() && a.take_outbox().is_empty());
        type_str(&mut a, "again");
        a.on_key_at(key(KeyCode::Enter), 7);
        a.take_outbox();
        idle_both(&mut a, 8);
        type_str(&mut a, "/clear");
        a.on_key_at(key(KeyCode::Enter), 9);
        assert!(a.turns().is_empty());
        let out = a.take_outbox();
        assert_eq!(out.len(), 2, "both halves");
        assert_eq!(out[0].dest, Dest::Raw(Half::Opus));
        assert_eq!(out[1].dest, Dest::Raw(Half::Neon));
    }

    #[test]
    fn slash_menu_picks_with_keys_and_closes_with_esc() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "/co");
        assert_eq!(a.popup().unwrap().items.len(), 3);
        a.on_key_at(key(KeyCode::Down), 1);
        a.on_key_at(key(KeyCode::Tab), 2);
        assert_eq!(a.input(), "/cost");
        assert!(a.popup().is_none(), "exact match: Enter would send");
        a.input.set("/c");
        a.on_key_at(key(KeyCode::Esc), 3);
        assert!(a.input_focused(), "Esc closes the menu first");
        assert!(a.popup().is_none());
        a.on_key_at(key(KeyCode::Esc), 4);
        assert!(!a.input_focused());
    }

    #[test]
    fn at_menu_inserts_the_picked_path_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        a.cx.files
            .set(vec!["src/app.rs".into(), "docs/my notes.md".into()]);
        type_str(&mut a, "read @notes now");
        for _ in 0..4 {
            a.on_key_at(key(KeyCode::Left), 1);
        }
        assert_eq!(a.popup().unwrap().items[0].label, "my notes.md");
        a.on_key_at(key(KeyCode::Enter), 2);
        assert_eq!(a.input(), "read @\"docs/my notes.md\"  now");
    }

    #[test]
    fn c_copies_only_while_blurred_and_never_panics_without_a_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        // Focused: `c` is just a letter.
        a.on_key_at(key(KeyCode::Char('c')), 1);
        assert_eq!(a.input(), "c");
        a.on_key_at(key(KeyCode::Backspace), 1);
        a.on_key_at(key(KeyCode::Esc), 2);
        a.on_key_at(key(KeyCode::Char('c')), 3);
        assert_eq!(a.notice_at(3), Some("nothing to copy"));
    }

    #[test]
    fn async_attachment_result_inserts_chips_and_clears_note() {
        use crate::attachments::{AttachedItem, AttachmentResult};
        let mut a = live_app(Screen::Idle);
        a.on_key_at(key(KeyCode::Char('i')), 10);
        a.on_key_at(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL), 20);
        assert_eq!(a.input_note(), Some("reading clipboard…"));
        assert_eq!(a.take_attachment_jobs().len(), 1);

        a.on_attachment_result(AttachmentResult::Clipboard(Ok(AttachedItem {
            path: PathBuf::from("/tmp/paste-1.png"),
            is_image: true,
            seq: 1,
        })));
        assert_eq!(a.input_note(), None);
        assert_eq!(a.input_buf().chips().len(), 1);
        assert_eq!(a.input_buf().expand_chips().trim(), "/tmp/paste-1.png");
    }

    #[test]
    fn queue_clears_with_notice_when_a_half_goes_offline() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "first");
        a.on_key_at(key(KeyCode::Enter), 1);
        a.take_outbox();
        type_str(&mut a, "second");
        a.on_key_at(key(KeyCode::Enter), 2);
        assert_eq!(a.queued().len(), 1);
        a.on_telemetry_at(
            &Envelope {
                ts_ms: 3,
                event: Event::HalfLeft { half: Half::Neon },
            },
            3,
        );
        a.pump_queue(4);
        assert!(a.queued().is_empty());
        assert_eq!(a.notice_at(4), Some("a half went offline: queue cleared"));
        assert!(a.take_outbox().is_empty());
    }

    #[test]
    fn click_on_popup_row_picks_it_and_on_queue_x_removes_the_item() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        a.on_key_at(key(KeyCode::Char('/')), 1);
        assert!(a.popup().is_some());
        a.record_layout(|l| l.popup = Rect::new(2, 10, 30, 3));
        a.on_click(5, 10, 2);
        assert!(a.popup().is_none() || a.input() != "/");
        assert!(a.input().starts_with('/') && a.input().len() > 1);

        let mut b = chat_app(dir.path());
        type_str(&mut b, "go");
        b.on_key_at(key(KeyCode::Enter), 1);
        type_str(&mut b, "later");
        b.on_key_at(key(KeyCode::Enter), 2);
        assert_eq!(b.queued().len(), 1);
        b.record_layout(|l| {
            l.strip = Rect::new(0, 10, 40, 2);
            l.strip_items = 1;
        });
        // A click away from the right-hand mark leaves it; on the mark removes it.
        b.on_click(5, 11, 3);
        assert_eq!(b.queued().len(), 1);
        b.on_click(38, 11, 4);
        assert!(b.queued().is_empty());
    }

    #[test]
    fn queued_message_carries_the_expanded_image_path() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = chat_app(dir.path());
        type_str(&mut a, "go");
        a.on_key_at(key(KeyCode::Enter), 1);
        a.take_outbox();
        let img = dir.path().join("paste-1.png");
        a.on_attachment_result(crate::attachments::AttachmentResult::Clipboard(Ok(
            crate::attachments::AttachedItem {
                path: img.clone(),
                is_image: true,
                seq: 1,
            },
        )));
        a.on_key_at(key(KeyCode::Enter), 2);
        let q = a.queued();
        assert_eq!(q.len(), 1);
        assert!(q[0].contains(img.to_str().unwrap()), "{q:?}");
        assert!(!q[0].contains("[Image #1]"), "{q:?}");
    }
}

#[cfg(test)]
mod keys_tests;
