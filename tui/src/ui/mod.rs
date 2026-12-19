//! Screen drawing: shared pieces, size tiers and dispatch.

mod answering;
mod approval_bar;
mod extras;
mod idle;
mod mdext;
pub mod peek;
mod strip;
mod thinking;

use crate::app::{App, ExitMode, Screen, UiLayout};
use crate::brain::BrainMode;
use crate::telemetry::Half;
use crate::theme::{self, ColorTier};
use ratatui::Frame;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use std::time::Instant;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Size tiers from VISUAL.md section 9.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeTier {
    Full,
    CompactHero,
    HeaderOnly,
    Ultra,
}

pub fn size_tier(r: Rect) -> SizeTier {
    let (w, h) = (r.width, r.height);
    if w >= 116 && h >= 36 {
        SizeTier::Full
    } else if w >= 96 && h >= 28 {
        SizeTier::CompactHero
    } else if w >= 80 && h >= 22 {
        SizeTier::HeaderOnly
    } else {
        SizeTier::Ultra
    }
}

/// Colour helper that applies the active tier.
#[derive(Clone, Copy, Debug)]
pub struct Pal {
    pub tier: ColorTier,
    pub ascii: bool,
}

impl Pal {
    pub fn c(self, col: Color) -> Color {
        theme::map(self.tier, col)
    }
    pub fn fg(self, col: Color) -> Style {
        Style::new().fg(self.c(col))
    }
    pub fn bg(self, col: Color) -> Style {
        Style::new().bg(self.c(col))
    }
    /// Blend `a` toward `b` then map to the tier.
    pub fn mix(self, a: Color, b: Color, t: f32) -> Color {
        self.c(theme::lerp(a, b, t))
    }
    /// Smooth blends only look right with 24-bit or 256 colours.
    pub fn smooth(self) -> bool {
        matches!(self.tier, ColorTier::TrueColor | ColorTier::Color256)
    }
    /// Animated blend: smooth on rich tiers, snaps to `a` or `b` at the
    /// halfway point on 16-colour and no-colour terminals.
    pub fn tween(self, a: Color, b: Color, t: f32) -> Color {
        if self.smooth() {
            self.mix(a, b, t)
        } else {
            self.c(if t >= 0.5 { b } else { a })
        }
    }
    pub fn glyph(self, unicode: &'static str, ascii: &'static str) -> &'static str {
        if self.ascii { ascii } else { unicode }
    }
}

pub fn draw(f: &mut Frame, app: &App) {
    draw_at(f, app, Instant::now());
}

/// Draw the full UI at an explicit monotonic timestamp (used for deterministic quit/fade tests).
pub fn draw_at(f: &mut Frame, app: &App, now: Instant) {
    let area = f.area();
    let pal = Pal {
        tier: app.tier,
        ascii: app.ascii,
    };
    f.render_widget(Block::new().style(pal.bg(theme::BG)), area);
    // Screens report where they drew things (transcript, chat box, buttons).
    app.record_layout(|l| *l = UiLayout::default());
    match app.screen {
        Screen::Idle => idle::draw(f, app, pal, area),
        Screen::Thinking => thinking::draw(f, app, pal, area),
        Screen::Answering => answering::draw(f, app, pal, area),
    }
    extras::draw_transcript(f, app, pal);
    if app.peek.open {
        peek::draw(f, app, pal, area);
    }
    if app.help_open() {
        extras::draw_help(f, app, pal, area);
    }
    app.fx.post(f.buffer_mut(), area, crate::fx::Obs::of(app));
    if let Some((mode, p)) = app.exit_fade(now) {
        apply_exit_fade(f.buffer_mut(), area, pal, mode, p);
        if area.height >= 2 {
            draw_exit_status(f, pal, bottom_row(area), mode, p);
        }
    } else if let Some(rem) = app.quit_confirm_progress(now)
        && area.height >= 2
    {
        draw_quit_confirm(f, pal, bottom_row(area), rem);
    }
}

fn bottom_row(area: Rect) -> Rect {
    Rect::new(area.x, area.bottom() - 1, area.width, 1)
}

/// Hero if the screen defaults to hero (xor `^b`) and the terminal is big enough.
pub(crate) fn mode_for(app: &App, tier: SizeTier, default_hero: bool) -> BrainMode {
    let hero = default_hero ^ app.cortex_toggled;
    if hero && matches!(tier, SizeTier::Full | SizeTier::CompactHero) {
        BrainMode::Hero
    } else {
        BrainMode::Compact
    }
}

pub(crate) fn put(buf: &mut Buffer, area: Rect, x: u16, y: u16, s: &str, style: Style) {
    let area = area.intersection(buf.area);
    if y < area.y || y >= area.bottom() || x < area.x || x >= area.right() {
        return;
    }
    buf.set_stringn(x, y, s, usize::from(area.right() - x), style);
}

pub(crate) fn trunc(s: &str, n: usize) -> String {
    if s.width() <= n {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw + 1 > n {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

pub(crate) struct Wing<'a> {
    pub l1: &'a str,
    pub s1: Style,
    pub l2: &'a str,
    pub s2: Style,
}

/// Where each wing's text goes: `(left wing right edge, width)` and `(right wing start, width)`.
fn wing_slots(stage: Rect, half: u16) -> ((u16, usize), (u16, usize)) {
    let cx = stage.x + stage.width / 2;
    let end = cx.saturating_sub(half + 2);
    let l = usize::from(end.saturating_sub(stage.x + 2));
    let start = cx.saturating_add(half + 2);
    let r = usize::from(stage.right().saturating_sub(start + 2));
    ((end, l), (start, r))
}

/// Flanking wings. Foreground only, so the brain's glow shows through.
pub(crate) fn wings(buf: &mut Buffer, stage: Rect, y: u16, half: u16, left: Wing, right: Wing) {
    let ((end, avail), (start, ravail)) = wing_slots(stage, half);
    if avail >= 8 {
        for (i, (txt, st)) in [(left.l1, left.s1), (left.l2, left.s2)]
            .into_iter()
            .enumerate()
        {
            if txt.is_empty() {
                continue;
            }
            let t = trunc(txt, avail);
            let x = end.saturating_sub(t.width() as u16);
            put(buf, stage, x, y + i as u16, &t, st);
        }
    }
    if ravail >= 8 {
        for (i, (txt, st)) in [(right.l1, right.s1), (right.l2, right.s2)]
            .into_iter()
            .enumerate()
        {
            if txt.is_empty() {
                continue;
            }
            put(buf, stage, start, y + i as u16, &trunc(txt, ravail), st);
        }
    }
}

/// One headline mid-crossfade: the old text fades out over the first half,
/// the new one fades in over the second while settling one column inward,
/// and the status dot blooms bright then relaxes.
#[allow(clippy::too_many_arguments)]
fn head_fx(
    buf: &mut Buffer,
    stage: Rect,
    y: u16,
    half: u16,
    left_side: bool,
    pal: Pal,
    p: f32,
    prev: &str,
    head: &str,
    col: Color,
    bold_text: bool,
    dot: &'static str,
) {
    let ((end, lav), (start, rav)) = wing_slots(stage, half);
    let (x0, avail) = if left_side { (end, lav) } else { (start, rav) };
    if avail < 8 {
        return;
    }
    let draw = |buf: &mut Buffer, text: &str, shift: i32, c: Color, dotc: Color| {
        let full = trunc(&format!("{dot} {text}"), avail);
        let w = full.width() as i32;
        let base = if left_side {
            i32::from(x0) - w
        } else {
            i32::from(x0)
        };
        let x = (base + shift).clamp(0, i32::from(u16::MAX)) as u16;
        let mut st = Style::new().fg(c);
        if bold_text {
            st = bold(st);
        }
        put(buf, stage, x, y, &full, st);
        put(buf, stage, x, y, dot, st.fg(dotc));
    };
    if p < 0.5 {
        if !prev.is_empty() {
            let c = pal.tween(col, theme::BG, p / 0.5);
            draw(buf, prev, 0, c, c);
        }
    } else {
        let q = (p - 0.5) / 0.5;
        let c = pal.tween(theme::BG, col, q);
        // Outward is left for the left wing, right for the right wing.
        let shift = if q < 0.5 {
            if left_side { -1 } else { 1 }
        } else {
            0
        };
        let dotc = pal.tween(col, theme::TEXT, (1.0 - q) * 0.8);
        let dotc = if q < 0.1 { c } else { dotc };
        draw(buf, head, shift, c, dotc);
    }
}

/// [`wings`] plus headline crossfades with explicit per-half glyphs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wings_fx_glyphs(
    app: &App,
    pal: Pal,
    buf: &mut Buffer,
    stage: Rect,
    y: u16,
    half: u16,
    mut left: Wing,
    mut right: Wing,
    cols: [Color; 2],
    glyphs: [&'static str; 2],
) {
    let m = app.motion_now();
    let strip = |l: &str, g: &str| l.strip_prefix(g).unwrap_or(l).trim_start().to_string();
    let heads = [strip(left.l1, glyphs[0]), strip(right.l1, glyphs[1])];
    let fx = [m.wing_in[0] < 1.0, m.wing_in[1] < 1.0];
    let (lb, rb) = (
        left.s1.add_modifier.contains(Modifier::BOLD),
        right.s1.add_modifier.contains(Modifier::BOLD),
    );
    if fx[0] {
        left.l1 = "";
    }
    if fx[1] {
        right.l1 = "";
    }
    wings(buf, stage, y, half, left, right);
    if fx[0] {
        head_fx(
            buf,
            stage,
            y,
            half,
            true,
            pal,
            m.wing_in[0],
            app.wing_prev(Half::Opus),
            &heads[0],
            cols[0],
            lb,
            glyphs[0],
        );
    }
    if fx[1] {
        head_fx(
            buf,
            stage,
            y,
            half,
            false,
            pal,
            m.wing_in[1],
            app.wing_prev(Half::Neon),
            &heads[1],
            cols[1],
            rb,
            glyphs[1],
        );
    }
}

pub(crate) fn half_width(mode: BrainMode) -> u16 {
    match mode {
        BrainMode::Hero => 22,
        BrainMode::Compact => 9,
    }
}

/// Wing row for the current brain mode inside the stage.
pub(crate) fn wing_y(stage: Rect, mode: BrainMode) -> u16 {
    match mode {
        BrainMode::Hero => stage.y + (stage.height / 2).min(12),
        BrainMode::Compact => stage.y + stage.height / 2,
    }
}

pub(crate) fn chrome(f: &mut Frame, pal: Pal, area: Rect, right: &str) {
    chrome_tinted(f, pal, area, right, theme::MUTED);
}

pub(crate) fn chrome_tinted(f: &mut Frame, pal: Pal, area: Rect, right: &str, right_col: Color) {
    f.render_widget(Block::new().style(pal.bg(theme::CHROME_BAR)), area);
    let buf = f.buffer_mut();
    put(
        buf,
        area,
        area.x + 2,
        area.y,
        "bigbrain",
        pal.fg(theme::TEXT).bg(pal.c(theme::CHROME_BAR)),
    );
    let w = right.width() as u16;
    if area.width > w + 14 {
        put(
            buf,
            area,
            area.right() - w - 2,
            area.y,
            right,
            pal.fg(right_col).bg(pal.c(theme::CHROME_BAR)),
        );
    }
}

/// Visual styling for one half's wing (glyph, raw line-1 colour for crossfades, and styles).
pub(crate) struct WingStyle {
    pub glyph: &'static str,
    pub l1_col: Color,
    pub s1: Style,
    pub s2: Style,
}

/// Compute wing styling from a half's `WingTone`, screen brightness, and amber flag.
pub(crate) fn style_wing(
    half: Half,
    tone: crate::honest::WingTone,
    pal: Pal,
    bright: bool,
    amber: bool,
) -> WingStyle {
    use crate::honest::WingTone;
    let (base, hi) = match half {
        Half::Opus => (theme::CLAUDE, theme::CLAUDE_HI),
        Half::Neon => (theme::GEMINI, theme::GEMINI_HI),
    };
    let healthy_col = if bright {
        hi
    } else {
        theme::lerp(theme::lerp(base, hi, 0.4), theme::BG, 0.16)
    };
    let healthy_s2 = if amber {
        pal.fg(theme::AMBER_SLATE)
    } else {
        Style::new().fg(pal.mix(base, theme::BG, 0.62))
    };
    match tone {
        WingTone::Healthy => WingStyle {
            glyph: pal.glyph("●", "o"),
            l1_col: healthy_col,
            s1: bold(pal.fg(healthy_col)),
            s2: healthy_s2,
        },
        WingTone::Offline => WingStyle {
            glyph: pal.glyph("○", "-"),
            l1_col: theme::MUTED,
            s1: pal.fg(theme::MUTED),
            s2: pal.fg(theme::AMBER_SLATE),
        },
        WingTone::Attention => WingStyle {
            glyph: pal.glyph("◆", "!"),
            l1_col: theme::WARNING,
            s1: bold(pal.fg(theme::WARNING)),
            s2: pal.fg(theme::TEXT),
        },
        WingTone::StandIn => WingStyle {
            glyph: pal.glyph("◐", "~"),
            l1_col: theme::AMBER_SLATE,
            s1: bold(pal.fg(theme::AMBER_SLATE)),
            s2: if amber {
                pal.fg(theme::AMBER_SLATE)
            } else {
                Style::new().fg(pal.mix(theme::AMBER_SLATE, theme::BG, 0.4))
            },
        },
        WingTone::QuotaOut => WingStyle {
            glyph: pal.glyph("●", "o"),
            l1_col: healthy_col,
            s1: bold(pal.fg(healthy_col)),
            s2: pal.fg(theme::WARNING),
        },
        WingTone::QuotaUnknown => WingStyle {
            glyph: pal.glyph("●", "o"),
            l1_col: healthy_col,
            s1: bold(pal.fg(healthy_col)),
            s2: pal.fg(theme::MUTED),
        },
    }
}

pub(crate) type LiveWings = ((String, String), (String, String));

pub(crate) fn wing_tones(
    app: &App,
    lw: Option<&LiveWings>,
) -> (crate::honest::WingTone, crate::honest::WingTone, bool) {
    match lw {
        Some(((ol, oh), (nl, nh))) => (
            crate::honest::wing_tone(ol, oh, false, app.wing_amber(Half::Opus)),
            crate::honest::wing_tone(nl, nh, app.stand_in(), app.wing_amber(Half::Neon)),
            crate::honest::is_no_pair(ol, nl),
        ),
        None => (
            crate::honest::WingTone::Healthy,
            crate::honest::WingTone::Healthy,
            false,
        ),
    }
}

pub(crate) fn honest_chrome(
    o_tone: crate::honest::WingTone,
    n_tone: crate::honest::WingTone,
    no_pair: bool,
    pal: Pal,
) -> Option<(&'static str, Color)> {
    use crate::honest::WingTone;
    if no_pair {
        Some(("herdr · no pair", theme::AMBER_SLATE))
    } else if o_tone == WingTone::Attention || n_tone == WingTone::Attention {
        Some((
            pal.glyph("◆ attention needed", "! attention needed"),
            theme::WARNING,
        ))
    } else if o_tone == WingTone::Offline || n_tone == WingTone::Offline {
        Some(("herdr · 1/2 live", theme::AMBER_SLATE))
    } else {
        None
    }
}

pub(crate) fn footer_for(f: &mut Frame, app: &App, pal: Pal, area: Rect, focused_items: &[&str]) {
    // Only chat sessions toggle focus; demo and watch-only headless views keep
    // input_focused=false and show the screen's own footer items.
    if app.chat.is_some() && !app.input_focused() {
        let items: &[&str] = if !app.shortcuts_active() {
            // A draft is waiting: typing carries on in the box, nothing is a shortcut.
            if area.width >= 56 {
                &["type to resume", "^p peek", "^b cortex", "^q detach"]
            } else {
                &["type to resume", "^q detach"]
            }
        } else if area.width >= 66 {
            &[
                "i chat",
                "c copy",
                "? help",
                "^p peek",
                "^b cortex",
                "Q Q stop pair",
                "^q detach",
            ]
        } else if area.width >= 56 {
            &["i chat", "c copy", "? help", "^p peek", "^q detach"]
        } else {
            &["i chat", "? help", "^q detach"]
        };
        footer(f, pal, area, items);
        return;
    }
    // Typing in a chat: the send key follows the state, and the keys that are
    // easy to miss (new line, leaving the box) come last so narrow footers drop them first.
    let chat = app.chat.is_some();
    let working = chat && app.brains_working();
    let mut items: Vec<&str> = focused_items
        .iter()
        .map(|&i| {
            if working && i == "enter send" {
                "enter queue"
            } else {
                i
            }
        })
        .collect();
    if chat {
        // Add each hint only if the whole footer still fits: never clip mid-word.
        let width = |items: &[&str]| -> usize {
            items.iter().map(|i| i.width()).sum::<usize>() + 3 * items.len().saturating_sub(1)
        };
        let extras: &[&str] = if working {
            &["^s steer", "^j new line", "Esc leave"]
        } else {
            &["^j new line", "Esc leave"]
        };
        for extra in extras {
            items.push(extra);
            if width(&items) > usize::from(area.width) {
                items.pop();
                break;
            }
        }
    }
    footer(f, pal, area, &items);
}

/// Placeholder of an empty chat box while the halves work (or `None`).
pub(crate) fn working_placeholder(app: &App) -> Option<&'static str> {
    (app.chat.is_some() && app.brains_working())
        .then_some("Queue a follow-up · ^s steers now · Esc Esc stops")
}

/// Colour of a key cap in the footer; the help card uses the same.
pub(crate) fn footer_key_colour() -> Color {
    theme::lerp(theme::KEY, theme::TEXT, 0.4)
}

pub(crate) fn footer(f: &mut Frame, pal: Pal, area: Rect, items: &[&str]) {
    let max_w = usize::from(area.width);
    if max_w == 0 || items.is_empty() {
        return;
    }
    let sep = " · ";
    let sep_w = sep.width();
    let mut fitted: Vec<&str> = Vec::new();
    let mut used = 0usize;
    for (i, &it) in items.iter().enumerate() {
        let iw = it.width();
        let add = if i == 0 { iw } else { sep_w + iw };
        if i > 0 && used + add > max_w {
            break;
        }
        fitted.push(it);
        used += add;
    }
    let mut spans = Vec::new();
    for (i, it) in fitted.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(sep, pal.fg(theme::FAINT)));
        }
        let (k, rest) = it.split_once(' ').unwrap_or((it, ""));
        let cap = footer_key_colour();
        spans.push(Span::styled(k.to_string(), pal.fg(cap)));
        if !rest.is_empty() {
            spans.push(Span::styled(format!(" {rest}"), pal.fg(theme::FAINT)));
        }
    }
    f.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
        area,
    );
}

/// Most text rows the chat box shows before it scrolls inside.
const INPUT_MAX_ROWS: u16 = 5;
/// Show the character count once the text passes this share of the limit.
const COUNT_FROM: usize = crate::app::INPUT_MAX_CHARS * 4 / 5;

/// Width of the chat box in a slot `area` wide.
fn box_width(area: Rect) -> u16 {
    if area.width >= 10 {
        78.min(area.width - 4)
    } else {
        area.width
    }
}

/// Text columns of a chat box whose inside is `inner_w` wide: one cell of
/// padding, the "> " mark and one spare cell.
fn text_cols(inner_w: u16) -> usize {
    usize::from(inner_w).saturating_sub(4).max(1)
}

/// Rows the chat box grows upward past its 3-row slot (`area`): one per text
/// row up to INPUT_MAX_ROWS, on screens tall enough and with room above.
fn box_extra(app: &App, screen: Rect, area: Rect) -> u16 {
    if area.height >= 3 && screen.height >= 18 {
        let w = box_width(area);
        let rows = app.input_buf().rows(text_cols(w.saturating_sub(2))).len() as u16;
        let room = area.y.saturating_sub(screen.y + 3);
        (rows.min(INPUT_MAX_ROWS) - 1).min(room)
    } else {
        0
    }
}

/// Rows of the stop/queue strip between the chat box and the approval bar.
fn strip_rows(app: &App, screen: Rect, area: Rect, extra: u16) -> u16 {
    if screen.height < strip::min_screen_h() || app.chat.is_none() {
        return 0;
    }
    strip::rows(app, area.y.saturating_sub(extra + screen.y))
}

/// Rows docked above the chat box's slot: its growth, the stop/queue strip and
/// the approval bar. Screens with a transcript shrink it by this much so
/// nothing is hidden.
pub(crate) fn dock_rows(app: &App, screen: Rect, area: Rect) -> u16 {
    let extra = box_extra(app, screen, area);
    let strip = strip_rows(app, screen, area, extra);
    let bar = if app.approvals.head().is_some() {
        approval_bar::bar_height(
            area.y.saturating_sub(extra + strip + screen.y),
            box_width(area),
        )
    } else {
        0
    };
    extra + strip + bar
}

pub(crate) fn prompt_box(
    f: &mut Frame,
    app: &App,
    pal: Pal,
    area: Rect,
    placeholder: &str,
    accent: Color,
) {
    let w = box_width(area);
    let screen = f.area();
    let focused = app.input_focused();
    let input = app.input_buf();
    // The box grows upward (one row per text row, up to INPUT_MAX_ROWS) when the
    // screen is tall enough; otherwise it scrolls inside.
    let extra = box_extra(app, screen, area);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y - extra,
        w,
        area.height + extra,
    );
    // Brighter border while the box has the keyboard (only where it is plain).
    let border_col = if focused && accent == theme::BORDER {
        theme::KEY
    } else {
        accent
    };
    let mut block = Block::new().style(pal.bg(theme::FILL));
    if r.height >= 3 {
        block = block
            .borders(Borders::ALL)
            .border_type(if pal.ascii {
                BorderType::Plain
            } else {
                BorderType::Rounded
            })
            .border_style(pal.fg(border_col));
    }
    let inner = block.inner(r);
    f.render_widget(Clear, r);
    f.render_widget(block, r);
    let strip_h = strip_rows(app, screen, area, extra);
    if strip_h > 0 {
        let sr = Rect::new(r.x, r.y - strip_h, r.width, strip_h);
        strip::draw_strip(f, app, pal, sr);
        app.record_layout(|l| l.dock_top = Some(l.dock_top.map_or(sr.y, |t| t.min(sr.y))));
    }
    approval_bar::draw(
        f,
        app,
        pal,
        Rect::new(r.x, r.y - strip_h, r.width, r.height),
    );
    let m = app.motion_now();
    if r.height >= 3 && m.border_sweep < 1.0 {
        border_sweep(f.buffer_mut(), r, pal, accent, m.border_sweep);
    }
    // "> " mark one cell in from the border, then the text.
    let text_x = inner.x + 3.min(inner.width);
    let avail = text_cols(inner.width);
    let text_w = inner.right().saturating_sub(text_x).min(avail as u16);
    let text_rect = Rect::new(text_x, inner.y, text_w, inner.height);
    app.record_layout(|l| {
        l.chat = r;
        l.input_text = text_rect;
        l.dock_top = Some(l.dock_top.map_or(r.y, |t| t.min(r.y)));
    });
    put(
        f.buffer_mut(),
        inner,
        inner.x + u16::from(inner.width > 1),
        inner.y,
        pal.glyph("❯", ">"),
        pal.fg(theme::CLAUDE_HI),
    );
    let styled_text = Style::new().fg(pal.c(theme::TEXT));
    // Whitespace-only input (a stray newline) still counts as empty.
    if input.as_str().trim().is_empty() {
        let blurred_hint = (app.chat.is_some() && !focused).then_some(if app.shortcuts_active() {
            "Shortcuts on · press i or just start typing"
        } else {
            "Start typing to carry on"
        });
        let (text, col) = match app.send_error() {
            Some(e) if r.height < 3 => (e, theme::WARNING),
            _ => match blurred_hint {
                Some(h) => (h, theme::MUTED),
                // Working: the idle prompt would lie about what Enter does.
                None => (
                    working_placeholder(app).unwrap_or(placeholder),
                    theme::MUTED,
                ),
            },
        };
        put(
            f.buffer_mut(),
            inner,
            text_x,
            inner.y,
            &trunc(text, avail),
            pal.fg(col),
        );
    } else {
        // Keep the cursor row on screen, moving the window as little as possible.
        let rows = input.rows(avail);
        let vis = usize::from(inner.height).max(1);
        let (crow, _) = input.cursor_pos(avail);
        let mut top = input.view_top().min(rows.len().saturating_sub(vis));
        if crow < top {
            top = crow;
        } else if crow >= top + vis {
            top = crow + 1 - vis;
        }
        input.set_view_top(top);
        let chars: Vec<char> = input.as_str().chars().collect();
        let chips = input.chips();
        let mut chip_style = bold(pal.fg(theme::KEY));
        if pal.tier != theme::ColorTier::NoColor {
            chip_style = chip_style.bg(pal.c(theme::CARD));
        }
        for (i, row) in rows.iter().skip(top).take(vis).enumerate() {
            let y = inner.y + i as u16;
            let row_has_chip = chips.iter().any(|c| c.start < row.end && c.end > row.start);
            if !row_has_chip {
                let line: String = chars[row.start..row.end].iter().collect();
                put(f.buffer_mut(), inner, text_x, y, &line, styled_text);
                continue;
            }
            let mut x = text_x;
            let mut idx = row.start;
            while idx < row.end {
                let in_chip = chips.iter().any(|c| idx >= c.start && idx < c.end);
                let mut end = idx + 1;
                while end < row.end
                    && chips.iter().any(|c| end >= c.start && end < c.end) == in_chip
                {
                    end += 1;
                }
                let seg: String = chars[idx..end].iter().collect();
                let st = if in_chip { chip_style } else { styled_text };
                put(f.buffer_mut(), inner, x, y, &seg, st);
                x = x.saturating_add(seg.width() as u16);
                idx = end;
            }
        }
    }
    if focused && !app.peek.open && !app.help_open() && inner.height > 0 {
        let (crow, ccol) = input.cursor_pos(avail);
        let row = crow
            .saturating_sub(input.view_top())
            .min(usize::from(inner.height) - 1);
        let x = (usize::from(text_x) + ccol).min(usize::from(inner.right().saturating_sub(1)));
        f.set_cursor_position((x as u16, inner.y + row as u16));
    }
    if r.height >= 3 {
        // A message (error first) on the top border, the count on the bottom one.
        let note = app
            .send_error()
            .map(|e| (e, theme::WARNING))
            .or_else(|| app.input_note().map(|n| (n, theme::WARNING)))
            .or_else(|| {
                app.notice_at(crate::telemetry::now_ms())
                    .map(|n| (n, theme::KEY))
            });
        if let Some((e, col)) = note {
            let msg = format!(" {} ", trunc(e, usize::from(r.width).saturating_sub(6)));
            let x = r.right().saturating_sub(msg.width() as u16 + 2);
            put(
                f.buffer_mut(),
                r,
                x,
                r.y,
                &msg,
                pal.fg(col).bg(pal.c(theme::FILL)),
            );
        }
        let n = input.len();
        if n >= COUNT_FROM {
            let msg = format!(" {n}/{} ", crate::app::INPUT_MAX_CHARS);
            let x = r.right().saturating_sub(msg.width() as u16 + 2);
            let col = if n >= crate::app::INPUT_MAX_CHARS {
                theme::WARNING
            } else {
                theme::MUTED
            };
            put(
                f.buffer_mut(),
                r,
                x,
                r.bottom() - 1,
                &msg,
                pal.fg(col).bg(pal.c(theme::FILL)),
            );
        }
    }
    strip::draw_popup(f, app, pal, r);
}

/// Orange -> iris -> blue by position along the border (`t` 0..1).
fn sweep_colour(t: f32) -> Color {
    if t < 0.5 {
        theme::lerp(theme::CLAUDE, theme::IRIS, t * 2.0)
    } else {
        theme::lerp(theme::IRIS, theme::GEMINI, (t - 0.5) * 2.0)
    }
}

/// A bright segment travelling once clockwise round the border of `r`,
/// coloured by position and leaving the normal border colour behind.
/// On 16-colour and no-colour terminals the segment snaps to its position colour.
fn border_sweep(buf: &mut Buffer, r: Rect, pal: Pal, base: Color, p: f32) {
    if r.width < 2 || r.height < 2 || pal.tier == ColorTier::NoColor {
        return;
    }
    let (w, h) = (usize::from(r.width), usize::from(r.height));
    let per = 2 * (w + h) - 4;
    let seg = (per as f32 * 0.22).max(4.0);
    let head = crate::motion::ease_in_out_cubic(p) * (per as f32 + seg);
    for i in 0..per {
        // Clockwise from the top-left corner.
        let (x, y) = if i < w {
            (i, 0)
        } else if i < w + h - 1 {
            (w - 1, i - w + 1)
        } else if i < 2 * w + h - 2 {
            (w - 1 - (i - (w + h - 1) + 1), h - 1)
        } else {
            (0, h - 1 - (i - (2 * w + h - 2) + 1))
        };
        let d = head - i as f32;
        if !(0.0..seg).contains(&d) {
            continue;
        }
        // Brightest at the leading edge, trailing off behind it.
        let k = (1.0 - d / seg).powf(1.5);
        let target = sweep_colour(i as f32 / per as f32);
        let c = pal.tween(base, target, k);
        if let Some(cell) = buf.cell_mut((r.x + x as u16, r.y + y as u16)) {
            cell.set_fg(c);
        }
    }
}

/// Ultra-narrow single-row header: `● Opus  ◐  Neon ●`.
pub(crate) fn ultra_header(f: &mut Frame, pal: Pal, area: Rect) {
    let line = Line::from(vec![
        Span::styled(
            format!("{} Opus", pal.glyph("●", "o")),
            pal.fg(theme::CLAUDE),
        ),
        Span::styled(format!("  {}  ", pal.glyph("◐", "@")), pal.fg(theme::IRIS)),
        Span::styled(
            format!("Neon {}", pal.glyph("●", "o")),
            pal.fg(theme::GEMINI),
        ),
    ]);
    f.render_widget(
        Paragraph::new(line).alignment(Alignment::Center),
        Rect {
            height: area.height.min(1),
            ..area
        },
    );
}

fn banner_rank(tone: crate::honest::WingTone) -> Option<u8> {
    use crate::honest::WingTone;
    match tone {
        WingTone::Attention => Some(0),
        WingTone::Offline => Some(1),
        WingTone::StandIn => Some(2),
        WingTone::QuotaOut => Some(3),
        WingTone::Healthy | WingTone::QuotaUnknown => None,
    }
}

/// Centered degraded-state banner below `ultra_header` in Ultra tier.
pub(crate) fn ultra_honest_banner(f: &mut Frame, app: &App, pal: Pal, stage: Rect) {
    if app.live.is_none() || stage.height < 2 || stage.width == 0 {
        return;
    }
    let Some(((ol, oh), (nl, nh))) = app.live_wing(Half::Opus).zip(app.live_wing(Half::Neon))
    else {
        return;
    };
    let o_tone = crate::honest::wing_tone(&ol, &oh, false, app.wing_amber(Half::Opus));
    let n_tone = crate::honest::wing_tone(&nl, &nh, app.stand_in(), app.wing_amber(Half::Neon));
    let pick = match (banner_rank(o_tone), banner_rank(n_tone)) {
        (Some(ro), Some(rn)) if ro <= rn => (Half::Opus, o_tone, ol, oh),
        (Some(_), Some(_)) => (Half::Neon, n_tone, nl, nh),
        (Some(_), None) => (Half::Opus, o_tone, ol, oh),
        (None, Some(_)) => (Half::Neon, n_tone, nl, nh),
        (None, None) => return,
    };
    let (half, tone, label, hint) = pick;
    let ws = style_wing(half, tone, pal, false, app.wing_amber(half));
    let w = usize::from(stage.width);
    let line1 = Line::from(Span::styled(
        trunc(&format!("{} {label}", ws.glyph), w),
        ws.s1,
    ));
    f.render_widget(
        Paragraph::new(line1).alignment(Alignment::Center),
        Rect {
            x: stage.x,
            y: stage.y + 1,
            width: stage.width,
            height: 1,
        },
    );
    if stage.height >= 5 && !hint.is_empty() {
        let line2 = Line::from(Span::styled(trunc(&hint, w), ws.s2));
        f.render_widget(
            Paragraph::new(line2).alignment(Alignment::Center),
            Rect {
                x: stage.x,
                y: stage.y + 2,
                width: stage.width,
                height: 1,
            },
        );
    }
}

pub(crate) fn bold(s: Style) -> Style {
    s.add_modifier(Modifier::BOLD)
}

/// Replace the bottom footer row in-place with the Shift+Q teardown confirm pill.
fn draw_quit_confirm(f: &mut Frame, pal: Pal, row: Rect, rem: f32) {
    f.render_widget(Clear, row);
    f.render_widget(Block::new().style(pal.bg(theme::BG)), row);

    let lit = (rem * 4.0).ceil().clamp(0.0, 4.0) as usize;
    let dot_lit = pal.glyph("•", "*");
    let dot_spent = pal.glyph("·", ".");
    let lead = pal.glyph("●", "o");

    let mut spans = if row.width >= 60 {
        vec![
            Span::styled(lead, pal.fg(theme::CLAUDE_HI)),
            Span::styled(" Stop Opus & Neon?", bold(pal.fg(theme::BONE))),
            Span::styled("  ", pal.fg(theme::TEXT)),
            Span::styled("Q", bold(pal.fg(theme::WARNING))),
            Span::styled(" again to end pair", pal.fg(theme::TEXT)),
            Span::styled(" · ", pal.fg(theme::FAINT)),
            Span::styled("Esc", pal.fg(theme::KEY)),
            Span::styled(" cancel  ", pal.fg(theme::MUTED)),
        ]
    } else if row.width >= 38 {
        vec![
            Span::styled(lead, pal.fg(theme::CLAUDE_HI)),
            Span::styled(" Stop pair?", bold(pal.fg(theme::BONE))),
            Span::styled("  ", pal.fg(theme::TEXT)),
            Span::styled("Q", bold(pal.fg(theme::WARNING))),
            Span::styled(" again", pal.fg(theme::TEXT)),
            Span::styled(" · ", pal.fg(theme::FAINT)),
            Span::styled("Esc", pal.fg(theme::KEY)),
            Span::styled(" cancel  ", pal.fg(theme::MUTED)),
        ]
    } else if row.width >= 20 {
        vec![
            Span::styled(lead, pal.fg(theme::CLAUDE_HI)),
            Span::styled(" ", pal.fg(theme::TEXT)),
            Span::styled("Q", bold(pal.fg(theme::WARNING))),
            Span::styled(" stop", bold(pal.fg(theme::BONE))),
            Span::styled(" · ", pal.fg(theme::FAINT)),
            Span::styled("Esc", pal.fg(theme::KEY)),
            Span::styled("  ", pal.fg(theme::MUTED)),
        ]
    } else {
        vec![
            Span::styled("Q", bold(pal.fg(theme::WARNING))),
            Span::styled(" stop", bold(pal.fg(theme::BONE))),
        ]
    };

    if row.width >= 20 {
        if lit > 0 {
            spans.push(Span::styled(dot_lit.repeat(lit), pal.fg(theme::WARNING)));
        }
        if lit < 4 {
            spans.push(Span::styled(
                dot_spent.repeat(4 - lit),
                pal.fg(theme::FAINT),
            ));
        }
    }

    if pal.smooth() {
        let content_w: usize = spans.iter().map(|s| s.content.width()).sum();
        if content_w + 2 <= usize::from(row.width) {
            spans.insert(0, Span::raw(" "));
            spans.push(Span::raw(" "));
        }
        let card = pal.c(theme::CARD);
        for s in &mut spans {
            s.style = s.style.bg(card);
        }
    }

    f.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
        row,
    );
}

fn dim_cell(cell: &mut Cell, pal: Pal, t: f32) {
    match pal.tier {
        ColorTier::TrueColor => {
            if let Color::Rgb(..) = cell.fg {
                cell.set_fg(theme::lerp(cell.fg, theme::BG, t));
            }
            if let Color::Rgb(..) = cell.bg {
                cell.set_bg(theme::lerp(cell.bg, theme::BG, t));
            }
        }
        ColorTier::Color256 => {
            if t >= 0.35 {
                cell.modifier.insert(Modifier::DIM);
            }
            if t >= 0.78 {
                cell.set_fg(pal.c(theme::BG));
            }
        }
        ColorTier::Ansi16 => {
            if t >= 0.45 {
                cell.modifier.insert(Modifier::DIM);
            }
        }
        ColorTier::NoColor => {}
    }
}

/// Post-draw exit fade: uniform ease-out dim for Detach, inward cortical
/// cool-down collapse for Teardown.
fn apply_exit_fade(buf: &mut Buffer, area: Rect, pal: Pal, mode: ExitMode, p: f32) {
    let area = area.intersection(buf.area);
    if area.is_empty() || pal.tier == ColorTier::NoColor {
        return;
    }
    let p = p.clamp(0.0, 1.0);
    let cx = f32::from(area.x) + f32::from(area.width) / 2.0;
    let half_w = (f32::from(area.width) / 2.0).max(1.0);
    let uniform_t = (1.0 - (1.0 - p).powi(2)) * 0.92;

    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let t = match mode {
                ExitMode::Detach => uniform_t,
                ExitMode::Teardown => {
                    let edge = ((f32::from(x) - cx).abs() / half_w).clamp(0.0, 1.0);
                    let local_p = (p * 1.45 - (1.0 - edge) * 0.45).clamp(0.0, 1.0);
                    (1.0 - (1.0 - local_p).powi(2)) * 0.95
                }
            };
            if let Some(cell) = buf.cell_mut((x, y)) {
                dim_cell(cell, pal, t);
            }
        }
    }
}

/// Quiet centered exit status line on the bottom row after the fade pass.
fn draw_exit_status(f: &mut Frame, pal: Pal, row: Rect, mode: ExitMode, p: f32) {
    f.render_widget(Clear, row);
    f.render_widget(Block::new().style(pal.bg(theme::BG)), row);

    let dot = pal.glyph("●", "o");
    let (dot_raw, text_raw, dim_start, msg) = match mode {
        ExitMode::Detach => {
            let msg = if row.width >= 44 {
                pal.glyph(
                    "Detaching — Opus & Neon stay live",
                    "Detaching - Opus & Neon stay live",
                )
            } else {
                pal.glyph("Detaching…", "Detaching...")
            };
            (theme::GEMINI_HI, theme::MUTED, 0.65, msg)
        }
        ExitMode::Teardown => {
            let msg = if row.width >= 28 {
                pal.glyph("Stopping Opus & Neon…", "Stopping Opus & Neon...")
            } else {
                pal.glyph("Stopping…", "Stopping...")
            };
            (theme::CLAUDE_HI, theme::BONE, 0.75, msg)
        }
    };
    let dim = if p > dim_start {
        ((p - dim_start) / (1.0 - dim_start)).clamp(0.0, 1.0) * 0.65
    } else {
        0.0
    };
    let dot_col = pal.tween(dot_raw, theme::BG, dim);
    let text_col = pal.tween(text_raw, theme::BG, dim);

    let line = Line::from(vec![
        Span::styled(dot, Style::new().fg(dot_col)),
        Span::styled(format!(" {msg}"), Style::new().fg(text_col)),
    ]);
    f.render_widget(Paragraph::new(line).alignment(Alignment::Center), row);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ChatCfg;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::time::Duration;

    fn render_at(app: &App, w: u16, h: u16, now: Instant) -> Buffer {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).expect("terminal");
        term.draw(|f| draw_at(f, app, now)).expect("draw");
        term.backend().buffer().clone()
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        let mut s = String::new();
        for x in 0..buf.area.width {
            s.push_str(buf[(x, y)].symbol());
        }
        s
    }

    fn all_text(buf: &Buffer) -> String {
        (0..buf.area.height)
            .map(|y| row_text(buf, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn chat_app(screen: Screen, ascii: bool, tier: ColorTier) -> App {
        let mut a = App::new(screen, 0.5, true, ascii, tier).with_chat(ChatCfg {
            session: "test-session".into(),
            spool_dir: std::env::temp_dir(),
            relay: None,
        });
        a.ascii = ascii;
        a.tier = tier;
        a
    }

    fn rgb_dist_to_bg(c: Color) -> u32 {
        match (c, theme::BG) {
            (Color::Rgb(r, g, b), Color::Rgb(br, bg, bb)) => {
                (i32::from(r) - i32::from(br)).pow(2) as u32
                    + (i32::from(g) - i32::from(bg)).pow(2) as u32
                    + (i32::from(b) - i32::from(bb)).pow(2) as u32
            }
            _ => panic!("expected Color::Rgb, got {c:?}"),
        }
    }

    #[test]
    fn focused_vs_blurred_footer() {
        let now = Instant::now();
        let mut a = chat_app(Screen::Idle, false, ColorTier::TrueColor);
        let focused = row_text(&render_at(&a, 80, 24, now), 23);
        assert!(focused.contains("enter send"), "{focused}");
        assert!(focused.contains("^b focus cortex"), "{focused}");
        let roomy = row_text(&render_at(&a, 120, 24, now), 23);
        assert!(roomy.contains("^j new line"), "{roomy}");
        assert!(roomy.contains("Esc leave"), "{roomy}");

        a.on_key_when(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), 0, now);
        assert!(!a.input_focused());
        let blurred_wide = row_text(&render_at(&a, 80, 24, now), 23);
        assert!(blurred_wide.contains("^q detach"), "{blurred_wide}");
        assert!(blurred_wide.contains("Q Q stop pair"), "{blurred_wide}");
        assert!(blurred_wide.contains("c copy"), "{blurred_wide}");
        assert!(blurred_wide.contains("^b cortex"), "{blurred_wide}");

        let blurred_narrow = row_text(&render_at(&a, 48, 24, now), 23);
        assert!(blurred_narrow.contains("^q detach"), "{blurred_narrow}");
        assert!(
            !blurred_narrow.contains("Q Q stop pair"),
            "{blurred_narrow}"
        );
    }

    #[test]
    fn quit_confirm_bar_decays_dots_and_handles_ascii_and_narrow() {
        let t0 = Instant::now();
        let mut a = chat_app(Screen::Idle, false, ColorTier::TrueColor);
        a.on_key_when(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), 0, t0);
        a.on_key_when(
            KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT),
            0,
            t0,
        );

        let full = row_text(&render_at(&a, 80, 24, t0 + Duration::from_millis(100)), 23);
        assert!(full.contains("Stop Opus & Neon?"), "{full}");
        assert!(full.contains("••••"), "{full}");

        let half = row_text(&render_at(&a, 80, 24, t0 + Duration::from_millis(2000)), 23);
        assert!(half.contains("••··"), "{half}");

        a.ascii = true;
        let ascii_half = row_text(&render_at(&a, 80, 24, t0 + Duration::from_millis(2000)), 23);
        assert!(ascii_half.contains("o Stop Opus & Neon?"), "{ascii_half}");
        assert!(ascii_half.contains("**.."), "{ascii_half}");

        a.ascii = false;
        for (w, h) in [(36, 10), (24, 8), (18, 6)] {
            let buf = render_at(&a, w, h, t0 + Duration::from_millis(500));
            let last = row_text(&buf, h - 1);
            assert!(last.contains("Q stop"), "{w}x{h}: {last}");
        }
    }

    #[test]
    fn detach_fade_dims_truecolor_uniformly_and_shows_status() {
        let t0 = Instant::now();
        let mut a = chat_app(Screen::Idle, false, ColorTier::TrueColor);
        let before = render_at(&a, 80, 24, t0);
        a.request_exit(ExitMode::Detach, false, t0);
        let mid = render_at(&a, 80, 24, t0 + Duration::from_millis(80));

        let last = row_text(&mid, 23);
        assert!(last.contains("Detaching"), "{last}");

        // Sample a non-BG foreground cell on the chrome bar (y=0, x=2 "bigbrain").
        assert!(
            rgb_dist_to_bg(mid[(2, 0)].fg) < rgb_dist_to_bg(before[(2, 0)].fg),
            "expected cell fg to dim toward BG"
        );
    }

    #[test]
    fn teardown_fade_cools_outer_cortex_before_midline() {
        let t0 = Instant::now();
        let mut a = chat_app(Screen::Idle, false, ColorTier::TrueColor);
        a.request_exit(ExitMode::Teardown, false, t0);
        // Mid-fade (~50% of 220ms).
        let mid = render_at(&a, 80, 24, t0 + Duration::from_millis(110));
        let last = row_text(&mid, 23);
        assert!(last.contains("Stopping Opus & Neon"), "{last}");

        // Compare two cells on the chrome bar (y=0) that start with the same CHROME_BAR bg:
        // an outer cell (x=0) vs a midline cell (x=40).
        let outer_dist = rgb_dist_to_bg(mid[(0, 0)].bg);
        let center_dist = rgb_dist_to_bg(mid[(40, 0)].bg);
        assert!(
            outer_dist < center_dist,
            "expected outer edge ({outer_dist}) closer to BG than center ({center_dist})"
        );
    }

    #[test]
    fn exit_fades_across_all_color_tiers_never_panic() {
        let t0 = Instant::now();
        for tier in [
            ColorTier::TrueColor,
            ColorTier::Color256,
            ColorTier::Ansi16,
            ColorTier::NoColor,
        ] {
            for mode in [ExitMode::Detach, ExitMode::Teardown] {
                let mut a = chat_app(Screen::Thinking, false, tier);
                a.request_exit(mode, false, t0);
                let buf = render_at(&a, 80, 24, t0 + Duration::from_millis(120));
                let text = all_text(&buf);
                assert!(!text.is_empty());
            }
        }
    }

    fn live_app(screen: Screen, ascii: bool, events: Vec<crate::telemetry::Event>) -> App {
        use crate::telemetry::{Envelope, reducer::Reducer};
        let mut r = Reducer::new();
        for (i, event) in events.into_iter().enumerate() {
            r.apply(&Envelope {
                ts_ms: (i as u64 + 1) * 1000,
                event,
            });
        }
        let mut a = App::new(screen, 0.5, false, ascii, ColorTier::TrueColor).with_live(r);
        a.ascii = ascii;
        a
    }

    fn find_text(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
        for y in 0..buf.area.height {
            let row = row_text(buf, y);
            if let Some(byte_idx) = row.find(needle) {
                let x = row[..byte_idx].width() as u16;
                return Some((x, y));
            }
        }
        None
    }

    #[test]
    fn honest_no_pair_renders_hollow_glyphs_chrome_and_footer() {
        use crate::telemetry::Event;
        let now = Instant::now();
        let events = vec![
            Event::TelemetryDegraded {
                half: Half::Opus,
                reason: "no pair".into(),
            },
            Event::TelemetryDegraded {
                half: Half::Neon,
                reason: "no pair".into(),
            },
        ];

        let a = live_app(Screen::Idle, false, events.clone());
        let buf = render_at(&a, 120, 40, now);
        let text = all_text(&buf);
        assert!(text.contains("○ No Big Brain pair running"), "{text}");
        assert!(text.contains("○ Neon · not running"), "{text}");
        assert!(row_text(&buf, 0).contains("herdr · no pair"));
        let foot = row_text(&buf, 39);
        assert!(foot.contains("no pair"), "{foot}");
        assert!(!foot.contains("herdr linked"), "{foot}");
        let (gx, gy) = find_text(&buf, "○ No Big Brain pair running").unwrap();
        assert_eq!(buf[(gx, gy)].fg, theme::MUTED);

        let a_ascii = live_app(Screen::Idle, true, events);
        let buf_ascii = render_at(&a_ascii, 120, 40, now);
        let text_ascii = all_text(&buf_ascii);
        assert!(
            text_ascii.contains("- No Big Brain pair running"),
            "{text_ascii}"
        );
        assert!(text_ascii.contains("- Neon · not running"), "{text_ascii}");
    }

    #[test]
    fn honest_neon_left_shows_one_of_two_live() {
        use crate::telemetry::Event;
        let now = Instant::now();
        let a = live_app(
            Screen::Idle,
            false,
            vec![
                Event::Working { half: Half::Opus },
                Event::HalfLeft { half: Half::Neon },
            ],
        );
        let buf = render_at(&a, 120, 40, now);
        let text = all_text(&buf);
        assert!(text.contains("● Opus · working"), "{text}");
        assert!(text.contains("○ Neon left"), "{text}");
        assert!(row_text(&buf, 0).contains("herdr · 1/2 live"));
        let (nx, ny) = find_text(&buf, "○ Neon left").unwrap();
        assert_eq!(buf[(nx, ny)].fg, theme::MUTED);
    }

    #[test]
    fn honest_attention_auth_and_trust_on_idle_and_thinking() {
        use crate::telemetry::Event;
        let now = Instant::now();
        for (reason, expected_label) in [
            ("auth", "◆ Neon needs sign-in"),
            ("trust", "◆ Neon asks to trust this folder"),
        ] {
            for screen in [Screen::Idle, Screen::Thinking] {
                let a = live_app(
                    screen,
                    false,
                    vec![Event::Blocked {
                        half: Half::Neon,
                        reason: reason.into(),
                    }],
                );
                let buf = render_at(&a, 120, 40, now);
                let text = all_text(&buf);
                assert!(text.contains(expected_label), "{screen:?}: {text}");
                let (lx, ly) = find_text(&buf, expected_label).unwrap();
                assert_eq!(buf[(lx, ly)].fg, theme::WARNING);
                let (hx, hy) = find_text(&buf, "^p peek to answer in her pane").unwrap();
                assert_eq!(buf[(hx, hy)].fg, theme::TEXT);
                assert!(row_text(&buf, 0).contains("◆ attention needed"));
            }
        }

        let a_ascii = live_app(
            Screen::Idle,
            true,
            vec![Event::Blocked {
                half: Half::Opus,
                reason: "auth".into(),
            }],
        );
        let buf_ascii = render_at(&a_ascii, 120, 40, now);
        assert!(all_text(&buf_ascii).contains("! Opus needs sign-in"));
        assert!(row_text(&buf_ascii, 0).contains("! attention needed"));
    }

    #[test]
    fn honest_stand_in_on_idle_and_thinking() {
        use crate::telemetry::Event;
        let now = Instant::now();
        for screen in [Screen::Idle, Screen::Thinking] {
            let a = live_app(
                screen,
                false,
                vec![Event::StandIn {
                    active: true,
                    model: None,
                }],
            );
            let buf = render_at(&a, 120, 40, now);
            let (sx, sy) = find_text(&buf, "◐ Neon · stand-in (Sonnet)").unwrap();
            assert_eq!(buf[(sx, sy)].fg, theme::AMBER_SLATE);
        }
        let a_ascii = live_app(
            Screen::Thinking,
            true,
            vec![Event::StandIn {
                active: true,
                model: None,
            }],
        );
        let buf_ascii = render_at(&a_ascii, 120, 40, now);
        assert!(all_text(&buf_ascii).contains("~ Neon · stand-in (Sonnet)"));
    }

    #[test]
    fn honest_quota_out_vs_quota_stale_line2_colors() {
        use crate::brain::Pool;
        use crate::telemetry::Event;
        let now = Instant::now();
        let a_out = live_app(
            Screen::Idle,
            false,
            vec![Event::Quota {
                pool: Pool::Claude,
                remaining_pct: Some(0),
                stale: false,
                resets_at: None,
            }],
        );
        let buf_out = render_at(&a_out, 120, 40, now);
        let (qx, qy) = find_text(&buf_out, "out of quota").unwrap();
        assert_eq!(buf_out[(qx, qy)].fg, theme::WARNING);

        let a_stale = live_app(
            Screen::Idle,
            false,
            vec![Event::Quota {
                pool: Pool::Gemini,
                remaining_pct: Some(50),
                stale: true,
                resets_at: None,
            }],
        );
        let buf_stale = render_at(&a_stale, 120, 40, now);
        let (sx, sy) = find_text(&buf_stale, "quota ?").unwrap();
        assert_eq!(buf_stale[(sx, sy)].fg, theme::MUTED);
    }

    #[test]
    fn ultra_tier_honest_banner_draws_degraded_and_stays_clean_when_healthy() {
        use crate::telemetry::Event;
        let now = Instant::now();
        for screen in [Screen::Idle, Screen::Thinking] {
            let healthy = live_app(screen, false, vec![Event::Working { half: Half::Opus }]);
            let buf_h = render_at(&healthy, 60, 16, now);
            let text_h = all_text(&buf_h);
            assert!(!text_h.contains("needs sign-in"), "{text_h}");
            assert!(!text_h.contains("No Big Brain pair"), "{text_h}");
            assert!(!text_h.contains("stand-in"), "{text_h}");

            let blocked = live_app(
                screen,
                false,
                vec![Event::Blocked {
                    half: Half::Neon,
                    reason: "auth".into(),
                }],
            );
            let buf_b = render_at(&blocked, 60, 16, now);
            let text_b = all_text(&buf_b);
            assert!(text_b.contains("◆ Neon needs sign-in"), "{text_b}");
            assert!(text_b.contains("^p peek to answer in her pane"), "{text_b}");
        }
    }

    #[test]
    fn footer_drops_whole_segments_instead_of_clipping_mid_word() {
        let pal = Pal {
            tier: ColorTier::TrueColor,
            ascii: false,
        };
        let items = &[
            "enter send",
            "^p peek panes",
            "^b focus cortex",
            "herdr linked",
        ];
        for width in [40u16, 20u16] {
            let area = Rect::new(0, 0, width, 1);
            let mut term =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 1)).unwrap();
            term.draw(|f| footer(f, pal, area, items)).unwrap();
            let rendered = row_text(term.backend().buffer(), 0);
            let trimmed = rendered.trim();
            assert!(!trimmed.is_empty());
            for seg in trimmed.split(" · ") {
                assert!(
                    items.contains(&seg),
                    "width {width}: segment {seg:?} was clipped mid-word in {trimmed:?}"
                );
            }
        }
    }

    #[test]
    fn prompt_box_styles_only_real_chip_spans() {
        let mut a = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor);
        a.set_input_focused_for_test(true);
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("x.png");
        std::fs::write(&img, b"png").unwrap();
        // Insert a real chip via InputBuf, then type literal "[Image #1]"
        assert!(a.input_buf_mut().insert_chip("[Image #1]", img, true));
        for ch in " [Image #1]".chars() {
            a.on_key_at(
                crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Char(ch),
                    crossterm::event::KeyModifiers::NONE,
                ),
                1,
            );
        }
        let pal = Pal {
            tier: ColorTier::TrueColor,
            ascii: false,
        };
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 5)).unwrap();
        term.draw(|f| prompt_box(f, &a, pal, Rect::new(0, 1, 80, 3), "", theme::BORDER))
            .unwrap();
        let buf = term.backend().buffer();
        let row = row_text(buf, 2);
        let first = row.find("[Image #1]").expect("first chip") as u16;
        let second = row[usize::from(first) + 10..]
            .find("[Image #1]")
            .expect("literal text") as u16
            + first
            + 10;
        assert_eq!(buf[(first, 2)].bg, theme::CARD);
        assert_eq!(buf[(first, 2)].fg, theme::KEY);
        assert_eq!(buf[(second, 2)].bg, theme::FILL);
        assert_eq!(buf[(second, 2)].fg, theme::TEXT);
    }

    #[test]
    fn thinking_dock_reserves_space_for_queue_strip_and_approval_bar() {
        use crate::telemetry::{Event, Half};
        let mut a = live_app(
            Screen::Thinking,
            false,
            vec![
                Event::Working { half: Half::Opus },
                Event::Working { half: Half::Neon },
            ],
        );
        let area = Rect::new(0, 0, 140, 40);
        let prompt = Rect::new(0, 35, 140, 3);
        let base_dock = dock_rows(&a, area, prompt);
        assert_eq!(base_dock, 0, "demo app without chat/approval has no dock");

        a.approvals.on_event(
            &Event::ApprovalNeeded {
                half: Half::Opus,
                cmd: "echo hi".into(),
            },
            1,
        );
        let with_approval = dock_rows(&a, area, prompt);
        assert_eq!(with_approval, 3, "approval card adds 3 rows to dock");
        let now = Instant::now();
        let buf = render_at(&a, 140, 40, now);
        let dock_top = a.ui_layout().dock_top.expect("approval bar sets dock_top");
        assert!(
            dock_top <= prompt.y - 3,
            "approval bar top {dock_top} should be at or above prompt.y - 3 ({})",
            prompt.y - 3
        );
        assert!(all_text(&buf).contains("echo hi"));
    }
}
