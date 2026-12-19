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

const HELP_KEY_W: usize = 24;

const HELP: &[(&str, &str)] = &[
    ("Chat box", ""),
    ("Enter", "send"),
    (
        "Alt/Shift+Enter, ^j",
        "new line (Alt+Enter while working: steer now)",
    ),
    (
        "/ , @",
        "commands menu, file picker (Up/Down, Enter or Tab, Esc)",
    ),
    (
        "Esc Esc, ^x",
        "stop both halves while working, unqueue the last",
    ),
    ("While working", "Enter queues; it sends when both are idle"),
    (
        "Alt/^ + arrows, ^w, ^k",
        "word jump, delete word, kill to end",
    ),
    ("Up / Down", "earlier messages"),
    ("PgUp / PgDn, wheel", "scroll the transcript"),
    ("Esc", "leave the box"),
    ("Not typing", ""),
    ("i or Enter", "type"),
    ("Up/Down, Home/End", "scroll"),
    ("1 2 3, Space", "screens, pause"),
    ("Tab", "expand the split"),
    ("c, x", "copy the message, unqueue the last"),
    ("^p, ^b", "peek panes, cortex size"),
    ("q, Q Q, ^c", "detach, stop the pair, quit now"),
    ("Mouse", ""),
    ("click", "box: type there · bar: approve/deny/peek"),
    ("approvals", "Esc then a/d/p, or Alt+A/D/P"),
];

/// The `?` help card, centred. Any key closes it.
pub fn draw_help(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    if area.width < 12 || area.height < 4 {
        return;
    }
    // Wide enough for the longest row (2 border + 2 left pad + 1 right pad +
    // key column + description); only narrow terminals truncate.
    let longest = HELP.iter().map(|(_, d)| d.width()).max().unwrap_or(0);
    let w = ((HELP_KEY_W + longest + 5) as u16).min(area.width);
    let h = (HELP.len() as u16 + 3).min(area.height);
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
    for (k, d) in HELP {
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
        let (kx, ky) = find("Enter");
        assert_eq!(buf[(kx, ky)].fg, pal.c(super::super::footer_key_colour()));
        let (dx, dy) = find("send");
        assert_eq!(buf[(dx, dy)].fg, pal.c(theme::MUTED));
    }
}
