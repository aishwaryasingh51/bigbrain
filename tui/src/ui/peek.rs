//! In-TUI Peek modal overlay (`^p`): read-only view of Opus / Neon Herdr panes.

use super::{Pal, bold, put, trunc};
use crate::app::App;
use crate::telemetry::Half;
use crate::theme::{self, ColorTier};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, BorderType, Borders, Clear};
use unicode_width::UnicodeWidthStr;

/// Compute the centered modal rectangle (~88% width, ~82% height), clamped
/// gracefully to `area` on tiny terminals.
pub(crate) fn modal_rect(area: Rect) -> Rect {
    if area.width == 0 || area.height == 0 {
        return Rect::new(area.x, area.y, 0, 0);
    }
    let target_w = ((u32::from(area.width) * 88) / 100) as u16;
    let w = target_w.clamp(28, 132).min(area.width);
    let target_h = ((u32::from(area.height) * 88) / 100) as u16;
    let h = target_h.clamp(8, 46).min(area.height);
    let x = area.x + area.width.saturating_sub(w) / 2;
    let y = area.y + area.height.saturating_sub(h) / 2;
    Rect::new(x, y, w, h)
}

fn half_colour(app: &App, h: Half) -> Color {
    match h {
        Half::Opus => theme::CLAUDE,
        Half::Neon => {
            if app.stand_in() {
                theme::AMBER_SLATE
            } else {
                theme::GEMINI
            }
        }
    }
}

pub fn draw(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    let modal = modal_rect(area);
    if modal.width < 2 || modal.height < 2 {
        return;
    }

    app.fx.region(crate::fx::Region::Peek, modal);
    let dim = app.fx.scrim_dim(0.55, app.fx_enabled());
    crate::fx::draw_scrim_and_shadow(f.buffer_mut(), area, modal, dim, pal);
    f.render_widget(Clear, modal);

    let active_col = half_colour(app, app.peek.half);
    let mut block = Block::new()
        .style(pal.bg(theme::CARD))
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(pal.fg(active_col));
    if pal.tier == ColorTier::NoColor {
        block = block.border_style(Style::new());
    }
    let inner = block.inner(modal);
    f.render_widget(block, modal);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let buf = f.buffer_mut();
    let on_card = |c: Color| pal.fg(c).bg(pal.c(theme::CARD));

    // Layout inside the modal:
    // row 0: header
    // row 1 (if height >= 3): divider
    // middle: optional note + scrollable body
    // bottom row (if height >= 2): footer
    let header_y = inner.y;
    let has_footer = inner.height >= 2;
    let has_divider = inner.height >= 3;
    let footer_y = inner.bottom().saturating_sub(1);
    let mut body_y = inner.y + 1 + u16::from(has_divider);
    let body_end = if has_footer { footer_y } else { inner.bottom() };
    let pre_note_h = body_end.saturating_sub(body_y);

    // Header: [1] Opus  [2] Neon  (term)          FOLLOW / ↑N ↓M / refreshing...
    draw_header(buf, app, pal, inner, header_y, pre_note_h);

    if has_divider {
        // Hemisphere-tinted divider: warm on the Opus side, cool on the Neon
        // side, stronger towards the active half.
        let rule_ch = pal.glyph("─", "-");
        let last = f32::from(inner.width.max(2) - 1);
        let active = if app.peek.half == Half::Opus {
            0.0
        } else {
            1.0
        };
        for i in 0..inner.width {
            let t = f32::from(i) / last;
            let tint = theme::lerp(theme::CLAUDE, half_colour(app, Half::Neon), t);
            let near = 1.0 - (t - active).abs();
            let col = theme::lerp(theme::BORDER, tint, 0.22 + 0.38 * near * near);
            put(buf, inner, inner.x + i, inner.y + 1, rule_ch, on_card(col));
        }
    }

    if let Some(note) = &app.peek.note
        && body_end > body_y + 1
    {
        let msg = trunc(note, usize::from(inner.width));
        put(buf, inner, inner.x, body_y, &msg, on_card(theme::WARNING));
        body_y += 1;
    }

    let body_h = body_end.saturating_sub(body_y);
    if body_h > 0 {
        draw_body(buf, app, pal, inner, body_y, body_h);
    }

    if has_footer {
        let sep = pal.glyph("·", "|");
        let arrows = pal.glyph("↑/↓", "up/down");
        let footer = format!(
            "Tab/1/2 switch {sep} {arrows} scroll {sep} o open in Herdr {sep} r refresh {sep} Esc/^p close"
        );
        let text = trunc(&footer, usize::from(inner.width));
        put(buf, inner, inner.x, footer_y, &text, on_card(theme::KEY));
    }
}

fn draw_header(
    buf: &mut ratatui::buffer::Buffer,
    app: &App,
    pal: Pal,
    inner: Rect,
    y: u16,
    body_h_hint: u16,
) {
    let on_card = |c: Color| pal.fg(c).bg(pal.c(theme::CARD));
    let mut x = inner.x;

    let lw = app.live_wing(Half::Opus).zip(app.live_wing(Half::Neon));
    let (o_tone, n_tone, _no_pair) = super::wing_tones(app, lw.as_ref());
    let o_style = super::style_wing(Half::Opus, o_tone, pal, false, app.wing_amber(Half::Opus));
    let n_style = super::style_wing(Half::Neon, n_tone, pal, false, app.wing_amber(Half::Neon));
    let w_avail = usize::from(inner.width);
    let draw_tab = |buf: &mut ratatui::buffer::Buffer,
                    x: u16,
                    half: Half,
                    key: &str,
                    name: &str,
                    glyph: &str,
                    dot_col: Color|
     -> u16 {
        let active = app.peek.half == half;
        let bg = if active {
            pal.mix(theme::CARD, half_colour(app, half), 0.22)
        } else {
            pal.c(theme::CARD)
        };
        let base_st = if active {
            bold(pal.fg(half_colour(app, half)).bg(bg))
        } else {
            pal.fg(theme::MUTED).bg(bg)
        };
        let dot_st = pal.fg(dot_col).bg(bg);
        let pre = format!(" [{key}] ");
        let post = format!(" {name} ");
        let total = pre.width() + glyph.width() + post.width();
        if usize::from(x.saturating_sub(inner.x)) + total <= w_avail {
            put(buf, inner, x, y, &pre, base_st);
            let gx = x.saturating_add(pre.width() as u16);
            put(buf, inner, gx, y, glyph, dot_st);
            let nx = gx.saturating_add(glyph.width() as u16);
            put(buf, inner, nx, y, &post, base_st);
            return x.saturating_add(total as u16 + 1);
        }
        x
    };

    x = draw_tab(
        buf,
        x,
        Half::Opus,
        "1",
        "Opus",
        o_style.glyph,
        o_style.l1_col,
    );
    x = draw_tab(
        buf,
        x,
        Half::Neon,
        "2",
        "Neon",
        n_style.glyph,
        n_style.l1_col,
    );
    if let Some(term) = app.peek.active_terminal() {
        let term_lbl = format!("({term})");
        if usize::from(x.saturating_sub(inner.x)) + term_lbl.width() <= w_avail {
            put(buf, inner, x, y, &term_lbl, on_card(theme::MUTED));
            x = x.saturating_add(term_lbl.width() as u16 + 1);
        }
    }

    let lines = app.peek.active_lines();
    let badge = if app.peek.loading {
        "refreshing...".to_string()
    } else if app.peek.follow_bottom {
        "FOLLOW".to_string()
    } else {
        let vh = body_h_hint.max(1);
        let top = app.peek.top_line(vh);
        let below = lines.len().saturating_sub(top + usize::from(vh));
        format!(
            "{}{} {}{}",
            pal.glyph("↑", "^"),
            top,
            pal.glyph("↓", "v"),
            below
        )
    };
    let bw = badge.width() as u16;
    if inner.right() >= x + bw {
        put(
            buf,
            inner,
            inner.right() - bw,
            y,
            &badge,
            on_card(theme::MUTED),
        );
    }
}

fn draw_body(
    buf: &mut ratatui::buffer::Buffer,
    app: &App,
    pal: Pal,
    inner: Rect,
    y: u16,
    body_h: u16,
) {
    let on_card = |c: Color| pal.fg(c).bg(pal.c(theme::CARD));
    let lines = app.peek.active_lines();
    let w = usize::from(inner.width);

    if lines.is_empty() {
        let msg = if app.live.is_none() && app.peek.active_err().is_some() {
            "Run with --watch to peek live Herdr panes"
        } else if let Some(err) = app.peek.active_err() {
            err
        } else if app.peek.loading {
            "Reading pane..."
        } else {
            "(pane is empty)"
        };
        put(
            buf,
            inner,
            inner.x,
            y,
            &trunc(msg, w),
            on_card(theme::MUTED),
        );
        return;
    }

    let top = app.peek.top_line(body_h);
    let end = (top + usize::from(body_h)).min(lines.len());
    for (row, line) in lines[top..end].iter().enumerate() {
        put(
            buf,
            inner,
            inner.x,
            y + row as u16,
            &trunc(line, w),
            on_card(theme::TEXT),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Screen;
    use crate::headless::render_to_string;
    use crate::peek::PeekResult;
    use crate::telemetry::reducer::Reducer;
    use crate::theme::ColorTier;

    fn peek_app(ascii: bool) -> App {
        let mut a = App::new(Screen::Idle, 0.0, false, ascii, ColorTier::TrueColor)
            .with_live(Reducer::new());
        a.peek.open_overlay(Half::Opus, 100);
        a.peek.on_result(
            PeekResult::Screen {
                half: Half::Opus,
                terminal: Some("t5g".into()),
                lines: vec!["first line".into(), "second line".into()],
                err: None,
            },
            110,
        );
        a
    }

    #[test]
    fn renders_opus_and_neon_tabs_content_and_footer_at_140x40() {
        let mut a = peek_app(false);
        let out = render_to_string(&a, 140, 40);
        assert!(out.contains("[1]") && out.contains("Opus"));
        assert!(out.contains("[2]") && out.contains("Neon"));
        assert!(out.contains("(t5g)"));
        assert!(out.contains("FOLLOW"));
        assert!(out.contains("first line"));
        assert!(out.contains("second line"));
        assert!(out.contains("Esc/^p close"));

        a.peek.switch_half(Half::Neon, 200);
        a.peek.on_result(
            PeekResult::Screen {
                half: Half::Neon,
                terminal: Some("t9k".into()),
                lines: vec!["neon output".into()],
                err: None,
            },
            210,
        );
        let out_neon = render_to_string(&a, 140, 40);
        assert!(out_neon.contains("(t9k)"));
        assert!(out_neon.contains("neon output"));
    }

    #[test]
    fn renders_ascii_mode_and_demo_error_state() {
        let mut a = App::new(Screen::Idle, 0.0, false, true, ColorTier::Ansi16);
        a.peek.open_overlay(Half::Opus, 100);
        a.peek.on_result(
            PeekResult::Screen {
                half: Half::Opus,
                terminal: None,
                lines: Vec::new(),
                err: Some("no live Herdr session".into()),
            },
            100,
        );
        let out = render_to_string(&a, 100, 30);
        assert!(out.contains("Run with --watch to peek live Herdr panes"));
        assert!(out.contains("up/down scroll"));
        assert!(!out.contains('╭') && !out.contains('●') && !out.contains('↑'));
    }

    #[test]
    fn tiny_rects_never_panic() {
        let a = peek_app(false);
        let _ = render_to_string(&a, 12, 6);
        let _ = render_to_string(&a, 0, 0);
        assert_eq!(modal_rect(Rect::new(0, 0, 0, 0)), Rect::new(0, 0, 0, 0));
    }

    #[test]
    fn scroll_indicator_shows_offsets_when_scrolled_up() {
        let mut a = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor)
            .with_live(Reducer::new());
        a.peek.open_overlay(Half::Opus, 100);
        let lines: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
        a.peek.on_result(
            PeekResult::Screen {
                half: Half::Opus,
                terminal: Some("t1".into()),
                lines,
                err: None,
            },
            110,
        );
        a.peek.scroll_up(5, 20);
        let out = render_to_string(&a, 100, 30);
        assert!(out.contains('↑'));
        assert!(out.contains('↓'));
        assert!(!out.contains("FOLLOW"));
    }
}
