//! Picker rendering and mouse hit-testing (same palette and colour tiers as the main TUI).

use super::state::{LiveState, Pair, PickerState};
use crate::theme::{self, ColorTier};
use ratatui::Frame;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph};
use unicode_width::UnicodeWidthStr;

/// Smallest usable terminal; below this only "too small" is shown.
pub const MIN_W: u16 = 60;
pub const MIN_H: u16 = 12;
/// Two text lines per row plus one blank line between rows.
const ROW_H: u16 = 3;
/// Right-hand columns: kind(5) + 2 + state(10) + 2 + close button(3).
const RIGHT_W: usize = 22;
const CLOSE_W: u16 = 4;

#[derive(Clone, Debug)]
pub struct ViewOpts {
    pub tier: ColorTier,
    pub ascii: bool,
    pub home: Option<String>,
}

impl ViewOpts {
    fn c(&self, color: Color) -> Color {
        theme::map(self.tier, color)
    }
    fn fg(&self, color: Color) -> Style {
        Style::new().fg(self.c(color))
    }
}

/// Replace a leading home folder with `~`; empty becomes `?`.
pub fn shorten_home(cwd: &str, home: Option<&str>) -> String {
    if cwd.is_empty() {
        return "?".into();
    }
    if let Some(h) = home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| !h.is_empty())
    {
        if cwd == h {
            return "~".into();
        }
        if let Some(rest) = cwd.strip_prefix(h)
            && rest.starts_with('/')
        {
            return format!("~{rest}");
        }
    }
    cwd.to_string()
}

/// Cut `s` to `w` columns by dropping the middle (keeps the folder's tail).
pub fn trunc_middle(s: &str, w: usize, ascii: bool) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= w {
        return s.to_string();
    }
    let ell = if ascii { "..." } else { "…" };
    let el = ell.chars().count();
    if w <= el {
        return ell.chars().take(w).collect();
    }
    let keep = w - el;
    let (head, tail) = (keep / 2, keep - keep / 2);
    let h: String = chars[..head].iter().collect();
    let t: String = chars[chars.len() - tail..].iter().collect();
    format!("{h}{ell}{t}")
}

/// Short age: 45s, 12m, 2h, 3d.
pub fn age(secs: f64) -> String {
    let s = if secs.is_finite() && secs > 0.0 {
        secs as u64
    } else {
        0
    };
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

fn state_text(p: &Pair) -> String {
    if p.broken {
        return "broken".into();
    }
    let with_age = |name: &str| match p.idle_secs {
        Some(s) => format!("{name} {}", age(s)),
        None => name.to_string(),
    };
    match p.live_state() {
        LiveState::Working => "working".into(),
        LiveState::Blocked => "blocked".into(),
        LiveState::Idle => with_age("idle"),
        LiveState::Done => with_age("done"),
        LiveState::Unknown => "unknown".into(),
    }
}

fn state_color(p: &Pair) -> Color {
    if p.broken {
        return theme::CLAUDE;
    }
    match p.live_state() {
        LiveState::Working => theme::GEMINI,
        LiveState::Blocked => theme::WARNING,
        LiveState::Idle => theme::KEY,
        LiveState::Done => theme::IRIS,
        LiveState::Unknown => theme::FAINT,
    }
}

fn pad(s: &str, w: usize) -> String {
    let n = s.width();
    if n >= w {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(w - n))
    }
}

/// Where the list sits and which rows are visible.
pub struct ListLayout {
    pub list: Rect,
    pub first: usize,
    pub visible: usize,
}

pub fn list_layout(area: Rect, selected: usize) -> ListLayout {
    let list = Rect {
        x: area.x + 1,
        y: area.y + 2,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(4),
    };
    let visible = (((list.height + 1) / ROW_H) as usize).max(1);
    let first = if selected >= visible {
        selected + 1 - visible
    } else {
        0
    };
    ListLayout {
        list,
        first,
        visible,
    }
}

fn row_rect(l: &ListLayout, v: usize) -> Rect {
    Rect {
        x: l.list.x,
        y: l.list.y + v as u16 * ROW_H,
        width: l.list.width,
        height: 2,
    }
}

pub fn too_small(area: Rect) -> bool {
    area.width < MIN_W || area.height < MIN_H
}

/// Map a mouse position to `(row index, on the close button)`. None for empty
/// space, a too-small terminal, or while the confirm dialog is up.
pub fn hit_test(area: Rect, st: &PickerState, col: u16, y: u16) -> Option<(usize, bool)> {
    if too_small(area) || st.confirm.is_some() {
        return None;
    }
    let l = list_layout(area, st.selected);
    for v in 0..l.visible {
        let idx = l.first + v;
        if idx >= st.rows() {
            break;
        }
        let r = row_rect(&l, v);
        if y >= r.y && y < r.y + r.height && col >= r.x && col < r.x + r.width {
            let on_close = idx < st.pairs.len() && y == r.y && col + CLOSE_W >= r.x + r.width;
            return Some((idx, on_close));
        }
    }
    None
}

fn pair_lines<'a>(p: &Pair, selected: bool, width: usize, o: &ViewOpts) -> [Line<'a>; 2] {
    let marker = match (selected, o.ascii) {
        (true, true) => "> ",
        (true, false) => "▸ ",
        _ => "  ",
    };
    let folder_w = width.saturating_sub(2 + RIGHT_W + 1);
    let folder = trunc_middle(&shorten_home(&p.cwd, o.home.as_deref()), folder_w, o.ascii);
    let mut name_style = o.fg(if selected { theme::BONE } else { theme::TEXT });
    if selected {
        name_style = name_style.add_modifier(Modifier::BOLD);
    }
    let kind = if p.is_tui() { "tui" } else { "panes" };
    let kind_color = if p.is_tui() {
        theme::IRIS
    } else {
        theme::MUTED
    };
    let line1 = Line::from(vec![
        Span::styled(marker, o.fg(theme::CLAUDE_HI)),
        Span::styled(pad(&folder, folder_w + 1), name_style),
        Span::styled(pad(kind, 5), o.fg(kind_color)),
        Span::raw("  "),
        Span::styled(pad(&state_text(p), 10), o.fg(state_color(p))),
        Span::raw("  "),
        Span::styled("[x]", o.fg(theme::MUTED)),
    ]);
    let ids = match &p.neon {
        Some(n) => format!("opus {}  neon {}", p.opus, n),
        None => format!("opus {}  neon gone", p.opus),
    };
    let place = {
        let sp = if p.space.is_empty() { "?" } else { &p.space };
        let tb = if p.tab.is_empty() { "?" } else { &p.tab };
        format!("{sp} / {tb}")
    };
    let room = width.saturating_sub(2 + ids.width() + 2);
    let place = trunc_middle(&place, room, o.ascii);
    let gap = width.saturating_sub(2 + place.width() + ids.width());
    let line2 = Line::from(vec![
        Span::raw("  "),
        Span::styled(place, o.fg(theme::MUTED)),
        Span::raw(" ".repeat(gap)),
        Span::styled(ids, o.fg(theme::FAINT)),
    ]);
    [line1, line2]
}

fn new_lines<'a>(selected: bool, only: bool, o: &ViewOpts) -> [Line<'a>; 2] {
    let marker = match (selected, o.ascii) {
        (true, true) => "> ",
        (true, false) => "▸ ",
        _ => "  ",
    };
    let mut st = o.fg(theme::GEMINI_HI);
    if selected {
        st = st.add_modifier(Modifier::BOLD);
    }
    let note = if only {
        "No live pairs: start a fresh one."
    } else {
        "Opens a fresh Opus + Neon pair."
    };
    [
        Line::from(vec![
            Span::styled(marker, o.fg(theme::CLAUDE_HI)),
            Span::styled("+ Start a new Big Brain", st),
        ]),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(note, o.fg(theme::FAINT)),
        ]),
    ]
}

pub fn draw(f: &mut Frame, st: &PickerState, o: &ViewOpts) {
    let area = f.area();
    f.render_widget(
        Block::new().style(Style::new().bg(o.c(theme::BG)).fg(o.c(theme::TEXT))),
        area,
    );
    if too_small(area) {
        let msg = format!("terminal too small (need {MIN_W}x{MIN_H}), q quits");
        let r = Rect {
            y: area.y + area.height / 2,
            height: 1.min(area.height),
            ..area
        };
        f.render_widget(
            Paragraph::new(msg)
                .alignment(Alignment::Center)
                .style(o.fg(theme::WARNING)),
            r,
        );
        return;
    }
    // Header.
    let dot = if o.ascii { "-" } else { "·" };
    let mut head = vec![
        Span::raw(" "),
        Span::styled("Big Brain", o.fg(theme::BONE).add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {dot} pick a pair"), o.fg(theme::MUTED)),
    ];
    if st.refresh_failed {
        head.push(Span::styled(
            format!("   {dot} refresh failed, showing last list"),
            o.fg(theme::FAINT),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(head)), Rect { height: 1, ..area });
    // Rows.
    let l = list_layout(area, st.selected);
    let only_new = !st.pairs.iter().any(|p| !p.broken);
    for v in 0..l.visible {
        let idx = l.first + v;
        if idx >= st.rows() {
            break;
        }
        let r = row_rect(&l, v).intersection(area);
        let sel = idx == st.selected;
        let lines = if idx < st.pairs.len() {
            pair_lines(&st.pairs[idx], sel, l.list.width as usize, o)
        } else {
            new_lines(sel, only_new, o)
        };
        let mut p = Paragraph::new(lines.to_vec());
        if sel {
            p = p.style(Style::new().bg(o.c(theme::CARD)));
        }
        f.render_widget(p, r);
    }
    // Footer: a flash hint replaces the key help.
    let sep = if o.ascii { " | " } else { " · " };
    let foot = match &st.flash {
        Some(msg) => Line::from(Span::styled(format!(" {msg}"), o.fg(theme::WARNING))),
        None => Line::from(Span::styled(
            format!(" up/down move{sep}Enter attach{sep}n new{sep}x close{sep}q quit"),
            o.fg(theme::KEY),
        )),
    };
    f.render_widget(
        Paragraph::new(foot),
        Rect {
            y: area.y + area.height - 1,
            height: 1,
            ..area
        },
    );
    if st.confirm.is_some() {
        draw_confirm(f, st, o);
    }
}

const BTN_CLOSE: &str = "[ Close (y) ]";
const BTN_CANCEL: &str = "[ Cancel (n) ]";

/// Which part of the confirm dialog a click landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmHit {
    Close,
    Cancel,
    /// Inside or outside the dialog but not on a button: does nothing.
    None,
}

/// Dialog rectangle and the button row's y, given the warning-line count.
fn confirm_geometry(area: Rect, warnings: usize) -> (Rect, u16) {
    let w = 56.min(area.width);
    let n = 2 + warnings + 2; // title, folder, warnings, blank, buttons
    let h = (n as u16 + 2).min(area.height);
    let r = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    (r, r.y + 1 + (n as u16 - 1))
}

fn warning_count(p: &Pair) -> usize {
    usize::from(!p.broken && p.live_state() == LiveState::Working)
        + usize::from(!p.broken && !p.is_tui())
}

/// Hit-test a click while the confirm dialog is open. None when it is not open.
pub fn confirm_hit(area: Rect, st: &PickerState, col: u16, y: u16) -> Option<ConfirmHit> {
    let p = st.confirm_pair()?;
    if too_small(area) {
        return None;
    }
    let (r, by) = confirm_geometry(area, warning_count(p));
    if y != by {
        return Some(ConfirmHit::None);
    }
    let x0 = r.x + 2; // border + 1 column of padding
    let close_end = x0 + BTN_CLOSE.width() as u16;
    let cancel_start = close_end + 2;
    let cancel_end = cancel_start + BTN_CANCEL.width() as u16;
    Some(if col >= x0 && col < close_end {
        ConfirmHit::Close
    } else if col >= cancel_start && col < cancel_end {
        ConfirmHit::Cancel
    } else {
        ConfirmHit::None
    })
}

fn draw_confirm(f: &mut Frame, st: &PickerState, o: &ViewOpts) {
    let area = f.area();
    let Some(p) = st.confirm_pair() else { return };
    let folder = shorten_home(&p.cwd, o.home.as_deref());
    let w = 56.min(area.width);
    let inner = (w as usize).saturating_sub(4);
    let mut lines = vec![
        Line::from(Span::styled(
            "Close this Big Brain?",
            o.fg(theme::BONE).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            trunc_middle(&folder, inner, o.ascii),
            o.fg(theme::TEXT),
        )),
    ];
    if !p.broken && p.live_state() == LiveState::Working {
        lines.push(Line::from(Span::styled(
            "It is working right now. Closing stops it.",
            o.fg(theme::WARNING),
        )));
    }
    if !p.broken && !p.is_tui() {
        lines.push(Line::from(Span::styled(
            "This is a panes tab you may be looking at.",
            o.fg(theme::WARNING),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(BTN_CLOSE, o.fg(theme::WARNING).add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::styled(BTN_CANCEL, o.fg(theme::KEY)),
    ]));
    let (r, _) = confirm_geometry(area, warning_count(p));
    f.render_widget(Clear, r);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(if o.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(o.fg(theme::WARNING))
        .padding(Padding::horizontal(1))
        .style(Style::new().bg(o.c(theme::FILL)));
    f.render_widget(Paragraph::new(lines).block(block), r);
}

/// Render one frame into plain text (tests).
pub fn render_to_string(st: &PickerState, o: &ViewOpts, cols: u16, rows: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(cols, rows)).expect("test backend is infallible");
    if term.draw(|f| draw(f, st, o)).is_err() {
        return String::new();
    }
    let buf = term.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut line = String::new();
        let mut skip = 0usize;
        for x in 0..buf.area.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = buf[(x, y)].symbol();
            line.push_str(sym);
            skip = sym.width().saturating_sub(1);
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_home() {
        assert_eq!(shorten_home("/h/u/code", Some("/h/u")), "~/code");
        assert_eq!(shorten_home("/h/u", Some("/h/u/")), "~");
        assert_eq!(shorten_home("/h/user2/x", Some("/h/u")), "/h/user2/x");
        assert_eq!(shorten_home("", Some("/h/u")), "?");
    }

    #[test]
    fn truncates_in_the_middle() {
        assert_eq!(trunc_middle("short", 10, false), "short");
        let t = trunc_middle("~/aaaaaaaaaa/bbbbbbbbbb/project", 14, false);
        assert_eq!(t.chars().count(), 14);
        assert!(t.contains('…') && t.ends_with("project"));
        assert_eq!(trunc_middle("abcdefghij", 6, true), "a...ij");
    }

    #[test]
    fn ages() {
        assert_eq!(age(5.0), "5s");
        assert_eq!(age(7200.0), "2h");
        assert_eq!(age(90.0), "1m");
        assert_eq!(age(f64::NAN), "0s");
    }

    fn confirm_state() -> PickerState {
        let pair = Pair {
            opus: "a".into(),
            neon: Some("n-a".into()),
            kind: "tui".into(),
            space: "s".into(),
            tab: "bb".into(),
            cwd: "/proj".into(),
            state: "idle".into(),
            idle_secs: Some(60.0),
            ..Pair::default()
        };
        let mut st = PickerState::new(vec![pair], "s", "/proj");
        st.confirm = Some("a".into());
        st
    }

    /// Display column (not byte offset) where `needle` starts in `line`.
    fn col_of(line: &str, needle: &str) -> usize {
        line[..line.find(needle).unwrap()].width()
    }

    fn opts() -> ViewOpts {
        ViewOpts {
            tier: theme::ColorTier::NoColor,
            ascii: true,
            home: None,
        }
    }

    #[test]
    fn confirm_dialog_has_one_column_of_padding() {
        let st = confirm_state();
        let out = render_to_string(&st, &opts(), 80, 24);
        let line = out
            .lines()
            .find(|l| l.contains("Close this Big Brain?"))
            .expect("title rendered");
        let chars: Vec<char> = line.chars().collect(); // ascii-only up to the text on this row
        let t = col_of(line, "Close this");
        // border, one padding space, then the text.
        assert_eq!(chars[t - 1], ' ');
        assert_ne!(chars[t - 2], ' ', "border sits two columns before the text");
        let btn = out
            .lines()
            .find(|l| l.contains(BTN_CLOSE))
            .expect("buttons");
        assert_eq!(col_of(btn, BTN_CLOSE), t, "buttons align with the text");
        assert!(btn.contains(BTN_CANCEL), "nothing truncated at 80x24");
    }

    #[test]
    fn confirm_hit_matches_rendered_buttons() {
        let st = confirm_state();
        let area = Rect::new(0, 0, 80, 24);
        let out = render_to_string(&st, &opts(), 80, 24);
        let (row, line) = out
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains(BTN_CLOSE))
            .unwrap();
        let (row, c0) = (row as u16, col_of(line, BTN_CLOSE) as u16);
        let cw = BTN_CLOSE.len() as u16;
        let n0 = col_of(line, BTN_CANCEL) as u16;
        let nw = BTN_CANCEL.len() as u16;
        let hit = |c, y| confirm_hit(area, &st, c, y);
        assert_eq!(hit(c0, row), Some(ConfirmHit::Close));
        assert_eq!(hit(c0 + cw - 1, row), Some(ConfirmHit::Close));
        assert_eq!(hit(c0 - 1, row), Some(ConfirmHit::None));
        assert_eq!(hit(n0, row), Some(ConfirmHit::Cancel));
        assert_eq!(hit(n0 + nw - 1, row), Some(ConfirmHit::Cancel));
        assert_eq!(hit(n0 + nw, row), Some(ConfirmHit::None));
    }
}
