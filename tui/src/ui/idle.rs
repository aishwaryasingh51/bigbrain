use super::*;
use crate::telemetry::Half;
use ratatui::layout::{Constraint, Layout};

pub fn draw(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    let tier = size_tier(area);
    let [top, mid, _gap, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    // Brain block + one spacer row + docked overlays + prompt box form one block, centred in `mid`.
    let mode = mode_for(app, tier, true);
    let state = app.brain_state(mode, true);
    let prompt_slot = 3.min(mid.height);
    let dock = dock_rows(
        app,
        f.area(),
        Rect {
            y: mid.bottom().saturating_sub(prompt_slot),
            height: prompt_slot,
            ..mid
        },
    );
    let reserve = prompt_slot + dock;
    let probe = Rect {
        height: mid.height.saturating_sub(reserve),
        ..mid
    };
    let m = app.motion_now();
    let block_h = if tier == SizeTier::Ultra {
        probe.height
    } else if m.cortex > 0.0 && m.cortex < 1.0 && tier != SizeTier::HeaderOnly {
        // The stage glides between the compact and hero block heights.
        let h = |mode| {
            crate::brain::layout(probe, &app.brain_state(mode, true))
                .block
                .height
        };
        let (hc, hh) = (
            f32::from(h(BrainMode::Compact)),
            f32::from(h(BrainMode::Hero)),
        );
        crate::motion::lerp(hc, hh, m.cortex).round() as u16
    } else {
        crate::brain::layout(probe, &state).block.height
    };
    let spacer = mid.height.saturating_sub(reserve + block_h).min(1);
    let off = mid.height.saturating_sub(block_h + spacer + reserve) / 2;
    let stage = Rect {
        y: mid.y + off,
        height: block_h,
        ..mid
    };
    let prompt_y = stage.bottom() + spacer + dock;
    let prompt = Rect {
        y: prompt_y,
        height: prompt_slot.min(mid.bottom().saturating_sub(prompt_y)),
        ..mid
    };
    let lw = app.live_wing(Half::Opus).zip(app.live_wing(Half::Neon));
    let (o_tone, n_tone, no_pair) = wing_tones(app, lw.as_ref());
    let (chrome_right, chrome_col) =
        honest_chrome(o_tone, n_tone, no_pair, pal).unwrap_or(("herdr · bigbrain", theme::MUTED));
    chrome_tinted(f, pal, top, chrome_right, chrome_col);
    if tier == SizeTier::Ultra {
        ultra_header(f, pal, stage);
        ultra_honest_banner(f, app, pal, stage);
    } else {
        f.render_widget(crate::brain::BrainWidget { state: &state }, stage);
        let wing_row = crate::brain::layout(stage, &state).wing_row;
        let o_style = style_wing(Half::Opus, o_tone, pal, false, app.wing_amber(Half::Opus));
        let n_style = style_wing(Half::Neon, n_tone, pal, false, app.wing_amber(Half::Neon));
        let (o1, o2, n1, n2) = match &lw {
            Some(((a, b), (c, d))) => (
                format!("{} {a}", o_style.glyph),
                b.clone(),
                format!("{} {c}", n_style.glyph),
                d.clone(),
            ),
            None => (
                format!("{} Opus · ready", o_style.glyph),
                "opus-5.6 · 22% sess".into(),
                format!("{} Neon · ready", n_style.glyph),
                "gemini-4 · 84% rem".into(),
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
    let placeholder = if no_pair {
        "Run bigbrain tui to start a pair..."
    } else {
        "Ask Big Brain anything... (/ commands, @ files)"
    };
    prompt_box(f, app, pal, prompt, placeholder, theme::BORDER);
    let link = if no_pair { "no pair" } else { "herdr linked" };
    footer_for(
        f,
        app,
        pal,
        foot,
        &["enter send", "^p peek panes", "^b focus cortex", link],
    );
}
