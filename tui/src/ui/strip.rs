//! The strip above the chat box (Stop button, queued messages) and the popup
//! menu (slash commands, `@` files). Both shrink or vanish when there is no room.

use super::{Pal, put, trunc};
use crate::app::App;
use crate::composer::{POPUP_ROWS, PopupKind, QUEUE_SHOWN};
use crate::theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Clear;
use unicode_width::UnicodeWidthStr;

/// Screens shorter than this never get a strip.
const MIN_SCREEN_H: u16 = 14;
/// Rows kept free above the strip for the transcript.
const KEEP_ROWS: u16 = 6;

/// Rows the strip wants and can have, given the rows free above the chat box.
pub fn rows(app: &App, free_above: u16) -> u16 {
    let want = if app.brains_working() || !app.queued().is_empty() {
        1 + app.queued().len().min(QUEUE_SHOWN) as u16
    } else {
        0
    };
    want.min(free_above.saturating_sub(KEEP_ROWS))
}

pub fn min_screen_h() -> u16 {
    MIN_SCREEN_H
}

/// Draw the strip in `area` (its height is [`rows`]) and record where its
/// buttons are for the mouse.
pub fn draw_strip(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    if area.height == 0 || area.width < 10 {
        return;
    }
    let buf = f.buffer_mut();
    let bg = pal.bg(theme::CARD);
    for y in area.y..area.bottom() {
        put(
            buf,
            area,
            area.x,
            y,
            &" ".repeat(usize::from(area.width)),
            bg,
        );
    }
    let working = app.brains_working();
    let queue = app.queued();
    let dot = pal.glyph("●", "*");
    // Esc belongs to the approval bar while one waits, so it cannot stop anything.
    let head = if working && app.approvals.head().is_some() {
        format!(" {dot} working · answer the approval first")
    } else if working {
        format!(" {dot} working · Esc Esc stops")
    } else if app.queue_paused() {
        format!(" {dot} stopped · queue paused · Enter on an empty box resumes")
    } else {
        format!(" {dot} queued · sent when both halves are idle")
    };
    let head_col = if working || app.queue_paused() {
        theme::KEY
    } else {
        theme::MUTED
    };
    put(
        buf,
        area,
        area.x,
        area.y,
        &trunc(&head, usize::from(area.width)),
        pal.fg(head_col).bg(pal.c(theme::CARD)),
    );
    let mut stop = Rect::default();
    if working {
        let label = " Stop ";
        let w = label.width() as u16;
        if area.width > w + 2 && head.width() as u16 + w + 3 <= area.width {
            let x = area.right() - w - 1;
            put(
                buf,
                area,
                x,
                area.y,
                label,
                Style::new()
                    .fg(pal.c(theme::BG))
                    .bg(pal.c(theme::WARNING))
                    .add_modifier(Modifier::BOLD),
            );
            stop = Rect::new(x, area.y, w, 1);
        }
    }
    let shown = usize::from(area.height.saturating_sub(1)).min(queue.len());
    let mark = pal.glyph("✕", "x");
    for (i, q) in queue.iter().take(shown).enumerate() {
        let y = area.y + 1 + i as u16;
        let one: String = q.split_whitespace().collect::<Vec<_>>().join(" ");
        let more = if i + 1 == shown && queue.len() > shown {
            format!(" +{}", queue.len() - shown)
        } else {
            String::new()
        };
        let room = usize::from(area.width).saturating_sub(10 + more.width());
        let line = format!(" {} {}", i + 1, trunc(&one, room));
        put(
            buf,
            area,
            area.x,
            y,
            &line,
            pal.fg(theme::TEXT).bg(pal.c(theme::CARD)),
        );
        put(
            buf,
            area,
            area.right().saturating_sub(5 + more.width() as u16),
            y,
            &more,
            pal.fg(theme::MUTED).bg(pal.c(theme::CARD)),
        );
        put(
            buf,
            area,
            area.right().saturating_sub(3),
            y,
            &format!(" {mark} "),
            pal.fg(theme::MUTED).bg(pal.c(theme::CARD)),
        );
    }
    app.record_layout(|l| {
        l.strip = area;
        l.stop = stop;
        l.strip_items = shown as u16;
    });
}

/// Rows of a popup: an optional frame line on top, the items, an optional hint
/// line. Items come first when there is little room, then the hint, then the frame.
fn popup_split(room: u16, want_items: u16) -> (u16, u16, u16) {
    let items = want_items.min(room);
    let hint = u16::from(room > items);
    let frame = u16::from(room > items + hint);
    (frame, items, hint)
}

/// Fill `area` with the popup background and draw its frame (top line and sides).
fn popup_frame(buf: &mut ratatui::buffer::Buffer, pal: Pal, area: Rect, frame: u16) {
    let bg = pal.bg(theme::CARD);
    let edge = pal.fg(theme::BORDER).bg(pal.c(theme::CARD));
    for y in area.y..area.bottom() {
        put(
            buf,
            area,
            area.x,
            y,
            &" ".repeat(usize::from(area.width)),
            bg,
        );
    }
    if frame == 0 || area.width < 3 {
        return;
    }
    let (tl, tr, h, v) = if pal.ascii {
        ("+", "+", "-", "|")
    } else {
        ("╭", "╮", "─", "│")
    };
    let line = format!("{tl}{}{tr}", h.repeat(usize::from(area.width) - 2));
    put(buf, area, area.x, area.y, &line, edge);
    for y in area.y + 1..area.bottom() {
        put(buf, area, area.x, y, v, edge);
        put(buf, area, area.right() - 1, y, v, edge);
    }
}

/// Draw the popup menu in the rows just above `box_rect` (the chat box): as wide
/// as the box, framed, with a hint line (keys, and how many rows are out of view).
pub fn draw_popup(f: &mut Frame, app: &App, pal: Pal, box_rect: Rect) {
    let screen = f.area();
    let room = box_rect.y.saturating_sub(screen.y);
    if room == 0 || box_rect.width < 14 {
        return;
    }
    let Some(p) = app.popup() else {
        if let Some(text) = app.popup_status() {
            let (frame, items, _) = popup_split(room.min(2), 1);
            let total = frame + items;
            let area = Rect::new(box_rect.x, box_rect.y - total, box_rect.width, total);
            f.render_widget(Clear, area);
            let buf = f.buffer_mut();
            popup_frame(buf, pal, area, frame);
            let inner = Rect::new(area.x + 1, area.y + frame, area.width - 2, items);
            put(
                buf,
                inner,
                inner.x + 1,
                inner.y,
                &trunc(text, usize::from(inner.width).saturating_sub(2)),
                pal.fg(theme::MUTED).bg(pal.c(theme::CARD)),
            );
        }
        return;
    };
    if p.items.is_empty() {
        return;
    }
    let want = p.items.len().min(POPUP_ROWS) as u16;
    let (frame, rows, hint) = popup_split(room, want);
    let total = frame + rows + hint;
    let area = Rect::new(box_rect.x, box_rect.y - total, box_rect.width, total);
    let sel = app.cx.sel.min(p.items.len() - 1);
    let start = crate::composer::window_start(sel, p.items.len(), usize::from(rows));
    f.render_widget(Clear, area);
    let buf = f.buffer_mut();
    popup_frame(buf, pal, area, frame);
    // Items sit one cell in from the frame's sides.
    let inner_x = area.x + 1;
    let inner_w = area.width - 2;
    let items_area = Rect::new(inner_x, area.y + frame, inner_w, rows);
    let label_w = p
        .items
        .iter()
        .map(|i| i.label.width())
        .max()
        .unwrap_or(0)
        .min(28);
    for (r, item) in p
        .items
        .iter()
        .skip(start)
        .take(usize::from(rows))
        .enumerate()
    {
        let y = items_area.y + r as u16;
        let on = start + r == sel;
        let (fg, hint_col, bg) = if on {
            (theme::BG, theme::BG, theme::IRIS)
        } else {
            (
                if p.kind == PopupKind::Slash {
                    theme::KEY
                } else {
                    theme::TEXT
                },
                theme::MUTED,
                theme::CARD,
            )
        };
        put(
            buf,
            items_area,
            items_area.x,
            y,
            &" ".repeat(usize::from(items_area.width)),
            pal.bg(bg),
        );
        let label = trunc(&item.label, label_w);
        let pad = " ".repeat(label_w.saturating_sub(label.width()));
        put(
            buf,
            items_area,
            items_area.x + 1,
            y,
            &format!("{label}{pad}  "),
            pal.fg(fg).bg(pal.c(bg)),
        );
        let hx = items_area.x + 1 + label_w as u16 + 2;
        let avail = usize::from(items_area.right().saturating_sub(hx + 1));
        put(
            buf,
            items_area,
            hx,
            y,
            &trunc(&item.hint, avail),
            pal.fg(hint_col).bg(pal.c(bg)),
        );
    }
    if hint > 0 {
        let y = items_area.bottom();
        let hint_area = Rect::new(inner_x, y, inner_w, 1);
        let style = pal.fg(theme::FAINT).bg(pal.c(theme::CARD));
        let keys = if pal.ascii {
            " up/down move · enter/tab pick · esc close"
        } else {
            " ↑↓ move · enter/tab pick · esc close"
        };
        put(
            buf,
            hint_area,
            hint_area.x,
            y,
            &trunc(keys, usize::from(inner_w)),
            style,
        );
        let above = start;
        let below = p.items.len().saturating_sub(start + usize::from(rows));
        let more = match (above, below) {
            (0, 0) => String::new(),
            (0, b) => format!("{} {b} more ", pal.glyph("↓", "v")),
            (a, 0) => format!("{} {a} more ", pal.glyph("↑", "^")),
            (a, b) => format!("{} {a} {} {b} ", pal.glyph("↑", "^"), pal.glyph("↓", "v")),
        };
        let mw = more.width() as u16;
        if mw > 0 && mw + 4 < inner_w && (keys.width() as u16) + mw < inner_w {
            put(
                buf,
                hint_area,
                hint_area.right() - mw,
                y,
                &more,
                pal.fg(theme::KEY).bg(pal.c(theme::CARD)),
            );
        }
    }
    app.record_layout(|l| l.popup = Rect::new(area.x, items_area.y, area.width, rows));
}

#[cfg(test)]
mod tests {
    use crate::app::{App, ChatCfg, Screen};
    use crate::headless::render_to_string;
    use crate::telemetry::reducer::Reducer;
    use crate::theme::ColorTier;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    pub fn app() -> App {
        let mut a = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor)
            .with_live(Reducer::new())
            .with_chat(ChatCfg {
                session: "s".into(),
                spool_dir: std::env::temp_dir(),
                relay: Some("t1".into()),
            });
        a.on_key_at(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE), 1);
        a.on_key_at(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), 2);
        a
    }

    #[test]
    fn working_strip_shows_stop_and_queued_messages() {
        let mut a = app();
        for m in ["second thing", "third thing"] {
            for c in m.chars() {
                a.on_key_at(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), 3);
            }
            a.on_key_at(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), 4);
        }
        let out = render_to_string(&a, 100, 32);
        assert!(out.contains("working"), "{out}");
        assert!(out.contains("Stop"), "{out}");
        assert!(
            out.contains("second thing") && out.contains("third thing"),
            "{out}"
        );
        let l = a.ui_layout();
        assert!(l.stop.width > 0 && l.strip_items == 2);
    }

    #[test]
    fn slash_popup_draws_above_the_box() {
        let mut a = app();
        a.on_key_at(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE), 5);
        let out = render_to_string(&a, 100, 32);
        assert!(out.contains("/compact") && out.contains("/model"), "{out}");
        assert!(a.ui_layout().popup.height > 0);
    }

    #[test]
    fn slash_popup_is_as_wide_as_the_box_framed_with_a_nav_hint() {
        let mut a = app();
        a.on_key_at(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE), 5);
        let out = render_to_string(&a, 100, 32);
        let l = a.ui_layout();
        assert_eq!(l.popup.width, l.chat.width, "same width as the box");
        assert!(
            out.contains("enter/tab pick") && out.contains("esc close"),
            "{out}"
        );
        assert!(out.contains("more"), "hidden commands are counted: {out}");
        assert!(out.contains('╭'), "{out}");
        // Scrolling down moves the window and counts rows above.
        for _ in 0..8 {
            a.on_key_at(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), 6);
        }
        let out = render_to_string(&a, 100, 32);
        assert!(out.contains("/neon") || out.contains("/usage"), "{out}");
    }

    #[test]
    fn at_picker_says_so_when_nothing_matches() {
        let mut a = app();
        for c in "@zzqqxxnomatch".chars() {
            a.on_key_at(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), 5);
        }
        // Wait for the background index (bounded) so the answer is stable.
        for _ in 0..200 {
            if a.cx.files.snapshot().1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            let _ = render_to_string(&a, 100, 32);
        }
        let out = render_to_string(&a, 100, 32);
        assert!(
            out.contains("No matching files") || out.contains("Indexing files"),
            "{out}"
        );
    }

    #[test]
    fn working_state_asks_to_queue_not_to_send() {
        let a = app();
        let out = render_to_string(&a, 100, 32);
        assert!(out.contains("Queue a follow-up"), "{out}");
        assert!(
            out.contains("enter queue") && out.contains("^s steer"),
            "{out}"
        );
        assert!(!out.contains("Ask Big Brain anything"), "{out}");
        assert!(!out.contains("enter send"), "{out}");
    }

    #[test]
    fn stopped_queue_says_it_is_paused_and_no_badge_doubles_the_strip() {
        let mut a = app();
        let _ = render_to_string(&a, 100, 32);
        for c in "later".chars() {
            a.on_key_at(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), 3);
        }
        a.on_key_at(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), 4);
        assert_eq!(a.queued().len(), 1);
        assert_eq!(a.notice_at(5), None, "the strip already shows it");
        a.interrupt(6);
        let out = render_to_string(&a, 100, 32);
        assert!(out.contains("queue paused"), "{out}");
        assert!(out.contains("later"), "{out}");
    }

    #[test]
    fn tiny_sizes_never_panic() {
        let mut a = app();
        a.on_key_at(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE), 5);
        for (w, h) in [(0, 0), (1, 1), (20, 5), (30, 10), (60, 14), (200, 3)] {
            let _ = render_to_string(&a, w, h);
        }
    }
}
