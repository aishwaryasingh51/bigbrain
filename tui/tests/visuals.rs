//! Visual polish: gradient hairlines, accent pills, scrim, and size/tier safety.

use bigbrain_tui::app::{App, Screen};
use bigbrain_tui::telemetry::Half;
use bigbrain_tui::theme::ColorTier;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

fn draw(app: &App, w: u16, h: u16) -> Buffer {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| bigbrain_tui::ui::draw(f, app)).unwrap();
    term.backend().buffer().clone()
}

fn rgb(c: Color) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        other => panic!("expected truecolor, got {other:?}"),
    }
}

fn row_cells(buf: &Buffer, y: u16, sym: &str) -> Vec<u16> {
    (0..buf.area.width)
        .filter(|&x| buf[(x, y)].symbol() == sym)
        .collect()
}

#[test]
fn thinking_strip_has_terracotta_lead_in_and_gradient_hairline() {
    let app = App::new(Screen::Thinking, 1.0, false, false, ColorTier::TrueColor);
    let buf = draw(&app, 140, 40);
    // Strip is rows 1..4; lead-in on the text row, hairline on the last row.
    let lead = row_cells(&buf, 2, "›");
    assert_eq!(lead.len(), 1, "one terracotta lead-in");
    let (r, _, b) = rgb(buf[(lead[0], 2)].fg);
    assert!(r > 180 && r > b, "lead-in is terracotta");
    let rule = row_cells(&buf, 3, "─");
    assert!(rule.len() > 100, "hairline spans the strip");
    let left = rgb(buf[(rule[rule.len() / 4], 3)].fg);
    let right = rgb(buf[(rule[rule.len() * 3 / 4], 3)].fg);
    assert!(
        left.0 > left.2 && right.2 > right.0,
        "warm to cool: {left:?} {right:?}"
    );
}

#[test]
fn answering_rule_is_a_gradient_not_a_flat_divider() {
    let app = App::new(Screen::Answering, 1.0, false, false, ColorTier::TrueColor);
    let buf = draw(&app, 140, 40);
    let y = (0..40).find(|&y| row_cells(&buf, y, "─").len() > 80);
    let y = y.expect("a long rule row under the header");
    let xs = row_cells(&buf, y, "─");
    let a = rgb(buf[(xs[xs.len() / 5], y)].fg);
    let b = rgb(buf[(xs[xs.len() * 4 / 5], y)].fg);
    assert!(a.0 > a.2 && b.2 > b.0, "warm left, cool right: {a:?} {b:?}");
}

#[test]
fn peek_pill_scrim_and_tinted_divider() {
    let mut app = App::new(Screen::Idle, 1.0, false, false, ColorTier::TrueColor);
    app.peek.open_overlay(Half::Opus, 100);
    let buf = draw(&app, 140, 40);
    // modal_rect for 140x40: 88% wide (123, capped 132), 88% tall (35, capped 46), centred.
    let modal = ratatui::layout::Rect::new(8, 2, 123, 35);
    let hdr_y = modal.y + 1;
    let find = |s: &str| {
        (modal.x..modal.right()).find(|&x| {
            (0..s.chars().count() as u16).all(|i| {
                buf[(x + i, hdr_y)].symbol() == s.chars().nth(i as usize).unwrap().to_string()
            })
        })
    };
    let opus = find("[1]").expect("opus tab");
    let neon = find("[2]").expect("neon tab");
    assert_ne!(
        buf[(opus, hdr_y)].bg,
        buf[(neon, hdr_y)].bg,
        "active tab is a tinted pill"
    );
    // Divider: warm on the left, cool on the right.
    let div_y = hdr_y + 1;
    let l = rgb(buf[(modal.x + 3, div_y)].fg);
    let r = rgb(buf[(modal.right() - 4, div_y)].fg);
    assert!(l.0 > l.2 && r.2 > r.0, "{l:?} {r:?}");
    // Scrim: stage text outside the modal is dimmer than without Peek.
    app.peek.close();
    let calm = draw(&app, 140, 40);
    let (dim, lit) = (rgb(buf[(2, 0)].fg), rgb(calm[(2, 0)].fg));
    assert!(dim.0 < lit.0 && dim.1 < lit.1, "{dim:?} vs {lit:?}");
}

#[test]
fn every_screen_tier_and_size_survives_peek_and_motion() {
    for tier in [
        ColorTier::TrueColor,
        ColorTier::Color256,
        ColorTier::Ansi16,
        ColorTier::NoColor,
    ] {
        for s in [Screen::Idle, Screen::Thinking, Screen::Answering] {
            for animate in [false, true] {
                for peek in [false, true] {
                    let mut app = App::new(s, 2.0, animate, false, tier);
                    app.fx.boot(app.fx_enabled());
                    if peek {
                        app.peek.open_overlay(Half::Neon, 1);
                    }
                    for (w, h) in [(0, 0), (1, 1), (20, 5), (60, 20), (140, 40)] {
                        for _ in 0..3 {
                            app.advance(0.016);
                            let _ = draw(&app, w, h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn static_and_lower_tiers_never_start_transitions() {
    for (animate, tier) in [(false, ColorTier::TrueColor), (true, ColorTier::Color256)] {
        let mut app = App::new(Screen::Idle, 1.0, animate, false, tier);
        app.fx.boot(app.fx_enabled());
        app.advance(0.1);
        let first = draw(&app, 100, 30);
        app.peek.open_overlay(Half::Opus, 1);
        let _ = draw(&app, 100, 30);
        assert!(!app.fx.is_active());
        app.peek.close();
        let again = draw(&app, 100, 30);
        assert_eq!(first, again, "static frames are deterministic");
    }
}

#[test]
fn thinking_limb_labels_are_readable_not_dark_on_dark() {
    let app = App::new(Screen::Thinking, 1.5, true, false, ColorTier::TrueColor);
    let buf = draw(&app, 140, 40);
    let lum =
        |c: (u8, u8, u8)| 0.3 * f32::from(c.0) + 0.59 * f32::from(c.1) + 0.11 * f32::from(c.2);
    let mut found = false;
    for y in 0..40 {
        let s: String = (0..140).map(|x| buf[(x, y)].symbol().to_string()).collect();
        if let Some(i) = s.find("haiku") {
            let x = s[..i].chars().count() as u16;
            let (fg, bg) = (rgb(buf[(x, y)].fg), rgb(buf[(x, y)].bg));
            assert!(
                lum(fg) - lum(bg) > 70.0,
                "haiku label too dim: {fg:?} on {bg:?}"
            );
            found = true;
        }
    }
    assert!(found, "haiku label should be drawn");
}

#[test]
fn non_featured_limb_labels_read_as_well_as_flash_lite_yet_stay_secondary() {
    let app = App::new(Screen::Thinking, 1.5, true, false, ColorTier::TrueColor);
    let buf = draw(&app, 140, 40);
    let lum =
        |c: (u8, u8, u8)| 0.3 * f32::from(c.0) + 0.59 * f32::from(c.1) + 0.11 * f32::from(c.2);
    let find = |word: &str| {
        for y in 0..40 {
            let s: String = (0..140).map(|x| buf[(x, y)].symbol().to_string()).collect();
            if let Some(i) = s.find(word) {
                let x = s[..i].chars().count() as u16;
                return lum(rgb(buf[(x, y)].fg));
            }
        }
        panic!("{word} not drawn");
    };
    let (haiku, flash, featured) = (find("haiku"), find("flash-lite"), find("sonnet-5.6"));
    assert!(haiku >= 135.0, "haiku label too dim: {haiku}");
    assert!(haiku >= 0.88 * flash, "haiku {haiku} vs flash-lite {flash}");
    assert!(haiku < featured, "non-featured stays secondary");
}
