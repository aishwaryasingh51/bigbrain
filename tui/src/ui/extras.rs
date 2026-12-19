//! Small overlays drawn over the screens: the transcript scrollbar, the
//! "new" hint and the `?` help card.

use super::{Pal, put, trunc};
use crate::app::App;
use crate::theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
};
use unicode_width::UnicodeWidthStr;

/// The part of the answer card not covered by the chat box or approval bar.
fn visible_card(app: &App) -> Rect {
    let l = app.ui_layout();
    let card = l.card;
    let bottom = card.bottom().min(l.dock_top.unwrap_or(u16::MAX));
    Rect::new(card.x, card.y, card.width, bottom.saturating_sub(card.y))
}

/// A thin scrollbar on the right edge of the answer card when it overflows,
/// and a "new" pill when a newer answer arrived out of sight.
pub fn draw_transcript(f: &mut Frame, app: &App, pal: Pal) {
    let l = app.ui_layout();
    let vis = visible_card(app);
    if vis.height == 0 || vis.width < 4 {
        return;
    }
    if l.total > l.visible() && vis.height >= 3 {
        let bar = Rect::new(vis.right() - 1, vis.y, 1, vis.height);
        let max = l.max_scroll();
        let mut state = ScrollbarState::new(max + 1)
            .position(app.scroll_pos())
            .viewport_content_length(l.visible());
        let (track, thumb) = if pal.ascii {
            ("|", "#")
        } else {
            ("│", "█")
        };
        let sb = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .track_symbol(Some(track))
            .thumb_symbol(thumb)
            .begin_symbol(None::<&str>)
            .end_symbol(None::<&str>)
            .track_style(pal.fg(theme::BORDER))
            .thumb_style(pal.fg(theme::KEY));
        f.render_stateful_widget(sb, bar, &mut state);
    }
    if app.new_below() {
        let label = format!(" {} new answer ", pal.glyph("↓", "v"));
        let w = label.width() as u16;
        if vis.width > w + 4 {
            let px = vis.right().saturating_sub(w + 2);
            let py = vis.bottom() - 1;
            app.record_new_pill(Rect::new(px, py, w, 1));
            put(
                f.buffer_mut(),
                vis,
                px,
                py,
                &label,
                Style::new()
                    .fg(pal.c(theme::BG))
                    .bg(pal.c(theme::IRIS))
                    .add_modifier(Modifier::BOLD),
            );
        } else {
            app.record_new_pill(Rect::default());
        }
    } else {
        app.record_new_pill(Rect::default());
    }
}

const HELP_KEY_W: usize = 28;

/// Rows of the help card for what this session can actually do: a chat has the
/// box and its keys; watch-only and the demo have the screen keys.
fn help_rows(app: &App) -> Vec<(&'static str, &'static str)> {
    if app.chat.is_some() {
        return vec![
            ("Chat box", ""),
            ("Enter", "send (queues while the halves work)"),
            ("^j, Shift+Enter, \\ Enter", "new line"),
            ("^s, Alt+Enter", "steer now (while the halves work)"),
            (
                "/ , @",
                "commands, file picker (Up/Down, Enter or Tab, Esc)",
            ),
            ("^v, drag a file in", "attach an image or file"),
            (
                "Esc Esc, ^x",
                "stop both halves (the queue waits), unqueue the last",
            ),
            (
                "Alt/^ + arrows, ^w, ^k, ^u",
                "word jump, delete word, kill to end, clear",
            ),
            ("Up / Down", "earlier messages"),
            ("PgUp / PgDn, wheel", "scroll the transcript"),
            ("^p, ^b", "peek panes, cortex size"),
            ("^c, ^q", "clear the box (empty: twice quits), detach"),
            ("Esc", "leave the box; typing brings you back"),
            ("Not typing", ""),
            ("i or Enter", "type"),
            ("c, x, ?", "copy the message, unqueue the last, this card"),
            ("Q Q", "stop the pair"),
            ("Mouse", ""),
            ("click", "box: type there · bar: approve/deny/peek"),
            ("approvals", "Esc then a/d/p, or Alt+A/D/P"),
        ];
    }
    let mut rows = vec![
        ("Keys", ""),
        ("Up/Down, Home/End", "scroll"),
        ("PgUp / PgDn, wheel", "scroll the transcript"),
    ];
    if app.live.is_none() {
        rows.push(("1 2 3, Space", "screens, pause"));
    }
    rows.extend([
        ("Tab", "expand the split"),
        ("^p, ^b", "peek panes, cortex size"),
        ("q, Q Q, ^c", "detach, stop the pair, quit now"),
    ]);
    rows
}

/// The `?` help card, centred. Any key closes it.
pub fn draw_help(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    if area.width < 12 || area.height < 4 {
        return;
    }
    // Wide enough for the longest row (2 border + 2 left pad + 1 right pad +
    // key column + description); only narrow terminals truncate.
    let help = help_rows(app);
    let longest = help.iter().map(|(_, d)| d.width()).max().unwrap_or(0);
    let w = ((HELP_KEY_W + longest + 5) as u16).min(area.width);
    let h = (help.len() as u16 + 3).min(area.height);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    app.fx.region(crate::fx::Region::Help, r);
    let dim = app.fx.scrim_dim(0.55, app.fx_enabled());
    crate::fx::draw_scrim_and_shadow(f.buffer_mut(), area, r, dim, pal);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(pal.fg(theme::KEY))
        .style(pal.bg(theme::CARD))
        .title(" keys · any key closes ");
    let framed = block.inner(r);
    // 2 cells of padding on the left, 1 on the right.
    let inner = Rect::new(
        framed.x + 2.min(framed.width),
        framed.y,
        framed.width.saturating_sub(3),
        framed.height,
    );
    f.render_widget(Clear, r);
    f.render_widget(block, r);
    let mut lines = Vec::new();
    for (k, d) in help {
        if d.is_empty() {
            lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                (*k).to_string(),
                pal.fg(theme::IRIS).add_modifier(Modifier::BOLD),
            )));
        } else {
            let kw = HELP_KEY_W.min(usize::from(inner.width) / 2);
            let left = trunc(k, kw);
            let pad = " ".repeat(kw.saturating_sub(left.width()));
            lines.push(ratatui::text::Line::from(vec![
                ratatui::text::Span::styled(
                    format!("{left}{pad}"),
                    pal.fg(super::footer_key_colour()),
                ),
                ratatui::text::Span::styled(
                    trunc(d, usize::from(inner.width).saturating_sub(kw)),
                    pal.fg(theme::MUTED),
                ),
            ]));
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Screen};
    use crate::theme::ColorTier;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn help_keys_use_the_footer_key_colour_and_descriptions_are_muted() {
        let app = App::new(Screen::Answering, 3.3, false, false, ColorTier::TrueColor);
        let pal = Pal {
            tier: ColorTier::TrueColor,
            ascii: false,
        };
        let mut term = Terminal::new(TestBackend::new(140, 40)).unwrap();
        let mut buf = ratatui::buffer::Buffer::default();
        term.draw(|f| {
            let area = f.area();
            draw_help(f, &app, pal, area);
            buf = f.buffer_mut().clone();
        })
        .unwrap();
        let find = |word: &str| {
            (0..40u16)
                .find_map(|y| {
                    let row: String = (0..140u16).map(|x| buf[(x, y)].symbol()).collect();
                    row.find(word).map(|i| (row[..i].chars().count() as u16, y))
                })
                .expect(word)
        };
        let (kx, ky) = find("Tab");
        assert_eq!(buf[(kx, ky)].fg, pal.c(super::super::footer_key_colour()));
        let (dx, dy) = find("expand the split");
        assert_eq!(buf[(dx, dy)].fg, pal.c(theme::MUTED));
    }
}

#[cfg(test)]
mod help_tests {
    use super::*;
    use crate::app::{App, ChatCfg, Screen};
    use crate::telemetry::reducer::Reducer;
    use crate::theme::ColorTier;

    fn rows(app: &App) -> String {
        help_rows(app)
            .iter()
            .map(|(k, d)| format!("{k} {d}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn live_chat_help_lists_paste_and_drop_and_hides_demo_keys() {
        let app = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor)
            .with_live(Reducer::new())
            .with_chat(ChatCfg {
                session: "s".into(),
                spool_dir: std::env::temp_dir(),
                relay: None,
            });
        let h = rows(&app);
        assert!(h.contains("^v") && h.contains("drag a file in"), "{h}");
        assert!(h.contains("Shift+Enter") && h.contains("^s"), "{h}");
        assert!(!h.contains("1 2 3") && !h.contains("Space"), "{h}");
        assert!(!h.contains("then earlier turns"), "{h}");
        // Fits a 24-row terminal.
        assert!(help_rows(&app).len() + 3 <= 24);
    }

    #[test]
    fn demo_help_keeps_the_screen_keys_and_watch_only_drops_them() {
        let demo = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor);
        assert!(rows(&demo).contains("1 2 3, Space"));
        let watch = App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor)
            .with_live(Reducer::new());
        assert!(!rows(&watch).contains("1 2 3"));
    }
}
