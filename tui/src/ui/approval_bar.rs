//! The inline approvals bar, docked right above the chat box.
//!
//! Three rows when there is room (a bordered card: who asks, the exact
//! command, the key hints), one row otherwise, nothing only when not even a
//! single row is free. It slides one row into place and fades in; settled
//! (instant) under reduced motion.

use super::{Pal, bold, put, trunc};
use crate::app::{App, BarHits};
use crate::approval::{BarAction, PendingApproval};
use crate::telemetry::Half;
use crate::theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, BorderType, Borders, Clear};
use unicode_width::UnicodeWidthStr;

/// Rows the bar wants above the chat box (`avail` rows are free, `width` wide).
pub fn bar_height(avail: u16, width: u16) -> u16 {
    if avail >= 3 && width >= 36 {
        3
    } else if avail >= 1 && width >= 10 {
        1
    } else {
        0
    }
}

/// First hint tier that fits, else the shortest.
fn pick_hint(tiers: [String; 3], fits: impl Fn(&str) -> bool) -> String {
    let [a, b, c] = tiers;
    if fits(&a) {
        a
    } else if fits(&b) {
        b
    } else {
        c
    }
}

fn half_colour(h: Half) -> Color {
    match h {
        Half::Opus => theme::CLAUDE,
        Half::Neon => theme::GEMINI,
    }
}

fn who(h: Half) -> &'static str {
    match h {
        Half::Opus => "Opus",
        Half::Neon => "Neon",
    }
}

/// Draw the bar for the head approval above `prompt` (the chat box rect).
pub fn draw(f: &mut Frame, app: &App, pal: Pal, prompt: Rect) {
    let Some(head) = app.approvals.head() else {
        return;
    };
    let now = crate::telemetry::now_ms();
    let screen = f.area();
    let avail = prompt.y.saturating_sub(screen.y);
    let h = bar_height(avail, prompt.width);
    // A one-row bar spans the whole screen so it fully covers what it sits on.
    let (x, width) = if h == 1 {
        (screen.x, screen.width)
    } else {
        (prompt.x, prompt.width)
    };
    if h == 0 {
        return;
    }
    let e = if app.animating() {
        app.approvals.bar_in(now)
    } else {
        1.0
    };
    // One row higher at the start, dropping into place (needs a spare row).
    let lift = u16::from(e < 0.5 && avail > h);
    let area = Rect::new(x, prompt.y - h - lift, width, h);
    app.record_layout(|l| l.dock_top = Some(l.dock_top.map_or(area.y, |t| t.min(area.y))));
    if h == 3 {
        draw_card(f, app, pal, area, head, e, now);
    } else {
        draw_row(f, app, pal, area, head, e, now);
    }
}

/// The clickable buttons for the head approval, as `(action, label)`. Only a
/// prompt that can be answered from here gets Approve and Deny; anything else
/// (Peek-only, already sent) offers Peek alone, or nothing once sent.
fn buttons(app: &App, head: &PendingApproval, now: u64, compact: bool) -> Vec<(BarAction, String)> {
    if head.sent_ms.is_some() {
        return Vec::new();
    }
    let lab = |s: &str| {
        if compact {
            format!("[{s}]")
        } else {
            format!("[ {s} ]")
        }
    };
    let mut v = Vec::new();
    if head.shape.is_standard() {
        let a = if app.approvals.is_armed(now) {
            "Confirm"
        } else {
            "Approve"
        };
        v.push((BarAction::Approve, lab(a)));
        v.push((BarAction::Deny, lab("Deny")));
    }
    v.push((BarAction::Peek, lab("Peek")));
    v
}

/// Total width of `btns` laid out with one space between them.
fn buttons_width(btns: &[(BarAction, String)]) -> usize {
    btns.iter().map(|(_, l)| l.width()).sum::<usize>() + btns.len().saturating_sub(1)
}

/// Draw `btns` right-aligned so the last one ends at `right` (exclusive) on
/// row `y`, and remember where each is for clicks.
fn draw_buttons(
    f: &mut Frame,
    app: &App,
    clip: Rect,
    (right, y): (u16, u16),
    btns: &[(BarAction, String)],
    head: &PendingApproval,
    fade: &dyn Fn(Color) -> Color,
) {
    let mut x = right.saturating_sub(buttons_width(btns) as u16);
    let mut hits = BarHits {
        seq: head.seq,
        cmd_hash: head.cmd_hash,
        ..Default::default()
    };
    let armed = app.approvals.is_armed(crate::telemetry::now_ms());
    for (act, label) in btns {
        let w = label.width() as u16;
        let hot = *act == BarAction::Approve && armed;
        // Real button contrast: mint Approve, coral Deny, a muted Peek.
        let pill = |bg: Color| bold(Style::new().fg(fade(theme::BG)).bg(fade(bg)));
        let style = match act {
            BarAction::Approve if hot => pill(theme::WARNING),
            BarAction::Approve => pill(theme::MINT),
            BarAction::Deny => pill(theme::CORAL),
            BarAction::Peek => Style::new().fg(fade(theme::TEXT)).bg(fade(theme::BORDER)),
        };
        put(f.buffer_mut(), clip, x, y, label, style);
        let r = Rect::new(x, y, w, 1).intersection(clip);
        match act {
            BarAction::Approve => hits.approve = r,
            BarAction::Deny => hits.deny = r,
            BarAction::Peek => hits.peek = r,
        }
        x += w + 1;
    }
    app.record_layout(|l| l.bar = Some(hits));
}

fn draw_card(
    f: &mut Frame,
    app: &App,
    pal: Pal,
    a: Rect,
    head: &PendingApproval,
    e: f32,
    now: u64,
) {
    let col = half_colour(head.half);
    let risky = head.risky.as_deref();
    let accent = if risky.is_some() {
        theme::WARNING
    } else {
        theme::lerp(col, theme::BG, 0.45)
    };
    let fade = |c: Color| pal.tween(theme::BG, c, e);
    let bg = pal.bg(fade(theme::CARD));
    let mut block = Block::new()
        .style(bg)
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(Style::new().fg(fade(accent)));
    if pal.tier == theme::ColorTier::NoColor {
        block = block.border_style(Style::new());
    }
    f.render_widget(Clear, a);
    f.render_widget(block, a);
    let buf = f.buffer_mut();
    let on = |c: Color| Style::new().fg(fade(c)).bg(fade(theme::CARD));
    let w = usize::from(a.width);
    // Top border: who is asking, queue badge, risky label.
    let dot = pal.glyph("●", "o");
    let mut title = format!(" {dot} {} needs approval ", who(head.half));
    let more = app.approvals.more();
    if more > 0 {
        title.push_str(&format!("+{more} "));
    }
    let title = trunc(&title, w.saturating_sub(4));
    put(buf, a, a.x + 2, a.y, &title, bold(on(col)));
    if let Some(r) = risky {
        let label = format!(" {} RISKY · {r} ", pal.glyph("⚠", "!"));
        let lw = label.width();
        let tw = title.width();
        if w >= tw + lw + 6 {
            put(
                buf,
                a,
                a.right() - 2 - lw as u16,
                a.y,
                &label,
                bold(on(theme::WARNING)),
            );
        }
    }
    // Middle: the exact command.
    let prompt_mark = pal.glyph("›", ">");
    let cmd = trunc(&head.cmd, w.saturating_sub(6));
    put(buf, a, a.x + 2, a.y + 1, prompt_mark, on(theme::MUTED));
    put(buf, a, a.x + 4, a.y + 1, &cmd, on(theme::TEXT));
    // Bottom border: the keys, or what just happened.
    let tiers = app.approvals.key_hint_tiers(now);
    let mut room = w.saturating_sub(4);
    let btns = buttons(app, head, now, false);
    let btns = if buttons_width(&btns) + 20 <= room {
        btns
    } else {
        buttons(app, head, now, true)
    };
    let show_btns = !btns.is_empty() && buttons_width(&btns) + 24 <= room;
    if show_btns {
        room -= buttons_width(&btns) + 1;
    }
    let text = pick_hint(tiers, |t| t.width() + 2 <= room);
    let hint_col = if app.approvals.is_armed(now) {
        theme::WARNING
    } else {
        theme::KEY
    };
    let st = if app.approvals.is_armed(now) {
        bold(on(hint_col))
    } else {
        on(hint_col)
    };
    put(
        buf,
        a,
        a.x + 2,
        a.bottom() - 1,
        &format!(" {} ", trunc(&text, room.saturating_sub(2))),
        st,
    );
    if show_btns {
        draw_buttons(
            f,
            app,
            a,
            (a.right().saturating_sub(2), a.bottom() - 1),
            &btns,
            head,
            &fade,
        );
    }
}

fn draw_row(f: &mut Frame, app: &App, pal: Pal, a: Rect, head: &PendingApproval, e: f32, now: u64) {
    let col = half_colour(head.half);
    let fade = |c: Color| pal.tween(theme::BG, c, e);
    let bg = fade(theme::CARD);
    f.render_widget(Clear, a);
    f.render_widget(Block::new().style(pal.bg(bg)), a);
    let buf = f.buffer_mut();
    let on = |c: Color| Style::new().fg(fade(c)).bg(bg);
    let w = usize::from(a.width);
    let dot = pal.glyph("●", "o");
    let mut left = format!(" {dot} {}", who(head.half));
    if let Some(r) = &head.risky {
        left.push_str(&format!(" {}{r}", pal.glyph("⚠", "!")));
    }
    let more = app.approvals.more();
    if more > 0 {
        left.push_str(&format!(" +{more}"));
    }
    let tiers = app.approvals.key_hint_tiers(now);
    // Buttons take the hint's place when there is room for them.
    let btns = buttons(app, head, now, true);
    let show_btns = w >= 56 && !btns.is_empty();
    let right = if show_btns {
        String::new()
    } else if w >= 70 {
        pick_hint(tiers, |t| t.width() + left.width() + 12 <= w)
    } else {
        tiers[2].clone()
    };
    let rw = right.width();
    let lw = left.width();
    let bw = if show_btns {
        buttons_width(&btns) + 1
    } else {
        0
    };
    let cmd_room = w.saturating_sub(lw + rw + 4 + bw);
    let lstyle = if head.risky.is_some() {
        bold(on(theme::WARNING))
    } else {
        bold(on(col))
    };
    put(buf, a, a.x, a.y, &left, lstyle);
    put(buf, a, a.x + 1, a.y, dot, bold(on(col)));
    if cmd_room >= 4 {
        put(
            buf,
            a,
            a.x + lw as u16 + 1,
            a.y,
            &trunc(&head.cmd, cmd_room),
            on(theme::TEXT),
        );
    }
    if w > rw + lw + 1 {
        let hs = if app.approvals.is_armed(now) {
            bold(on(theme::WARNING))
        } else {
            on(theme::KEY)
        };
        put(
            buf,
            a,
            a.right().saturating_sub(rw as u16 + 1),
            a.y,
            &right,
            hs,
        );
    }
    if show_btns {
        draw_buttons(
            f,
            app,
            a,
            (a.right().saturating_sub(1), a.y),
            &btns,
            head,
            &fade,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Screen;
    use crate::approval::{ApprovalResult, Classified, PromptShape};
    use crate::headless::render_to_string;
    use crate::telemetry::Event;
    use crate::theme::ColorTier;

    fn app_with(screen: Screen, cmd: &str, risky: bool, two: bool) -> App {
        let mut a = App::new(screen, 1.0, false, false, ColorTier::TrueColor);
        let ev = |half, cmd: &str| Event::ApprovalNeeded {
            half,
            cmd: cmd.into(),
        };
        a.approvals.on_event(&ev(Half::Opus, cmd), 1000);
        if two {
            a.approvals.on_event(&ev(Half::Neon, "run ls"), 1100);
        }
        let seq = a.approvals.head().unwrap().seq;
        a.approvals.on_result(
            ApprovalResult::Classified {
                seq,
                terminal: Some("t1".into()),
                outcome: Ok(Classified {
                    shape: PromptShape::Standard {
                        approve_keys: vec!["1".into()],
                        deny_keys: vec!["esc".into()],
                    },
                    fingerprint: 9,
                    preview: Some(cmd.into()),
                    risk: risky.then(|| "push".to_string()),
                    cmd_hash: Some(crate::approval::fnv1a(cmd)),
                }),
            },
            1010,
        );
        a
    }

    #[test]
    fn card_shows_who_command_risk_and_keys_at_every_big_tier() {
        for (w, h) in [(140, 40), (100, 30), (85, 24), (60, 20), (40, 14)] {
            for screen in [Screen::Idle, Screen::Thinking, Screen::Answering] {
                let a = app_with(screen, "git push origin main", true, true);
                let out = render_to_string(&a, w, h);
                assert!(
                    out.contains("Opus needs approval"),
                    "{w}x{h} {screen:?}\n{out}"
                );
                assert!(out.contains("RISKY") || w < 60, "{w}x{h}\n{out}");
                assert!(out.contains("git push origin main"), "{w}x{h}\n{out}");
                assert!(out.contains("+1"), "{w}x{h}\n{out}");
                assert!(
                    out.contains("Alt+A") || out.contains("Esc then a") || w < 60,
                    "{w}x{h}\n{out}"
                );
            }
        }
    }

    #[test]
    fn buttons_are_coloured_pills_not_plain_text() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        let a = app_with(Screen::Idle, "ls -la", false, false);
        let mut term = Terminal::new(TestBackend::new(120, 36)).unwrap();
        term.draw(|f| crate::ui::draw(f, &a)).unwrap();
        let l = a.ui_layout().bar.expect("bar buttons are recorded");
        let buf = term.backend().buffer();
        let bg = |r: Rect| buf[(r.x + 1, r.y)].bg;
        let (ap, de, pe) = (bg(l.approve), bg(l.deny), bg(l.peek));
        assert_eq!(ap, theme::MINT);
        assert_eq!(de, theme::CORAL);
        assert!(ap != de && de != pe && ap != pe);
    }

    #[test]
    fn the_wing_does_not_repeat_the_command_while_the_bar_shows_it() {
        let mut r = crate::telemetry::reducer::Reducer::new();
        r.apply(&crate::telemetry::Envelope {
            ts_ms: 1,
            event: Event::ApprovalNeeded {
                half: Half::Opus,
                cmd: "rm -rf node_modules".into(),
            },
        });
        let mut a = App::new(Screen::Idle, 1.0, false, false, ColorTier::TrueColor).with_live(r);
        a.approvals.on_event(
            &Event::ApprovalNeeded {
                half: Half::Opus,
                cmd: "rm -rf node_modules".into(),
            },
            1000,
        );
        let (l1, _) = a.live_wing(Half::Opus).unwrap();
        assert!(l1.ends_with("needs approval"), "{l1}");
    }

    #[test]
    fn calm_card_has_no_risky_label() {
        let out = render_to_string(&app_with(Screen::Idle, "ls -la", false, false), 120, 36);
        assert!(out.contains("Opus needs approval") && !out.contains("RISKY"));
        assert!(!out.contains("+1"));
    }

    #[test]
    fn neon_names_neon() {
        let mut a = App::new(Screen::Idle, 1.0, false, false, ColorTier::TrueColor);
        a.approvals.on_event(
            &Event::ApprovalNeeded {
                half: Half::Neon,
                cmd: "run ls".into(),
            },
            10,
        );
        assert!(render_to_string(&a, 120, 36).contains("Neon needs approval"));
    }

    #[test]
    fn small_sizes_fall_back_to_one_row_and_never_panic() {
        let a = app_with(Screen::Idle, "git push origin main", true, false);
        let out = render_to_string(&a, 30, 12);
        assert!(out.contains("Opus"), "{out}");
        for (w, h) in [(0, 0), (1, 1), (5, 3), (10, 4), (20, 6), (35, 10), (79, 21)] {
            for screen in [Screen::Idle, Screen::Thinking, Screen::Answering] {
                let a = app_with(screen, "git push origin main", true, true);
                let _ = render_to_string(&a, w, h);
            }
        }
    }

    #[test]
    fn heights_choose_rows() {
        assert_eq!(bar_height(10, 80), 3);
        assert_eq!(bar_height(3, 36), 3);
        assert_eq!(bar_height(2, 80), 1);
        assert_eq!(bar_height(5, 20), 1);
        assert_eq!(bar_height(5, 9), 0);
        assert_eq!(bar_height(0, 80), 0);
    }

    #[test]
    fn bar_follows_the_focus_hint_and_arming() {
        let mut a = app_with(Screen::Idle, "git push origin main", true, false);
        let out = render_to_string(&a, 120, 36);
        // macOS leads with the Esc route; elsewhere Alt is the direct one, and
        // at this width only the short hint fits beside the buttons.
        if cfg!(target_os = "macos") {
            assert!(
                out.contains("Esc then a/d/p") || out.contains("Esc then a approve"),
                "{out}"
            );
        } else {
            assert!(out.contains("Alt+A/D/P"), "{out}");
        }
        let esc = crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        );
        a.on_key_at(esc, 1500);
        let out = render_to_string(&a, 120, 36);
        if cfg!(target_os = "macos") {
            assert!(out.contains("a approve"), "{out}");
        } else {
            // The longer "Enter back to chat" hint does not fit beside the buttons.
            assert!(out.contains("a/d/p") && !out.contains("Alt+A/D/P"), "{out}");
        }
    }

    #[test]
    fn bar_slides_in_only_while_animating() {
        let mut a = app_with(Screen::Idle, "ls", false, false);
        // Static: settled, in full.
        assert!(render_to_string(&a, 120, 36).contains("Opus needs approval"));
        a.animate = true;
        // In flight right after it appeared; the motion layer reports it.
        assert!(a.transition_in_flight(1000 + 50));
        assert!(!a.transition_in_flight(1000 + 5000));
    }

    #[test]
    fn mac_hints_lead_with_esc_and_shrink() {
        use crate::approval::hint_tiers;
        let [full, mid, short] = hint_tiers(true, false, None);
        assert!(full.starts_with("Esc then a approve"), "{full}");
        assert!(full.contains("if Option is Meta"));
        assert_eq!(mid, "Esc then a approve · d deny · p peek");
        assert_eq!(short, "Esc, a/d/p");
        assert!(!mid.contains("Alt") && !full.contains("Alt+"));
        let [f, _, s] = hint_tiers(true, true, None);
        assert_eq!(f, "a approve · d deny · p peek · Esc back");
        assert_eq!(s, "a/d/p");
        let [p, _, ps] = hint_tiers(true, false, Some("why"));
        assert!(p.starts_with("Esc then p peek") && !p.contains("Alt"));
        assert_eq!(ps, "Esc then p");
        // Other OSes keep Alt wording.
        assert!(hint_tiers(false, false, None)[0].starts_with("Alt+A approve"));
        assert!(hint_tiers(false, false, Some("x"))[0].contains("Alt+P"));
    }

    #[test]
    fn hint_picks_longest_that_fits() {
        let t = crate::approval::hint_tiers(true, false, None);
        let full = t[0].clone();
        let mid = t[1].clone();
        assert_eq!(pick_hint(t.clone(), |s| s.width() <= 200), full);
        assert_eq!(pick_hint(t.clone(), |s| s.width() <= 40), mid);
        assert_eq!(pick_hint(t, |s| s.width() <= 12), "Esc, a/d/p");
    }

    #[test]
    fn bar_and_chat_box_own_their_rectangles() {
        for (w, h) in [(140u16, 40u16), (100, 30)] {
            for screen in [Screen::Idle, Screen::Thinking, Screen::Answering] {
                let a = app_with(screen, "git push origin main", true, false);
                let out = render_to_string(&a, w, h);
                let rows: Vec<Vec<char>> = out.lines().map(|l| l.chars().collect()).collect();
                let mut bar_rows = 0;
                let top = rows
                    .iter()
                    .position(|r| r.iter().collect::<String>().contains("needs approval"))
                    .expect("bar rendered");
                // Bar (3 rows) plus chat box (3 rows) directly beneath it.
                for r in rows.iter().skip(top).take(6) {
                    let line: String = r.iter().collect();
                    if line.contains('\u{2502}')
                        || line.contains('\u{256d}')
                        || line.contains('\u{2570}')
                    {
                        bar_rows += 1;
                    }
                    let (l, rt) = (
                        line.find('\u{2502}')
                            .or(line.find('\u{256d}'))
                            .or(line.find('\u{2570}')),
                        line.rfind('\u{2502}')
                            .or(line.rfind('\u{256e}'))
                            .or(line.rfind('\u{256f}')),
                    );
                    if let (Some(l), Some(rt)) = (l, rt) {
                        let inside = &line[l..rt];
                        assert!(
                            !inside
                                .chars()
                                .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)),
                            "{w}x{h} {screen:?} braille inside box: {line}"
                        );
                    }
                }
                assert!(bar_rows >= 3, "{w}x{h} {screen:?}\n{out}");
            }
        }
    }
}
