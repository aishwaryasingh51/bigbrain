use super::*;
use crate::app::spinner_glyph;
use crate::telemetry::Half;
use ratatui::layout::{Constraint, Layout};

pub fn draw(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    let tier = size_tier(area);
    let [top, strip, stage, prompt, _gap, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let lw = app.live_wing(Half::Opus).zip(app.live_wing(Half::Neon));
    let (o_tone, n_tone, no_pair) = wing_tones(app, lw.as_ref());
    let default_chrome = format!("{} Big Brain", pal.glyph("◐", "@"));
    let honest = honest_chrome(o_tone, n_tone, no_pair, pal);
    let branded = honest.is_none();
    let (chrome_right, chrome_col) = honest.unwrap_or((&default_chrome, theme::MUTED));
    chrome_tinted(f, pal, top, chrome_right, chrome_col);
    if branded {
        brand_chrome(f.buffer_mut(), pal, top, &default_chrome);
    }

    // Pinned prompt strip with the "thinking" tag: fades in and settles down one row.
    app.fx.region(crate::fx::Region::Prompt, strip);
    let m = app.motion_now();
    let e = m.screen_in;
    f.render_widget(
        Block::new().style(pal.bg(pal.tween(theme::BG, theme::CARD, e))),
        strip,
    );
    let row = if strip.height >= 3 {
        strip.y + 1 - u16::from(e < 0.5)
    } else {
        strip.y
    };
    let bg = pal.bg(pal.tween(theme::BG, theme::CARD, e));
    let buf = f.buffer_mut();
    let text = trunc(
        &app.prompt_text(),
        usize::from(strip.width.saturating_sub(18)),
    );
    // Terracotta lead-in, then the prompt text.
    put(
        buf,
        strip,
        strip.x + 2,
        row,
        pal.glyph("›", ">"),
        bold(pal.fg(pal.tween(theme::CARD, theme::CLAUDE, e))).patch(bg),
    );
    put(
        buf,
        strip,
        strip.x + 4,
        row,
        &text,
        pal.fg(pal.tween(theme::CARD, theme::TEXT, e)).patch(bg),
    );
    // Gradient hairline along the strip's bottom edge.
    if strip.height >= 2 && strip.width > 8 {
        let (x0, x1) = (strip.x + 1, strip.right() - 1);
        let pulse = f32::from(app.animating());
        let y = strip.bottom() - 1;
        crate::fx::draw_gradient_rule(buf, strip, y, x0, x1, pal, app.t, pulse * e);
    }
    let spin = spinner_glyph(app.t, app.animating(), pal.ascii);
    let tag = format!(
        "{} thinking",
        if app.animating() {
            spin
        } else {
            pal.glyph("◐", "@")
        }
    );
    let tw = tag.width() as u16;
    if strip.width > tw + 4 {
        put(
            buf,
            strip,
            strip.right() - tw - 2,
            row,
            &tag,
            // The orb breathes between iris and a lighter iris while thinking.
            pal.fg(pal.tween(
                theme::CARD,
                theme::lerp(
                    theme::IRIS,
                    theme::TEXT,
                    0.45 * crate::app::cursor_pulse(app.t, app.animating()),
                ),
                e,
            ))
            .patch(bg),
        );
    }

    let stage = Rect {
        height: stage
            .height
            .saturating_sub(dock_rows(app, f.area(), prompt)),
        ..stage
    };
    if tier == SizeTier::Ultra {
        ultra_header(f, pal, stage);
        ultra_honest_banner(f, app, pal, stage);
    } else {
        let mode = mode_for(app, tier, true);
        let state = app.brain_state(mode, false);
        f.render_widget(crate::brain::BrainWidget { state: &state }, stage);
        if m.prev_screen == Screen::Idle && m.screen_in < 1.0 {
            ghost_wordmark(f.buffer_mut(), pal, stage, &state, m.screen_in);
        }
        let wing_row = crate::brain::layout(stage, &state).wing_row;
        let o_style = style_wing(Half::Opus, o_tone, pal, true, app.wing_amber(Half::Opus));
        let n_style = style_wing(Half::Neon, n_tone, pal, true, app.wing_amber(Half::Neon));
        let (o1, o2, n1, n2) = match &lw {
            Some(((a, b), (c, d))) => (
                format!("{} {a}", o_style.glyph),
                b.clone(),
                format!("{} {c}", n_style.glyph),
                d.clone(),
            ),
            None => (
                format!("{} Opus · reading hook docs", o_style.glyph),
                "grep PostToolUse transcripts".into(),
                format!("{} Neon · checking ToS", n_style.glyph),
                "agy terms, section 6".into(),
            ),
        };
        wings_fx_glyphs(
            app,
            pal,
            f.buffer_mut(),
            stage,
            wing_row,
            half_width(mode),
            Wing {
                l1: &o1,
                s1: o_style.s1,
                l2: &o2,
                s2: o_style.s2,
            },
            Wing {
                l1: &n1,
                s1: n_style.s1,
                l2: &n2,
                s2: n_style.s2,
            },
            [o_style.l1_col, n_style.l1_col],
            [o_style.glyph, n_style.glyph],
        );
    }
    prompt_box(
        f,
        app,
        pal,
        prompt,
        if app.chat.is_some() {
            "Type to queue a follow-up · Alt+Enter steers now · Esc Esc stops"
        } else {
            "Type to steer or interrupt..."
        },
        theme::IRIS,
    );
    let limbs = app.limb_text().unwrap_or_else(|| "3 limbs".into());
    let link = if no_pair { "no pair" } else { "herdr linked" };
    footer_for(
        f,
        app,
        pal,
        foot,
        &[
            if app.chat.is_some() {
                "enter queue"
            } else {
                "enter steer"
            },
            &limbs,
            "^p peek",
            link,
        ],
    );
}

/// The Idle wordmark dissolving upward as the screen changes to Thinking: the
/// Idle layout is rendered off-screen and its wordmark rows are copied above
/// the real brain, fading toward the background and rising two rows.
fn ghost_wordmark(
    buf: &mut Buffer,
    pal: Pal,
    stage: Rect,
    real: &crate::brain::BrainState,
    t: f32,
) {
    let with = crate::brain::BrainState {
        show_wordmark: true,
        ..real.clone()
    };
    let lay = crate::brain::layout(stage, &with);
    let rows = lay.brain.y.saturating_sub(lay.block.y);
    if rows == 0 || lay.brain.height == 0 {
        return;
    }
    let mut scratch = Buffer::empty(stage);
    ratatui::widgets::Widget::render(
        crate::brain::BrainWidget { state: &with },
        stage,
        &mut scratch,
    );
    let real_top = crate::brain::layout(stage, real).brain.y;
    let rise = (t * 2.0).round() as u16;
    for r in 0..rows {
        let Some(dst_y) = (real_top + r).checked_sub(rows + rise) else {
            continue;
        };
        if dst_y < stage.y {
            continue;
        }
        for x in stage.x..stage.right() {
            let src = &scratch[(x, lay.block.y + r)];
            if src.symbol().trim().is_empty() {
                continue;
            }
            let Some(dst) = buf.cell_mut((x, dst_y)) else {
                continue;
            };
            if !dst.symbol().trim().is_empty() {
                continue;
            }
            let fg = match src.fg {
                Color::Rgb(..) => pal.tween(src.fg, theme::BG, t),
                c if t < 0.5 => c,
                _ => continue,
            };
            dst.set_symbol(src.symbol()).set_fg(fg);
        }
    }
}

/// Re-colour the default `◐ Big Brain` chrome tag: orb in iris, "Big" in
/// terracotta, "Brain" in ice-blue, with the same spacing as the plain tag.
fn brand_chrome(buf: &mut Buffer, pal: Pal, top: Rect, tag: &str) {
    let w = tag.width() as u16;
    if top.width <= w + 14 {
        return;
    }
    let x = top.right() - w - 2;
    let bg = pal.c(theme::CHROME_BAR);
    let dim = |c: Color| pal.fg(theme::lerp(c, theme::BG, 0.25)).bg(bg);
    let orb = pal.glyph("◐", "@");
    let ow = orb.width() as u16;
    put(buf, top, x, top.y, orb, dim(theme::IRIS));
    put(
        buf,
        top,
        x + ow + 1,
        top.y,
        "Big",
        bold(dim(theme::CLAUDE_WORD)),
    );
    put(
        buf,
        top,
        x + ow + 5,
        top.y,
        "Brain",
        bold(dim(theme::GEMINI_WORD)),
    );
}
