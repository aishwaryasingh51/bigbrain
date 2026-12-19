use super::*;
use crate::brain::BrainWidget;
use crate::telemetry::Half;
use crate::telemetry::answer::{Disagreement, strip_escapes};
use ratatui::layout::{Constraint, Layout};
use ratatui::widgets::Wrap;

const HEADING: &str = "Big Brain TUI — Agreed Direction";
const BULLETS: [(&str, &str); 3] = [
    (
        "Control vs Telemetry plane",
        "Unmodified claude + agy binaries run in hidden Herdr panes/PTYs, with zero ANSI scraping: Claude hooks + transcripts and agy ACP + transcripts carry the telemetry.",
    ),
    (
        "Stack",
        "Rust + Ratatui + tachyonfx, shipped as a single Herdr-native binary.",
    ),
    (
        "Adaptive stage",
        "Full cortex while idle or thinking, compact header once answers stream.",
    ),
];
const OPUS_VIEW: &str = "Ratatui with tachyonfx: 60fps cell effects in one binary. OpenTUI is still pre-1.0 and needs Bun and Zig.";
const NEON_VIEW: &str = "Ratatui is fine, but keep both CLIs unmodified and never relay a login token. The UI stays a thin face over them.";

fn wrap(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        if !cur.is_empty() && cur.width() + 1 + word.width() > width {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Wrap a multi-line user prompt to `width` columns, preserving `\n` paragraphs
/// and hard-wrapping unbroken tokens (long URLs, multibyte UTF-8, emoji) safely
/// at char boundaries.
pub(crate) fn wrap_prompt_lines(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0usize;
        let mut had_word = false;
        for word in para.split_whitespace() {
            had_word = true;
            let ww = word.width();
            if cur_w > 0 && cur_w + 1 + ww > width {
                out.push(std::mem::take(&mut cur));
                cur_w = 0;
            }
            if cur_w > 0 {
                cur.push(' ');
                cur_w += 1;
            }
            if cur_w + ww <= width {
                cur.push_str(word);
                cur_w += ww;
            } else {
                for ch in word.chars() {
                    let cw = ch.width().unwrap_or(0);
                    if cur_w > 0 && cur_w + cw > width {
                        out.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += cw;
                }
            }
        }
        if !had_word {
            out.push(String::new());
        } else if !cur.is_empty() {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

pub fn draw(f: &mut Frame, app: &App, pal: Pal, area: Rect) {
    draw_at(f, app, pal, area, crate::telemetry::now_ms());
}

pub(crate) fn draw_at(f: &mut Frame, app: &App, pal: Pal, area: Rect, now_ms: u64) {
    let tier = size_tier(area);
    let mode = mode_for(app, tier, false);
    let m = app.motion(now_ms);
    let hero_h = (area.height / 2).clamp(5, 20);
    // Full tier gives the 5-row compact brain a breathing row above and below
    // so it is not flush against the chrome bar; smaller tiers stay tight.
    let compact_h: u16 = if tier == SizeTier::Full { 7 } else { 5 };
    let hdr_h = match tier {
        SizeTier::Ultra => 1,
        SizeTier::HeaderOnly => 5,
        SizeTier::Full | SizeTier::CompactHero => {
            crate::motion::lerp(f32::from(compact_h), f32::from(hero_h), m.cortex).round() as u16
        }
    };
    let [top, hdr, rule, thread, prompt, _gap, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(hdr_h),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    chrome(f, pal, top, "herdr · bigbrain");

    if tier == SizeTier::Ultra {
        ultra_header(f, pal, hdr);
    } else {
        let brain_state = app.brain_state(mode, false);
        f.render_widget(
            BrainWidget {
                state: &brain_state,
            },
            hdr,
        );
        let lw = app.live_wing(Half::Opus).zip(app.live_wing(Half::Neon));
        let (o_tone, n_tone, _no_pair) = wing_tones(app, lw.as_ref());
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
                format!("{} Opus · synced", o_style.glyph),
                String::new(),
                format!("{} Neon · synced", n_style.glyph),
                String::new(),
            ),
        };
        let bl = crate::brain::layout(hdr, &brain_state);
        let wing_row = if bl.brain.height == 0 {
            wing_y(hdr, mode)
        } else {
            bl.wing_row
        };
        let half_w = crate::motion::lerp(
            f32::from(half_width(BrainMode::Compact)),
            f32::from(half_width(BrainMode::Hero)),
            m.cortex,
        )
        .round() as u16;
        wings_fx_glyphs(
            app,
            pal,
            f.buffer_mut(),
            hdr,
            wing_row,
            half_w,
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
    // Gradient hairline under the header, growing out from the centre.
    let len = (f32::from(rule.width) * 0.8 * m.screen_in).round() as u16;
    let x0 = rule.x + rule.width.saturating_sub(len) / 2;
    let pulse = f32::from(app.animating());
    crate::fx::draw_gradient_rule(
        f.buffer_mut(),
        rule,
        rule.y,
        x0,
        x0 + len,
        pal,
        app.t,
        pulse,
    );

    // The grown chat box and the approval bar sit over the thread's bottom: leave
    // that room out so the answer's last lines stay reachable.
    let thread = Rect {
        height: thread
            .height
            .saturating_sub(dock_rows(app, f.area(), prompt)),
        ..thread
    };
    app.fx.region(crate::fx::Region::Thread, thread);
    let overflows = draw_thread_at(f, app, pal, thread, now_ms);
    let has_disagreements = match app.current_answer() {
        Some(doc) => !doc.disagreements.is_empty(),
        None => app.live.is_none(),
    };
    prompt_box(
        f,
        app,
        pal,
        prompt,
        if has_disagreements {
            "Follow up or press Tab to inspect where we split..."
        } else {
            "Follow up..."
        },
        theme::BORDER,
    );
    let mut foot_items: Vec<&str> = Vec::new();
    if app.reveal_in_progress(now_ms) {
        foot_items.push("any key skip");
    }
    foot_items.push("enter send");
    if has_disagreements {
        foot_items.push(if app.expanded() {
            "Tab collapse split"
        } else {
            "Tab expand split"
        });
    }
    if overflows {
        foot_items.push("PgUp/PgDn scroll");
    }
    foot_items.push("^b cortex");
    foot_items.push("^p peek");
    foot_items.push("^q detach");
    footer_for(f, app, pal, foot, &foot_items);
}

#[derive(Clone, Debug)]
struct MdRow {
    spans: Vec<Span<'static>>,
    is_blank: bool,
    is_code: bool,
}

fn push_blank_row(rows: &mut Vec<MdRow>) {
    if !rows.is_empty() && !rows.last().is_some_and(|r| r.is_blank) {
        rows.push(MdRow {
            spans: Vec::new(),
            is_blank: true,
            is_code: false,
        });
    }
}

fn parse_inline_spans(text: &str, pal: Pal, base_fg: Color) -> Vec<(String, Style)> {
    let plain_st = Style::new().fg(base_fg);
    let bold_st = bold(pal.fg(theme::BONE));
    let mut code_st = pal.fg(theme::GEMINI_HI);
    if pal.tier == ColorTier::TrueColor {
        code_st = code_st.bg(pal.c(theme::CARD));
    }

    let italic_st = plain_st.add_modifier(Modifier::ITALIC);
    let link_st = pal.fg(theme::KEY).add_modifier(Modifier::UNDERLINED);
    let dim_st = pal.fg(theme::MUTED);
    let mut chip_st = bold(pal.fg(theme::KEY));
    if pal.tier == ColorTier::TrueColor {
        chip_st = chip_st.bg(pal.c(theme::CARD));
    }
    let flush = |out: &mut Vec<(String, Style)>, plain: &mut String| {
        if !plain.is_empty() {
            out.push((std::mem::take(plain), plain_st));
        }
    };

    let mut out = Vec::new();
    let mut rest = text;
    let mut plain = String::new();

    while !rest.is_empty() {
        if let Some(after_tick) = rest.strip_prefix('`') {
            if !plain.is_empty() {
                out.push((std::mem::take(&mut plain), plain_st));
            }
            if let Some(end) = after_tick.find('`') {
                out.push((after_tick[..end].to_string(), code_st));
                rest = &after_tick[end + 1..];
            } else {
                out.push((after_tick.to_string(), code_st));
                break;
            }
        } else if let Some(after_bold) = rest.strip_prefix("**") {
            if !plain.is_empty() {
                out.push((std::mem::take(&mut plain), plain_st));
            }
            if let Some(end) = after_bold.find("**") {
                out.push((after_bold[..end].to_string(), bold_st));
                rest = &after_bold[end + 2..];
            } else {
                out.push((after_bold.to_string(), bold_st));
                break;
            }
        } else if let Some((tok, after)) = mdext::chip_at(rest) {
            flush(&mut out, &mut plain);
            out.push((tok.to_string(), chip_st));
            rest = after;
        } else if let Some((label, url, after)) = mdext::link_at(rest) {
            flush(&mut out, &mut plain);
            out.push((label.to_string(), link_st));
            out.push((format!(" ({url})"), dim_st));
            rest = after;
        } else if let Some((inner, after)) = mdext::italic_at(
            rest,
            plain.chars().last().is_some_and(char::is_alphanumeric),
        ) {
            flush(&mut out, &mut plain);
            out.push((inner.to_string(), italic_st));
            rest = after;
        } else if let Some(ch) = rest.chars().next() {
            plain.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    flush(&mut out, &mut plain);
    out
}

fn push_wrapped_chunk(
    out: &mut Vec<Vec<Span<'static>>>,
    cur: &mut Vec<Span<'static>>,
    cur_w: &mut usize,
    line_w: &mut usize,
    cont_w: usize,
) {
    out.push(std::mem::take(cur));
    *cur_w = 0;
    *line_w = cont_w.max(1);
}

fn append_styled_word(
    out: &mut Vec<Vec<Span<'static>>>,
    cur: &mut Vec<Span<'static>>,
    cur_w: &mut usize,
    line_w: &mut usize,
    cont_w: usize,
    word: &[(String, Style)],
    word_w: usize,
) {
    if word.is_empty() {
        return;
    }
    if *cur_w > 0 && *cur_w + word_w > *line_w {
        push_wrapped_chunk(out, cur, cur_w, line_w, cont_w);
    }
    if word_w <= *line_w {
        for (txt, st) in word {
            cur.push(Span::styled(txt.clone(), *st));
        }
        *cur_w += word_w;
        return;
    }
    for (txt, st) in word {
        for ch in txt.chars() {
            let cw = ch.width().unwrap_or(0);
            if *cur_w > 0 && *cur_w + cw > *line_w {
                push_wrapped_chunk(out, cur, cur_w, line_w, cont_w);
            }
            if let Some(last) = cur.last_mut().filter(|s| s.style == *st) {
                last.content.to_mut().push(ch);
            } else {
                cur.push(Span::styled(ch.to_string(), *st));
            }
            *cur_w += cw;
        }
    }
}

fn wrap_styled_spans(
    segments: Vec<(String, Style)>,
    first_w: usize,
    cont_w: usize,
) -> Vec<Vec<Span<'static>>> {
    let mut line_w = first_w.max(1);
    let cont_w = cont_w.max(1);
    let mut out: Vec<Vec<Span<'static>>> = Vec::new();
    let mut cur: Vec<Span<'static>> = Vec::new();
    let mut cur_w = 0usize;
    let mut word: Vec<(String, Style)> = Vec::new();
    let mut word_w = 0usize;

    for (seg, st) in segments {
        for ch in seg.chars() {
            if ch.is_whitespace() {
                if !word.is_empty() {
                    let w = std::mem::take(&mut word);
                    append_styled_word(
                        &mut out,
                        &mut cur,
                        &mut cur_w,
                        &mut line_w,
                        cont_w,
                        &w,
                        word_w,
                    );
                    word_w = 0;
                }
                if cur_w > 0 {
                    if cur_w < line_w {
                        cur.push(Span::raw(" "));
                        cur_w += 1;
                    } else {
                        push_wrapped_chunk(&mut out, &mut cur, &mut cur_w, &mut line_w, cont_w);
                    }
                }
            } else {
                let cw = ch.width().unwrap_or(0);
                if let Some(last) = word.last_mut().filter(|(_, s)| *s == st) {
                    last.0.push(ch);
                } else {
                    word.push((ch.to_string(), st));
                }
                word_w += cw;
            }
        }
    }
    if !word.is_empty() {
        append_styled_word(
            &mut out,
            &mut cur,
            &mut cur_w,
            &mut line_w,
            cont_w,
            &word,
            word_w,
        );
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

fn wrap_code_line(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if line.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for ch in line.chars() {
        let expanded = if ch == '\t' { "    " } else { "" };
        if !expanded.is_empty() {
            for sp in expanded.chars() {
                if cur_w + 1 > width && !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    cur_w = 0;
                }
                cur.push(sp);
                cur_w += 1;
            }
            continue;
        }
        let cw = ch.width().unwrap_or(0);
        if cur_w + cw > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        cur.push(ch);
        cur_w += cw;
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_heading(trimmed: &str) -> Option<&str> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix(' ').map(str::trim)
    }
}

fn parse_numbered_item(trimmed: &str) -> Option<(&str, &str)> {
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let rest = trimmed[digits..].strip_prefix(". ")?;
    Some((&trimmed[..digits], rest))
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let no_space: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if no_space.len() < 3 {
        return false;
    }
    let first = no_space.chars().next().unwrap_or(' ');
    matches!(first, '-' | '*' | '_') && no_space.chars().all(|c| c == first)
}

/// A table: header in bold, a rule under it, cells cut to fit `body_w`.
fn push_table(rows: &mut Vec<MdRow>, table: &[Vec<String>], pal: Pal, body_w: usize, fg: Color) {
    let widths = mdext::col_widths(table, body_w);
    let sep = format!(" {} ", pal.glyph("│", "|"));
    let border = pal.fg(theme::BORDER);
    for (ri, row) in table.iter().enumerate() {
        let mut spans: Vec<Span<'static>> = Vec::new();
        for (ci, w) in widths.iter().enumerate() {
            if ci > 0 {
                spans.push(Span::styled(sep.clone(), border));
            }
            let cell = row.get(ci).map_or("", String::as_str);
            let mut used = 0;
            for (text, st) in parse_inline_spans(cell, pal, fg) {
                let st = if ri == 0 {
                    st.add_modifier(Modifier::BOLD)
                } else {
                    st
                };
                let room = w.saturating_sub(used);
                if room == 0 {
                    break;
                }
                let t = trunc(&text, room);
                used += t.width();
                spans.push(Span::styled(t, st));
            }
            if ci + 1 < widths.len() {
                spans.push(Span::raw(" ".repeat(w.saturating_sub(used))));
            }
        }
        rows.push(MdRow {
            spans,
            is_blank: false,
            is_code: false,
        });
        if ri == 0 {
            let dash = pal.glyph("─", "-");
            let total = widths.iter().sum::<usize>() + 3 * widths.len().saturating_sub(1);
            rows.push(MdRow {
                spans: vec![Span::styled(dash.repeat(total.min(body_w)), border)],
                is_blank: false,
                is_code: false,
            });
        }
    }
}

fn render_markdown(md: &str, pal: Pal, body_w: usize) -> Vec<MdRow> {
    let body_w = body_w.max(1);
    let plain_fg = pal.mix(theme::TEXT, theme::BG, 0.16);
    let quote_fg = pal.mix(theme::TEXT, theme::BG, 0.35);
    let mut code_st = pal.fg(theme::GEMINI_WORD);
    if pal.tier == ColorTier::TrueColor {
        code_st = code_st.bg(pal.c(theme::CARD));
    }

    let mut rows: Vec<MdRow> = Vec::new();
    let mut in_fence = false;
    let mut bullet_idx = 0usize;
    let dots = [theme::CLAUDE, theme::KEY, theme::GEMINI];

    let lines: Vec<&str> = md.lines().collect();
    let mut li = 0;
    while li < lines.len() {
        let raw_line = lines[li];
        li += 1;
        let trimmed = raw_line.trim();
        if !in_fence
            && mdext::is_table_line(trimmed)
            && lines.get(li).is_some_and(|n| mdext::is_separator(n.trim()))
        {
            let mut table = vec![mdext::cells(trimmed)];
            li += 1;
            while li < lines.len() && mdext::is_table_line(lines[li].trim()) {
                table.push(mdext::cells(lines[li].trim()));
                li += 1;
            }
            push_table(&mut rows, &table, pal, body_w, plain_fg);
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            for chunk in wrap_code_line(raw_line, body_w) {
                rows.push(MdRow {
                    spans: vec![Span::styled(chunk, code_st)],
                    is_blank: false,
                    is_code: true,
                });
            }
            continue;
        }
        if trimmed.is_empty() {
            push_blank_row(&mut rows);
            continue;
        }
        if is_horizontal_rule(trimmed) {
            let rule = pal.glyph("─", "-").repeat(body_w.min(40));
            rows.push(MdRow {
                spans: vec![Span::styled(rule, pal.fg(theme::BORDER))],
                is_blank: false,
                is_code: false,
            });
            continue;
        }
        if let Some(heading) = parse_heading(trimmed) {
            push_blank_row(&mut rows);
            if !heading.is_empty() {
                let st = bold(pal.fg(theme::BONE));
                for line_spans in wrap_styled_spans(vec![(heading.to_string(), st)], body_w, body_w)
                {
                    rows.push(MdRow {
                        spans: line_spans,
                        is_blank: false,
                        is_code: false,
                    });
                }
            }
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("> ")
            .or_else(|| trimmed.strip_prefix('>'))
        {
            let bar = pal.glyph("│", "|");
            let inner_w = body_w.saturating_sub(2).max(1);
            let segs = parse_inline_spans(rest.trim_start(), pal, quote_fg);
            for line_spans in wrap_styled_spans(segs, inner_w, inner_w) {
                let mut spans = vec![Span::styled(format!("{bar} "), pal.fg(theme::MUTED))];
                spans.extend(line_spans);
                rows.push(MdRow {
                    spans,
                    is_blank: false,
                    is_code: false,
                });
            }
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            let col = dots[bullet_idx % dots.len()];
            bullet_idx += 1;
            let inner_w = body_w.saturating_sub(2).max(1);
            let segs = parse_inline_spans(rest.trim_start(), pal, plain_fg);
            for (idx, line_spans) in wrap_styled_spans(segs, inner_w, inner_w)
                .into_iter()
                .enumerate()
            {
                let mut spans = if idx == 0 {
                    vec![Span::styled(
                        format!("{} ", pal.glyph("●", "o")),
                        pal.fg(col),
                    )]
                } else {
                    vec![Span::raw("  ")]
                };
                spans.extend(line_spans);
                rows.push(MdRow {
                    spans,
                    is_blank: false,
                    is_code: false,
                });
            }
            continue;
        }
        if let Some((num, rest)) = parse_numbered_item(trimmed) {
            let prefix = format!("{num}. ");
            let pw = prefix.width();
            let inner_w = body_w.saturating_sub(pw).max(1);
            let segs = parse_inline_spans(rest.trim_start(), pal, plain_fg);
            let indent = " ".repeat(pw);
            for (idx, line_spans) in wrap_styled_spans(segs, inner_w, inner_w)
                .into_iter()
                .enumerate()
            {
                let mut spans = if idx == 0 {
                    vec![Span::styled(prefix.clone(), pal.fg(theme::KEY))]
                } else {
                    vec![Span::raw(indent.clone())]
                };
                spans.extend(line_spans);
                rows.push(MdRow {
                    spans,
                    is_blank: false,
                    is_code: false,
                });
            }
            continue;
        }
        let segs = parse_inline_spans(trimmed, pal, plain_fg);
        for line_spans in wrap_styled_spans(segs, body_w, body_w) {
            rows.push(MdRow {
                spans: line_spans,
                is_blank: false,
                is_code: false,
            });
        }
    }

    while rows.last().is_some_and(|r| r.is_blank) {
        rows.pop();
    }
    rows
}

fn draw_rail_cell(
    buf: &mut ratatui::buffer::Buffer,
    pal: Pal,
    card: Rect,
    i: u16,
    denom: f32,
    rail_p: f32,
) {
    let raw_col = theme::lerp(theme::CLAUDE, theme::GEMINI, f32::from(i) / denom);
    let col = if rail_p >= 0.99 {
        pal.c(raw_col)
    } else {
        let exact_h = f32::from(card.height) * rail_p;
        let visible_rail = (exact_h.ceil() as u16).min(card.height);
        if i >= visible_rail {
            return;
        }
        if i + 1 == visible_rail {
            let edge_t = (exact_h - f32::from(i)).clamp(0.0, 1.0);
            pal.tween(theme::BG, raw_col, edge_t)
        } else {
            pal.c(raw_col)
        }
    };
    put(
        buf,
        card,
        card.x,
        card.y + i,
        pal.glyph("▎", "|"),
        Style::new().fg(col),
    );
}

fn draw_answer_rows(
    f: &mut Frame,
    pal: Pal,
    card: Rect,
    rows: &[MdRow],
    scroll: usize,
    body_w: usize,
    rail_p: f32,
) {
    if card.height == 0 {
        return;
    }
    let denom = f32::from(card.height.saturating_sub(1).max(1));
    for i in 0..card.height {
        draw_rail_cell(f.buffer_mut(), pal, card, i, denom, rail_p);
        if let Some(row) = rows.get(scroll + usize::from(i)) {
            let text_x = card.x + 2;
            let text_y = card.y + i;
            if row.is_code && pal.tier == ColorTier::TrueColor {
                let code_w = (body_w as u16).min(card.right().saturating_sub(text_x));
                let bg = pal.c(theme::CARD);
                for dx in 0..code_w {
                    if let Some(cell) = f.buffer_mut().cell_mut((text_x + dx, text_y)) {
                        cell.set_bg(bg);
                    }
                }
            }
            let max_w = card.right().saturating_sub(text_x);
            if max_w > 0 && !row.spans.is_empty() {
                f.buffer_mut()
                    .set_line(text_x, text_y, &Line::from(row.spans.clone()), max_w);
            }
        }
    }
}

fn disagreement_card_height(d: &Disagreement, tw: u16) -> u16 {
    let side_by_side = tw >= 70;
    let inner_w = if side_by_side {
        usize::from((tw / 2).saturating_sub(2)).max(1)
    } else {
        usize::from(tw.saturating_sub(2)).max(1)
    };
    let opus_lines = wrap(&d.opus_view, inner_w).len()
        + if d.opus_reason.is_empty() {
            0
        } else {
            wrap(&d.opus_reason, inner_w).len()
        };
    let neon_lines = wrap(&d.neon_view, inner_w).len()
        + if d.neon_reason.is_empty() {
            0
        } else {
            wrap(&d.neon_reason, inner_w).len()
        };
    if side_by_side {
        (opus_lines.max(neon_lines).max(1) as u16) + 2
    } else {
        (opus_lines.max(1) as u16 + 2) + (neon_lines.max(1) as u16 + 2)
    }
}

fn expanded_panel_height(
    disagreements: &[Disagreement],
    tw: u16,
    avail: u16,
    total_rows: usize,
) -> (u16, u16) {
    let min_answer = (total_rows as u16).min(3);
    let side_by_side = tw >= 70;
    let min_one = u16::from(disagreements.len() > 1) + if side_by_side { 3 } else { 6 };
    let budget_with_gap = avail.saturating_sub(min_answer + 3 + 1);
    let (gap_h, budget) = if budget_with_gap >= min_one {
        (1, budget_with_gap)
    } else {
        (0, avail.saturating_sub(min_answer + 3))
    };
    if budget < 3 {
        return (0, u16::from(avail > 3));
    }
    let cap = ((u32::from(avail) * 55) / 100).max(u32::from(min_one.max(6))) as u16;
    let max_panel = cap.min(budget);
    let n = disagreements.len();
    let topic_h = u16::from(n > 1);
    let mut total = 0_u16;
    for d in disagreements {
        total = total.saturating_add(topic_h + disagreement_card_height(d, tw));
        if total >= max_panel {
            return (max_panel, gap_h);
        }
    }
    (total.min(max_panel), gap_h)
}

struct ChipColors {
    border: Color,
    bolt: Color,
    warn: Color,
    bg: Color,
    faint: Color,
    text: Color,
    muted: Color,
    iris: Color,
}

fn chip_colors(pal: Pal, m: crate::app::Motion) -> ChipColors {
    let chip_in = ((m.screen_in - 0.30) / 0.70).clamp(0.0, 1.0);
    let raw_base_border = theme::lerp(theme::IRIS, theme::BG, 0.5);
    let glow = if m.chip_glow > 0.0 && m.chip_glow < 1.0 {
        (m.chip_glow * std::f32::consts::PI).sin()
    } else {
        0.0
    };
    let border = if glow > 0.0 {
        let raw = theme::lerp(raw_base_border, theme::WARNING, glow * 0.78);
        if chip_in >= 0.99 {
            pal.tween(raw_base_border, theme::WARNING, glow * 0.78)
        } else {
            pal.tween(theme::BG, raw, chip_in)
        }
    } else {
        pal.tween(theme::BG, raw_base_border, chip_in)
    };
    let bolt = if glow > 0.0 {
        let raw = theme::lerp(theme::WARNING, theme::TEXT, glow * 0.45);
        if chip_in >= 0.99 {
            pal.tween(theme::WARNING, theme::TEXT, glow * 0.45)
        } else {
            pal.tween(theme::BG, raw, chip_in)
        }
    } else {
        pal.tween(theme::BG, theme::WARNING, chip_in)
    };
    ChipColors {
        border,
        bolt,
        warn: pal.tween(theme::BG, theme::WARNING, chip_in),
        bg: pal.tween(theme::BG, theme::CARD, chip_in),
        faint: pal.tween(theme::BG, theme::FAINT, chip_in),
        text: pal.tween(theme::BG, theme::TEXT, chip_in),
        muted: pal.tween(theme::BG, theme::MUTED, chip_in),
        iris: pal.tween(theme::BG, theme::IRIS, chip_in),
    }
}

fn draw_disagreement_chip(
    f: &mut Frame,
    pal: Pal,
    chip: Rect,
    disagreements: &[Disagreement],
    expanded: bool,
    m: crate::app::Motion,
) {
    if chip.height == 0 || disagreements.is_empty() {
        return;
    }
    let cc = chip_colors(pal, m);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(Style::new().fg(cc.border))
        .style(Style::new().bg(cc.bg));
    let inner = block.inner(chip);
    f.render_widget(block, chip);

    let n = disagreements.len();
    let bolt = pal.glyph("⚡", "!");
    let rest_prefix = if n == 1 {
        " 1 disagreement".to_string()
    } else {
        format!(" {n} disagreements")
    };
    let suffix = if expanded {
        "[Tab to collapse]"
    } else {
        "[Tab to expand]"
    };
    let more = if n > 1 {
        format!(" (+{} more)", n - 1)
    } else {
        String::new()
    };
    let sep = " · ";
    let first_topic = disagreements.first().map_or("", |d| d.topic.as_str());
    let prefix_w = 1 + bolt.width() + rest_prefix.width();
    let fixed_w = prefix_w + sep.width() + more.width() + sep.width() + suffix.width();
    let topic_max = usize::from(inner.width).saturating_sub(fixed_w);

    let mut spans = vec![
        Span::raw(" "),
        Span::styled(bolt, bold(Style::new().fg(cc.bolt))),
        Span::styled(rest_prefix, bold(Style::new().fg(cc.warn))),
    ];
    if topic_max >= 2 && !first_topic.is_empty() {
        spans.push(Span::styled(sep, Style::new().fg(cc.faint)));
        spans.push(Span::styled(
            format!("{}{}", trunc(first_topic, topic_max), more),
            Style::new().fg(cc.text),
        ));
    } else if !more.is_empty() && usize::from(inner.width) >= fixed_w.saturating_sub(sep.width()) {
        spans.push(Span::styled(more, Style::new().fg(cc.muted)));
    }
    spans.push(Span::styled(sep, Style::new().fg(cc.faint)));
    spans.push(Span::styled(suffix, Style::new().fg(cc.iris)));

    render_chip_line(f, inner, Line::from(spans), cc.bg);
}

/// Draw the chip's text row, then give every cell of it the chip background:
/// a wide glyph such as the bolt resets its continuation cell, which would
/// otherwise leave a dark notch right after it.
fn render_chip_line(f: &mut Frame, inner: Rect, line: Line<'_>, bg: Color) {
    f.render_widget(Paragraph::new(line), inner);
    let area = inner.intersection(f.area());
    f.buffer_mut().set_style(area, Style::new().bg(bg));
}

#[allow(clippy::too_many_arguments)]
fn draw_side_card(
    f: &mut Frame,
    pal: Pal,
    cell: Rect,
    title: &str,
    border_col: Color,
    view: &str,
    reason: &str,
    alpha: f32,
) {
    if cell.height == 0 || cell.width < 4 {
        return;
    }
    let b_col = pal.tween(theme::BG, border_col, alpha);
    let bg_col = pal.tween(theme::BG, theme::FILL, alpha);
    let view_col = pal.tween(theme::BG, theme::TEXT, alpha);
    let reason_col = pal.tween(theme::BG, theme::MUTED, alpha);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(Style::new().fg(b_col))
        .title(Span::styled(
            format!(" {title} "),
            bold(Style::new().fg(b_col)),
        ))
        .style(Style::new().bg(bg_col));
    let inner = block.inner(cell);
    f.render_widget(block, cell);

    let mut lines = Vec::new();
    if !view.is_empty() {
        lines.push(Line::from(Span::styled(
            view.to_string(),
            bold(Style::new().fg(view_col)),
        )));
    }
    if !reason.is_empty() {
        lines.push(Line::from(Span::styled(
            reason.to_string(),
            Style::new().fg(reason_col),
        )));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn draw_disagreement_panel(
    f: &mut Frame,
    app: &App,
    pal: Pal,
    panel: Rect,
    disagreements: &[Disagreement],
    tw: u16,
    alpha: f32,
) {
    let n = disagreements.len();
    let side_by_side = tw >= 70;
    let min_cards_h: u16 = if side_by_side { 3 } else { 6 };
    let topic_h = u16::from(n > 1);
    let mut py = panel.y;
    let p_bottom = panel.bottom();
    let neon_col = if app.stand_in() {
        theme::AMBER_SLATE
    } else {
        theme::GEMINI
    };
    let neon_title = if app.stand_in() {
        "Neon (stand-in)"
    } else {
        "Neon"
    };
    let warn_col = pal.tween(theme::BG, theme::WARNING, alpha);
    let muted_col = pal.tween(theme::BG, theme::MUTED, alpha);

    for (idx, d) in disagreements.iter().enumerate() {
        let rem = p_bottom.saturating_sub(py);
        if alpha >= 0.99 && rem < topic_h + min_cards_h {
            if rem >= 1 {
                let left_over = n - idx;
                put(
                    f.buffer_mut(),
                    panel,
                    panel.x,
                    py,
                    &format!("+{left_over} more"),
                    Style::new().fg(muted_col),
                );
            }
            break;
        }
        if rem <= topic_h {
            break;
        }
        let has_more = idx + 1 < n;
        let max_for_this = if has_more && rem > topic_h + 1 {
            rem.saturating_sub(1)
        } else {
            rem
        };
        let desired_cards = disagreement_card_height(d, tw);
        let avail_cards = max_for_this.saturating_sub(topic_h);
        let cards_h = if alpha >= 0.99 {
            desired_cards.min(avail_cards).max(min_cards_h)
        } else {
            desired_cards.min(avail_cards)
        };

        if topic_h > 0 {
            put(
                f.buffer_mut(),
                panel,
                panel.x,
                py,
                &trunc(&d.topic, usize::from(panel.width)),
                bold(Style::new().fg(warn_col)),
            );
            py += 1;
        }

        let card_rect = Rect::new(panel.x, py, panel.width, cards_h);
        let cells: Vec<Rect> = if side_by_side {
            Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(card_rect)
                .to_vec()
        } else {
            Layout::vertical([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(card_rect)
                .to_vec()
        };
        draw_side_card(
            f,
            pal,
            cells[0],
            "Opus",
            theme::CLAUDE,
            &d.opus_view,
            &d.opus_reason,
            alpha,
        );
        draw_side_card(
            f,
            pal,
            cells[1],
            neon_title,
            neon_col,
            &d.neon_view,
            &d.neon_reason,
            alpha,
        );
        py += cards_h;
    }
}

enum BlockKind<'a> {
    Prompt {
        lines: Vec<String>,
    },
    Gap,
    Answer {
        turn_idx: usize,
        rows: Vec<MdRow>,
        body_w: usize,
    },
    Pending,
    Agreed {
        turn_idx: usize,
    },
    Chip {
        turn_idx: usize,
        disagreements: &'a [Disagreement],
        expanded: bool,
    },
    Panel {
        disagreements: &'a [Disagreement],
        alpha: f32,
    },
}

struct VBlock<'a> {
    start: usize,
    len: usize,
    kind: BlockKind<'a>,
}

const TURN_CACHE_MAX_ENTRIES: usize = 512;

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn pal_cache_key(pal: Pal) -> (u8, bool) {
    let tier = match pal.tier {
        theme::ColorTier::TrueColor => 0,
        theme::ColorTier::Color256 => 1,
        theme::ColorTier::Ansi16 => 2,
        theme::ColorTier::NoColor => 3,
    };
    (tier, pal.ascii)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TurnFingerprint {
    prompt_len: usize,
    prompt_hash: u64,
    answer_id_hash: u64,
    answer_body_len: usize,
    answer_body_hash: u64,
    disagreements_len: usize,
    expanded: bool,
    is_last: bool,
    revealed_chars: Option<usize>,
}

impl TurnFingerprint {
    fn for_turn(turn: &crate::app::Turn, is_last: bool, revealing: bool, reveal_n: usize) -> Self {
        let prompt_src = if !turn.prompt.is_empty() {
            turn.prompt.as_str()
        } else if let Some(doc) = &turn.answer {
            doc.prompt.as_str()
        } else {
            ""
        };
        let (answer_id_hash, answer_body_len, answer_body_hash, disagreements_len) =
            match &turn.answer {
                Some(doc) => (
                    fnv1a_64(doc.id.as_bytes()),
                    doc.markdown.len(),
                    fnv1a_64(doc.markdown.as_bytes()),
                    doc.disagreements.len(),
                ),
                None => (0, 0, 0, 0),
            };
        Self {
            prompt_len: prompt_src.len(),
            prompt_hash: fnv1a_64(prompt_src.as_bytes()),
            answer_id_hash,
            answer_body_len,
            answer_body_hash,
            disagreements_len,
            expanded: turn.expanded,
            is_last,
            revealed_chars: if is_last && revealing {
                Some(reveal_n)
            } else {
                None
            },
        }
    }
}

struct CachedTurnRows {
    prompt_lines: Vec<String>,
    answer_rows: Vec<MdRow>,
}

struct TurnRowCache {
    width: u16,
    pal_key: (u8, bool),
    entries: std::collections::HashMap<TurnFingerprint, CachedTurnRows>,
    #[cfg(test)]
    hits: usize,
    #[cfg(test)]
    misses: usize,
}

impl TurnRowCache {
    fn new() -> Self {
        Self {
            width: 0,
            pal_key: (0, false),
            entries: std::collections::HashMap::new(),
            #[cfg(test)]
            hits: 0,
            #[cfg(test)]
            misses: 0,
        }
    }

    fn get_or_build(
        &mut self,
        tw: u16,
        pal: Pal,
        fp: TurnFingerprint,
        build: impl FnOnce() -> CachedTurnRows,
    ) -> (Vec<String>, Vec<MdRow>) {
        let pal_key = pal_cache_key(pal);
        if self.width != tw
            || self.pal_key != pal_key
            || self.entries.len() > TURN_CACHE_MAX_ENTRIES
        {
            self.entries.clear();
            self.width = tw;
            self.pal_key = pal_key;
        }
        if let Some(cached) = self.entries.get(&fp) {
            #[cfg(test)]
            {
                self.hits += 1;
            }
            return (cached.prompt_lines.clone(), cached.answer_rows.clone());
        }
        #[cfg(test)]
        {
            self.misses += 1;
        }
        let built = build();
        let out = (built.prompt_lines.clone(), built.answer_rows.clone());
        self.entries.insert(fp, built);
        out
    }

    #[cfg(test)]
    fn reset_stats(&mut self) {
        self.hits = 0;
        self.misses = 0;
    }
}

thread_local! {
    static TURN_ROW_CACHE: std::cell::RefCell<TurnRowCache> =
        std::cell::RefCell::new(TurnRowCache::new());
}

/// Render a continuous chronological stacked transcript of all turns, slicing
/// only rows in `scroll..scroll + view_h` into the Ratatui buffer.
#[allow(clippy::too_many_arguments)]
fn draw_stacked_turns(
    f: &mut Frame,
    app: &App,
    pal: Pal,
    thread: Rect,
    tw: u16,
    x0: u16,
    now_ms: u64,
    m: crate::app::Motion,
    bubble_p: f32,
    rail_p: f32,
) -> bool {
    let turns = app.turns();
    let n_turns = turns.len();
    let body_w = usize::from(tw.saturating_sub(5)).max(1);
    let prompt_inner_w = usize::from(tw.saturating_sub(9)).max(1);
    let view_h = usize::from(thread.height);
    let mut blocks: Vec<VBlock<'_>> = Vec::new();
    let mut cursor = 0usize;

    fn push<'a>(blocks: &mut Vec<VBlock<'a>>, cursor: &mut usize, len: usize, kind: BlockKind<'a>) {
        if len > 0 {
            blocks.push(VBlock {
                start: *cursor,
                len,
                kind,
            });
            *cursor += len;
        }
    }

    for (turn_idx, turn) in turns.iter().enumerate() {
        let is_last = turn_idx + 1 == n_turns;
        let revealing = turn.answer.is_some() && is_last && app.reveal_in_progress(now_ms);
        let reveal_n = if revealing {
            app.revealed_chars(now_ms)
        } else {
            0
        };
        let fp = TurnFingerprint::for_turn(turn, is_last, revealing, reveal_n);
        let (wrapped, mut rows) = TURN_ROW_CACHE.with(|cache| {
            cache.borrow_mut().get_or_build(tw, pal, fp, || {
                let raw_prompt = if !turn.prompt.is_empty() {
                    strip_escapes(&turn.prompt)
                } else if let Some(doc) = &turn.answer {
                    strip_escapes(&doc.prompt)
                } else {
                    String::new()
                };
                let cleaned = crate::telemetry::footer::clean_prompt(&raw_prompt);
                let prompt_lines = wrap_prompt_lines(&cleaned, prompt_inner_w);
                let answer_rows = if let Some(doc) = &turn.answer {
                    let clean_md = if doc
                        .markdown
                        .bytes()
                        .any(|b| b == 0x1b || (b < 0x20 && b != b'\n' && b != b'\t'))
                    {
                        strip_escapes(&doc.markdown)
                    } else {
                        doc.markdown.clone()
                    };
                    let shown_md = if revealing {
                        match clean_md.char_indices().nth(reveal_n) {
                            Some((idx, _)) => &clean_md[..idx],
                            None => &clean_md,
                        }
                    } else {
                        &clean_md
                    };
                    render_markdown(shown_md, pal, body_w)
                } else {
                    Vec::new()
                };
                CachedTurnRows {
                    prompt_lines,
                    answer_rows,
                }
            })
        });
        let bubble_h = wrapped.len() + 2;
        push(
            &mut blocks,
            &mut cursor,
            bubble_h,
            BlockKind::Prompt { lines: wrapped },
        );

        if let Some(doc) = &turn.answer {
            if revealing {
                let caret_col = if app.animating() {
                    let pulse = 0.5 + 0.5 * (app.t * 6.0).sin();
                    pal.tween(theme::IRIS, theme::TEXT, pulse * 0.72)
                } else {
                    pal.c(theme::IRIS)
                };
                let caret = Span::styled(pal.glyph("▌", "_"), Style::new().fg(caret_col));
                if let Some(last) = rows.last_mut() {
                    let last_w: usize = last.spans.iter().map(|s| s.content.width()).sum();
                    if last_w < body_w {
                        last.spans.push(caret);
                    } else {
                        rows.push(MdRow {
                            spans: vec![caret],
                            is_blank: false,
                            is_code: false,
                        });
                    }
                } else {
                    rows.push(MdRow {
                        spans: vec![caret],
                        is_blank: false,
                        is_code: false,
                    });
                }
            }
            if !rows.is_empty() {
                push(&mut blocks, &mut cursor, 1, BlockKind::Gap);
                let len = rows.len();
                push(
                    &mut blocks,
                    &mut cursor,
                    len,
                    BlockKind::Answer {
                        turn_idx,
                        rows,
                        body_w,
                    },
                );
            }
            if doc.disagreements.is_empty() {
                push(&mut blocks, &mut cursor, 1, BlockKind::Gap);
                push(&mut blocks, &mut cursor, 1, BlockKind::Agreed { turn_idx });
            } else {
                push(&mut blocks, &mut cursor, 1, BlockKind::Gap);
                push(
                    &mut blocks,
                    &mut cursor,
                    3,
                    BlockKind::Chip {
                        turn_idx,
                        disagreements: &doc.disagreements,
                        expanded: turn.expanded,
                    },
                );
                if turn.expanded {
                    let (target_panel_h, _) =
                        expanded_panel_height(&doc.disagreements, tw, thread.height, 3);
                    let anim_h = if is_last && app.animating() {
                        (f32::from(target_panel_h) * m.expand).round() as u16
                    } else {
                        target_panel_h
                    };
                    if anim_h > 0 {
                        push(
                            &mut blocks,
                            &mut cursor,
                            usize::from(anim_h),
                            BlockKind::Panel {
                                disagreements: &doc.disagreements,
                                alpha: if is_last && app.animating() {
                                    m.expand
                                } else {
                                    1.0
                                },
                            },
                        );
                    }
                }
            }
        } else if is_last {
            push(&mut blocks, &mut cursor, 1, BlockKind::Gap);
            push(&mut blocks, &mut cursor, 1, BlockKind::Pending);
        }
        // Non-last unanswered turns omit "No answer yet" so rapid prompts stack cleanly.

        if !is_last {
            push(&mut blocks, &mut cursor, 1, BlockKind::Gap);
        }
    }

    let total_rows = cursor;
    let max_scroll = total_rows.saturating_sub(view_h);
    let scroll = if app.follow() {
        max_scroll
    } else {
        app.scroll().min(max_scroll)
    };
    let card_rect = Rect::new(x0, thread.y, tw, thread.height);
    app.record_thread(card_rect, total_rows);

    let view_end = scroll + view_h;
    let mut chip_hits = Vec::new();
    let mut copy_turn: Option<usize> = None;

    let bubble_border = pal.tween(theme::BG, theme::BORDER, bubble_p);
    let bubble_bg = pal.tween(theme::BG, theme::CARD, bubble_p);
    let you_col = pal.tween(theme::BG, theme::MUTED, bubble_p);
    let prompt_col = pal.tween(theme::BG, theme::TEXT, bubble_p);

    for b in &blocks {
        let b_end = b.start + b.len;
        if b_end <= scroll || b.start >= view_end {
            continue;
        }
        let vis_start = b.start.max(scroll);
        let vis_end = b_end.min(view_end);
        let y_screen = thread.y + (vis_start - scroll) as u16;
        let h_screen = (vis_end - vis_start) as u16;
        let local_skip = vis_start - b.start;
        let rect = Rect::new(x0, y_screen, tw, h_screen);

        match &b.kind {
            BlockKind::Gap => {}
            BlockKind::Prompt { lines } => {
                // Draw only the visible rows of the rounded prompt card.
                let buf = f.buffer_mut();
                let top_ch = if pal.ascii { "-" } else { "─" };
                let side_ch = if pal.ascii { "|" } else { "│" };
                let tl = if pal.ascii { "+" } else { "╭" };
                let tr = if pal.ascii { "+" } else { "╮" };
                let bl = if pal.ascii { "+" } else { "╰" };
                let br = if pal.ascii { "+" } else { "╯" };
                let border_st = Style::new().fg(bubble_border).bg(bubble_bg);
                let inner_st = Style::new().bg(bubble_bg);
                for dy in 0..h_screen {
                    let row_in_block = local_skip + usize::from(dy);
                    let sy = y_screen + dy;
                    for dx in 0..tw {
                        if let Some(cell) = buf.cell_mut((x0 + dx, sy)) {
                            cell.set_style(inner_st);
                            cell.set_symbol(" ");
                        }
                    }
                    if row_in_block == 0 {
                        let line = format!(
                            "{tl}{}{tr}",
                            top_ch.repeat(usize::from(tw.saturating_sub(2)))
                        );
                        put(buf, rect, x0, sy, &line, border_st);
                    } else if row_in_block + 1 == b.len {
                        let line = format!(
                            "{bl}{}{br}",
                            top_ch.repeat(usize::from(tw.saturating_sub(2)))
                        );
                        put(buf, rect, x0, sy, &line, border_st);
                    } else {
                        put(buf, rect, x0, sy, side_ch, border_st);
                        put(buf, rect, x0 + tw.saturating_sub(1), sy, side_ch, border_st);
                        let li = row_in_block - 1;
                        if let Some(txt) = lines.get(li) {
                            let content_x = x0 + 2;
                            if li == 0 {
                                put(
                                    buf,
                                    rect,
                                    content_x,
                                    sy,
                                    "you  ",
                                    Style::new().fg(you_col).bg(bubble_bg),
                                );
                                put(
                                    buf,
                                    rect,
                                    content_x + 5,
                                    sy,
                                    txt,
                                    Style::new().fg(prompt_col).bg(bubble_bg),
                                );
                            } else {
                                put(
                                    buf,
                                    rect,
                                    content_x + 5,
                                    sy,
                                    txt,
                                    Style::new().fg(prompt_col).bg(bubble_bg),
                                );
                            }
                        }
                    }
                }
            }
            BlockKind::Answer {
                turn_idx,
                rows,
                body_w,
            } => {
                copy_turn = Some(*turn_idx);
                draw_answer_rows(f, pal, rect, rows, local_skip, *body_w, rail_p);
            }
            BlockKind::Pending => {
                put(
                    f.buffer_mut(),
                    rect,
                    x0 + 2,
                    y_screen,
                    pal.glyph("Waiting for answer…", "Waiting for answer..."),
                    pal.fg(theme::MUTED),
                );
            }
            BlockKind::Agreed { turn_idx } => {
                copy_turn = Some(*turn_idx);
                put(
                    f.buffer_mut(),
                    rect,
                    x0 + 2,
                    y_screen,
                    pal.glyph("✦ Opus & Neon agreed", "* Opus & Neon agreed"),
                    pal.fg(theme::MUTED),
                );
            }
            BlockKind::Chip {
                turn_idx,
                disagreements,
                expanded,
            } => {
                chip_hits.push((*turn_idx, rect));
                if local_skip == 0 && h_screen == 3 {
                    draw_disagreement_chip(f, pal, rect, disagreements, *expanded, m);
                } else {
                    // Partially clipped chip: render the visible line cleanly.
                    let cc = chip_colors(pal, m);
                    let bolt = pal.glyph("⚡", "!");
                    let label = format!(" {bolt} {} disagreement(s)", disagreements.len());
                    put(
                        f.buffer_mut(),
                        rect,
                        x0 + 1,
                        y_screen,
                        &trunc(&label, usize::from(tw.saturating_sub(2))),
                        Style::new().fg(cc.warn).bg(cc.bg),
                    );
                }
            }
            BlockKind::Panel {
                disagreements,
                alpha,
            } => {
                draw_disagreement_panel(f, app, pal, rect, disagreements, tw, *alpha);
            }
        }
    }

    app.record_chip_hits(chip_hits);
    app.record_copy_turn(copy_turn);
    total_rows > view_h
}

pub(crate) fn draw_thread_at(
    f: &mut Frame,
    app: &App,
    pal: Pal,
    thread: Rect,
    now_ms: u64,
) -> bool {
    if thread.width < 12 || thread.height == 0 {
        return false;
    }
    let tw = thread.width.saturating_sub(2).min(88);
    let x0 = thread.x + (thread.width - tw) / 2;
    let y = std::cell::Cell::new(thread.y);
    let bottom = thread.bottom();
    let take = |h: u16| {
        let h = h.min(bottom.saturating_sub(y.get()));
        let r = Rect::new(x0, y.get(), tw, h);
        y.set(y.get() + h);
        r
    };

    let m = app.motion(now_ms);
    let bubble_p = ((m.screen_in - 0.15) / 0.85).clamp(0.0, 1.0);
    let rail_p = ((m.screen_in - 0.25) / 0.75).clamp(0.0, 1.0);

    app.record_chip_hits(Vec::new());
    app.record_copy_turn(None);

    let turns = app.turns();
    if !turns.is_empty() {
        return draw_stacked_turns(f, app, pal, thread, tw, x0, now_ms, m, bubble_p, rail_p);
    }

    if app.live.is_some() {
        let card = take(1);
        put(
            f.buffer_mut(),
            card,
            card.x + 2,
            card.y,
            pal.glyph(
                "No answer yet — ask Big Brain below",
                "No answer yet -- ask Big Brain below",
            ),
            pal.fg(theme::MUTED),
        );
        app.record_thread(card, 1);
        return false;
    }

    // Demo fallback (no live telemetry and no turns).
    let bubble_slot = take(3);
    let bubble = if bubble_p < 0.45 && thread.height >= 6 {
        Rect {
            y: (bubble_slot.y + 1).min(bottom.saturating_sub(bubble_slot.height)),
            ..bubble_slot
        }
    } else {
        bubble_slot
    };
    let bubble_border = pal.tween(theme::BG, theme::BORDER, bubble_p);
    let bubble_bg = pal.tween(theme::BG, theme::CARD, bubble_p);
    let you_col = pal.tween(theme::BG, theme::MUTED, bubble_p);
    let prompt_col = pal.tween(theme::BG, theme::TEXT, bubble_p);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(Style::new().fg(bubble_border))
        .style(Style::new().bg(bubble_bg));
    let inner = block.inner(bubble);
    f.render_widget(block, bubble);
    let padded = Rect {
        x: inner.x + u16::from(inner.width > 1),
        width: inner.width.saturating_sub(1),
        ..inner
    };
    let shown_prompt = trunc(
        &app.prompt_text(),
        usize::from(padded.width).saturating_sub(5),
    );
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("you  ", Style::new().fg(you_col)),
            Span::styled(shown_prompt, Style::new().fg(prompt_col)),
        ])),
        padded,
    );
    take(1);

    // Chip first (so it always keeps its rows), answer takes what is left.
    let target_panel_h: u16 = if tw >= 70 { 7 } else { 12 };
    let panel_h: u16 = if m.expand > 0.01 {
        (f32::from(target_panel_h) * m.expand).round() as u16
    } else {
        0
    };
    let chip_h = 3 + panel_h;
    let avail = bottom.saturating_sub(y.get());
    let body_w = usize::from(tw.saturating_sub(5));
    let mut rows: Vec<(String, Style, Option<Color>)> = vec![
        (HEADING.into(), bold(pal.fg(theme::BONE)), None),
        (String::new(), Style::new(), None),
    ];
    let dots = [theme::CLAUDE, theme::KEY, theme::GEMINI];
    for (i, (title, body)) in BULLETS.iter().enumerate() {
        if i > 0 {
            rows.push((String::new(), Style::new(), None));
        }
        rows.push(((*title).into(), bold(pal.fg(theme::BONE)), Some(dots[i])));
        for l in wrap(body, body_w) {
            rows.push((
                l,
                Style::new().fg(pal.mix(theme::TEXT, theme::BG, 0.22)),
                None,
            ));
        }
    }
    let answer_h = (rows.len() as u16).min(avail.saturating_sub(chip_h + 1));
    let card = take(answer_h);
    let denom = f32::from(card.height.saturating_sub(1).max(1));
    for i in 0..card.height {
        draw_rail_cell(f.buffer_mut(), pal, card, i, denom, rail_p);
        if let Some((text, style, dot)) = rows.get(usize::from(i)) {
            let buf = f.buffer_mut();
            if let Some(d) = dot {
                put(
                    buf,
                    card,
                    card.x + 2,
                    card.y + i,
                    pal.glyph("●", "o"),
                    pal.fg(*d),
                );
            }
            put(
                buf,
                card,
                card.x + if dot.is_some() { 4 } else { 2 },
                card.y + i,
                text,
                *style,
            );
        }
    }
    take(1);

    // Disagreement chip.
    let chip = take(chip_h.min(3));
    let cc = chip_colors(pal, m);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(if pal.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(Style::new().fg(cc.border))
        .style(Style::new().bg(cc.bg));
    let inner = block.inner(chip);
    f.render_widget(block, chip);
    let hint = if app.expanded {
        "[Tab to collapse]"
    } else {
        "[Tab to expand]"
    };
    render_chip_line(
        f,
        inner,
        Line::from(vec![
            Span::raw(" "),
            Span::styled(pal.glyph("⚡", "!"), bold(Style::new().fg(cc.bolt))),
            Span::styled(" 1 disagreement", bold(Style::new().fg(cc.warn))),
            Span::styled(" · ", Style::new().fg(cc.faint)),
            Span::styled(
                "Stack choice (Ratatui vs OpenTUI)",
                Style::new().fg(cc.text),
            ),
            Span::styled(" · ", Style::new().fg(cc.faint)),
            Span::styled(hint, Style::new().fg(cc.iris)),
        ]),
        cc.bg,
    );

    if m.expand > 0.01 && panel_h > 0 {
        let panel = take(panel_h);
        let views = [
            ("Opus · arch", OPUS_VIEW, theme::CLAUDE),
            ("Neon · ToS & UI", NEON_VIEW, theme::GEMINI),
        ];
        let cells: Vec<Rect> = if tw >= 70 {
            Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(panel)
                .to_vec()
        } else {
            Layout::vertical([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(panel)
                .to_vec()
        };
        let alpha = m.expand;
        for (cell, (title, body, col)) in cells.into_iter().zip(views) {
            let b_col = pal.tween(theme::BG, col, alpha);
            let bg_col = pal.tween(theme::BG, theme::FILL, alpha);
            let text_col = pal.tween(theme::BG, theme::TEXT, alpha);
            let block = Block::new()
                .borders(Borders::ALL)
                .border_type(if pal.ascii {
                    BorderType::Plain
                } else {
                    BorderType::Rounded
                })
                .border_style(Style::new().fg(b_col))
                .title(Span::styled(
                    format!(" {title} "),
                    bold(Style::new().fg(b_col)),
                ))
                .style(Style::new().bg(bg_col));
            let inner = block.inner(cell);
            f.render_widget(block, cell);
            f.render_widget(
                Paragraph::new(body)
                    .style(Style::new().fg(text_col))
                    .wrap(Wrap { trim: true }),
                inner,
            );
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Screen};

    fn pal() -> Pal {
        Pal {
            tier: ColorTier::TrueColor,
            ascii: false,
        }
    }

    fn row_text(r: &MdRow) -> String {
        r.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn markdown_italic_links_chips_have_styles() {
        let segs = parse_inline_spans(
            "an *odd* [doc](https://x.y) and [Image #2] snake_case",
            pal(),
            theme::TEXT,
        );
        let find = |t: &str| segs.iter().find(|(s, _)| s == t).unwrap().1;
        assert!(find("odd").add_modifier.contains(Modifier::ITALIC));
        assert!(find("doc").add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(find(" (https://x.y)").fg, Some(pal().c(theme::MUTED)));
        assert!(find("[Image #2]").add_modifier.contains(Modifier::BOLD));
        let all: String = segs.iter().map(|(s, _)| s.as_str()).collect();
        assert!(all.contains("snake_case"));
    }

    #[test]
    fn markdown_table_renders_aligned_rows_that_fit() {
        let md = "| name | value |\n|---|---|\n| alpha | 1 |\n| a much longer cell | 22 |\n\nafter";
        for w in [60usize, 14, 4] {
            let rows = render_markdown(md, pal(), w);
            assert!(rows.len() >= 5, "{rows:?}");
            for r in &rows {
                assert!(row_text(r).width() <= w.max(1) + 3, "{w}: {}", row_text(r));
            }
        }
        let rows = render_markdown(md, pal(), 60);
        assert_eq!(row_text(&rows[0]).trim_end(), "name               │ value");
        assert!(row_text(&rows[1]).starts_with('─'));
        assert_eq!(row_text(&rows[2]).trim_end(), "alpha              │ 1");
        assert_eq!(row_text(rows.last().unwrap()), "after");
    }

    use crate::telemetry::answer::{AnswerDoc, Disagreement, save_answer};
    use crate::telemetry::reducer::Reducer;
    use crate::telemetry::{Envelope, Event};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn render_at(app: &App, w: u16, h: u16, now_ms: u64) -> String {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| {
            let area = f.area();
            let pal = Pal {
                tier: app.tier,
                ascii: app.ascii,
            };
            f.render_widget(Block::new().style(pal.bg(theme::BG)), area);
            let tier = size_tier(area);
            let mode = mode_for(app, tier, false);
            let hdr_h = if tier == SizeTier::Ultra {
                1
            } else if mode == BrainMode::Hero {
                (area.height / 2).clamp(5, 20)
            } else {
                5
            };
            let [_top, _hdr, _rule, thread, _prompt, _gap, foot] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Length(hdr_h),
                Constraint::Length(1),
                Constraint::Min(0),
                Constraint::Length(3),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .areas(area);
            let overflows = draw_thread_at(f, app, pal, thread, now_ms);
            let has_disagreements = app
                .current_answer()
                .is_some_and(|d| !d.disagreements.is_empty());
            let mut items = Vec::new();
            if app.reveal_in_progress(now_ms) {
                items.push("any key skip");
            }
            items.push("enter send");
            if has_disagreements {
                items.push(if app.expanded() {
                    "Tab collapse split"
                } else {
                    "Tab expand split"
                });
            }
            if overflows {
                items.push("PgUp/PgDn scroll");
            }
            items.push("^b cortex");
            items.push("^p peek");
            items.push("^q detach");
            footer(f, pal, foot, &items);
        })
        .unwrap();
        let buf = term.backend().buffer();
        let mut out = String::new();
        for y in 0..h {
            let mut skip = 0usize;
            for x in 0..w {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let sym = buf.cell((x, y)).unwrap().symbol();
                out.push_str(sym);
                skip = sym.width().saturating_sub(1);
            }
            out.push('\n');
        }
        out
    }

    fn app_with_doc(
        prompt: &str,
        markdown: &str,
        disagreements: Vec<Disagreement>,
        animate: bool,
    ) -> App {
        let dir = tempfile::tempdir().unwrap();
        let doc = AnswerDoc {
            id: "a1".into(),
            ts_ms: 100,
            prompt: prompt.into(),
            markdown: markdown.into(),
            disagreements,
        };
        save_answer(dir.path(), "s1", &doc).unwrap();
        let mut a = App::new(Screen::Idle, 0.0, animate, false, ColorTier::TrueColor)
            .with_live(Reducer::new())
            .with_chat(crate::app::ChatCfg {
                session: "s1".into(),
                spool_dir: dir.path().to_path_buf(),
                relay: Some("t1".into()),
            });
        a.on_telemetry_at(
            &Envelope {
                ts_ms: 100,
                event: Event::AnswerReady {
                    id: "a1".into(),
                    gist: "g".into(),
                    disagreement_count: 0,
                    top_topic: None,
                },
            },
            1000,
        );
        a
    }

    #[test]
    fn real_markdown_renders_headings_lists_code_and_strips_escapes() {
        let md = "\
# Main Title

Intro with **bold** and `inline_code`.
- First bullet
* Second bullet
1. Numbered item

> Quoted insight

---

```rust
let x = 1;
```
\x1b[31mSafe\x1b[0m text.";
        let a = app_with_doc("How does it work?", md, vec![], false);
        let out = render_at(&a, 120, 40, 1000);
        for needle in [
            "you  How does it work?",
            "Main Title",
            "Intro with bold and inline_code.",
            "● First bullet",
            "● Second bullet",
            "1. Numbered item",
            "│ Quoted insight",
            "let x = 1;",
            "Safe text.",
        ] {
            assert!(out.contains(needle), "missing {needle:?}:\n{out}");
        }
        assert!(!out.contains("\x1b["), "escape leaked:\n{out}");
        assert!(!out.contains("**bold**"), "raw bold markers leaked:\n{out}");
    }

    #[test]
    fn typewriter_reveal_caret_skip_and_utf8_safety() {
        let md = "héllo 🦀 world — **bold**\n```rust\nlet unclosed = 42;";
        let mut a = app_with_doc("utf8", md, vec![], true);

        // Early reveal: partial text + caret + skip hint
        let early = render_at(&a, 100, 30, 1030);
        assert!(early.contains("▌"), "expected live caret:\n{early}");
        assert!(
            early.contains("any key skip"),
            "expected skip hint:\n{early}"
        );

        // Every char boundary must render without panicking, even mid-fence
        for dt in 0..=40 {
            let _ = render_at(&a, 100, 30, 1000 + dt * 10);
        }

        // Full reveal: no caret, full text
        let full = render_at(&a, 100, 30, 5000);
        assert!(
            !full.contains("▌"),
            "unexpected caret after reveal:\n{full}"
        );
        assert!(full.contains("let unclosed = 42;"), "{full}");

        // Instant reveal when animate=false
        let static_app = app_with_doc("utf8", md, vec![], false);
        let static_out = render_at(&static_app, 100, 30, 1000);
        assert!(!static_out.contains("▌"));
        assert!(static_out.contains("let unclosed = 42;"));

        // Any key skips reveal
        a.on_key_at(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), 1030);
        let skipped = render_at(&a, 100, 30, 1030);
        assert!(!skipped.contains("▌"));
        assert!(skipped.contains("let unclosed = 42;"));
    }

    #[test]
    fn scroll_reveals_later_lines_and_clamps_overscroll() {
        let md = (1..=40)
            .map(|i| format!("Line {i:02} of the long answer"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut a = app_with_doc("long", &md, vec![], false);
        // Auto-follow starts at the bottom showing the final lines.
        let bottom = render_at(&a, 100, 26, 1000);
        assert!(bottom.contains("Line 40"), "{bottom}");
        assert!(bottom.contains("PgUp/PgDn scroll"), "{bottom}");

        // Scrolling up reveals the earlier lines; overscroll clamps cleanly.
        for _ in 0..20 {
            a.on_key_at(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE), 1000);
        }
        let top = render_at(&a, 100, 26, 1000);
        assert!(top.contains("Line 01"), "{top}");
        assert_eq!(a.scroll(), 0);
    }

    #[test]
    fn zero_disagreements_shows_sleek_agreed_note() {
        let a = app_with_doc("q", "All good.", vec![], false);
        let out = render_at(&a, 100, 30, 1000);
        assert!(out.contains("✦ Opus & Neon agreed"), "{out}");
        assert!(!out.contains("⚡"), "{out}");
    }

    #[test]
    fn one_disagreement_collapsed_and_expanded_side_by_side_and_stacked() {
        let d = Disagreement {
            topic: "Renderer".into(),
            opus_view: "Ratatui".into(),
            opus_reason: "Zero JS runtime".into(),
            neon_view: "Ratatui too".into(),
            neon_reason: "Keep CLI unmodified".into(),
        };
        let mut a = app_with_doc("stack?", "Summary body.", vec![d], false);
        let collapsed = render_at(&a, 140, 40, 1000);
        assert!(
            collapsed.contains("⚡ 1 disagreement · Renderer · [Tab to expand]"),
            "{collapsed}"
        );

        a.on_key_at(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), 1000);
        let wide = render_at(&a, 140, 40, 1000);
        assert!(wide.contains("[Tab to collapse]"), "{wide}");
        assert!(wide.contains("Zero JS runtime"), "{wide}");
        assert!(wide.contains("Keep CLI unmodified"), "{wide}");
        // Side-by-side: Opus and Neon card titles appear on the same row
        assert!(
            wide.lines()
                .any(|l| l.contains("Opus") && l.contains("Neon")),
            "expected side-by-side cards at 140x40:\n{wide}"
        );

        // Stacked at narrow width (< 70)
        let narrow = render_at(&a, 64, 36, 1000);
        let narrow_lines: Vec<&str> = narrow.lines().collect();
        let opus_row = narrow_lines
            .iter()
            .position(|l| l.contains("─ Opus ") || l.contains("Opus"))
            .unwrap();
        let neon_row = narrow_lines
            .iter()
            .rposition(|l| l.contains("─ Neon ") || l.contains("Neon"))
            .unwrap();
        assert!(
            neon_row > opus_row,
            "expected stacked cards at 64x36:\n{narrow}"
        );
    }

    #[test]
    fn multiple_disagreements_expanded_and_overflow_safe() {
        let ds = (1..=3)
            .map(|i| Disagreement {
                topic: format!("Topic {i}"),
                opus_view: format!("Opus view {i}"),
                opus_reason: format!("Opus reason {i}"),
                neon_view: format!("Neon view {i}"),
                neon_reason: String::new(),
            })
            .collect();
        let mut a = app_with_doc("multi?", "Body text.", ds, false);
        let collapsed = render_at(&a, 140, 40, 1000);
        assert!(
            collapsed.contains("⚡ 3 disagreements · Topic 1 (+2 more) · [Tab to expand]"),
            "{collapsed}"
        );

        a.on_key_at(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), 1000);
        let expanded = render_at(&a, 140, 50, 1000);
        assert!(expanded.contains("Topic 1"), "{expanded}");
        assert!(expanded.contains("Opus view 1"), "{expanded}");
        assert!(expanded.contains("Neon view 2"), "{expanded}");

        // Tight height never panics and shows +K more if cards overflow
        let tight = render_at(&a, 140, 24, 1000);
        assert!(tight.contains("Opus view 1"), "{tight}");
    }

    fn draw_buf_at(app: &App, w: u16, h: u16, now_ms: u64) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| {
            let area = f.area();
            let pal = Pal {
                tier: app.tier,
                ascii: app.ascii,
            };
            f.render_widget(Block::new().style(pal.bg(theme::BG)), area);
            draw_at(f, app, pal, area, now_ms);
        })
        .unwrap();
        term.backend().buffer().clone()
    }

    fn rule_info(buf: &ratatui::buffer::Buffer) -> Option<(u16, usize)> {
        for y in 1..buf.area.height {
            let has_corner = (0..buf.area.width).any(|x| buf.cell((x, y)).unwrap().symbol() == "╭");
            if has_corner {
                continue;
            }
            let count = (0..buf.area.width)
                .filter(|&x| buf.cell((x, y)).unwrap().symbol() == "─")
                .count();
            if count > 0 {
                return Some((y, count));
            }
        }
        None
    }

    fn chip_border_info(buf: &ratatui::buffer::Buffer) -> (u16, Color) {
        let bolt_y = (0..buf.area.height)
            .find(|&y| (0..buf.area.width).any(|x| buf.cell((x, y)).unwrap().symbol() == "⚡"))
            .expect("chip bolt row");
        let top_y = bolt_y - 1;
        let top_x = (0..buf.area.width)
            .find(|&x| buf.cell((x, top_y)).unwrap().symbol() == "╭")
            .expect("chip top-left corner");
        let fg = buf.cell((top_x, top_y)).unwrap().fg;
        (bolt_y + 1, fg)
    }

    fn panel_rows_below(buf: &ratatui::buffer::Buffer, chip_bottom_y: u16) -> usize {
        let limit = buf.area.height.saturating_sub(5);
        ((chip_bottom_y + 1)..limit)
            .filter(|&y| {
                (0..buf.area.width)
                    .any(|x| matches!(buf.cell((x, y)).unwrap().symbol(), "╭" | "│" | "╰" | "─"))
            })
            .count()
    }

    #[test]
    fn answering_motion_morph_rule_chip_and_tab_expand() {
        let make_app = |animate: bool| {
            let dir = tempfile::tempdir().unwrap();
            let doc = AnswerDoc {
                id: "a1".into(),
                ts_ms: 100,
                prompt: "Motion test?".into(),
                markdown: "Summary body.".into(),
                disagreements: vec![Disagreement {
                    topic: "Renderer".into(),
                    opus_view: "Ratatui".into(),
                    opus_reason: "Zero JS runtime and deterministic cell buffers across all terminal tiers with clean layout math.".into(),
                    neon_view: "Ratatui too".into(),
                    neon_reason: "Keep CLI unmodified and preserve strict separation between control and telemetry planes.".into(),
                }],
            };
            save_answer(dir.path(), "s1", &doc).unwrap();
            let mut a = App::new(Screen::Idle, 0.0, animate, false, ColorTier::TrueColor)
                .with_live(Reducer::new())
                .with_chat(crate::app::ChatCfg {
                    session: "s1".into(),
                    spool_dir: dir.path().to_path_buf(),
                    relay: Some("t1".into()),
                });
            a.on_telemetry_at(
                &Envelope {
                    ts_ms: 500,
                    event: Event::Working { half: Half::Opus },
                },
                500,
            );
            a.sync_live(500);
            a.on_telemetry_at(
                &Envelope {
                    ts_ms: 1000,
                    event: Event::AnswerReady {
                        id: "a1".into(),
                        gist: "g".into(),
                        disagreement_count: 1,
                        top_topic: Some("Renderer".into()),
                    },
                },
                1000,
            );
            (a, dir)
        };

        let (mut app, _dir) = make_app(true);
        let hero_h = (40_u16 / 2).clamp(5, 20);

        // (a) Mid-transition Thinking -> Answering at t+180ms vs settled at t+1000ms.
        let mid_buf = draw_buf_at(&app, 140, 40, 1180);
        let (rule_y_mid, rule_len_mid) = rule_info(&mid_buf).expect("mid rule");
        let hdr_h_mid = rule_y_mid - 1;
        assert!(
            hdr_h_mid > 7 && hdr_h_mid < hero_h,
            "expected hdr_h between 7 and {hero_h}, got {hdr_h_mid}"
        );

        let settled_buf = draw_buf_at(&app, 140, 40, 2000);
        let (rule_y_set, rule_len_set) = rule_info(&settled_buf).expect("settled rule");
        assert_eq!(rule_y_set - 1, 7, "Full tier header is 7 rows");
        assert!(
            rule_len_mid < rule_len_set,
            "expected mid rule {rule_len_mid} < settled {rule_len_set}"
        );

        // (d) chip_glow mid-pulse shifts chip border fg relative to settled state.
        let glow_buf = draw_buf_at(&app, 140, 40, 1190);
        let (_, glow_fg) = chip_border_info(&glow_buf);
        let (chip_bottom_y, settled_fg) = chip_border_info(&settled_buf);
        assert_ne!(
            glow_fg, settled_fg,
            "expected chip_glow border fg to shift from settled"
        );
        assert_eq!(panel_rows_below(&settled_buf, chip_bottom_y), 0);

        // (b) Reduced motion (animate=false) snaps hdr_h and rule immediately at t+0ms.
        let (static_app, _sdir) = make_app(false);
        let snap_buf = draw_buf_at(&static_app, 140, 40, 1000);
        let (rule_y_snap, rule_len_snap) = rule_info(&snap_buf).expect("snap rule");
        assert_eq!(rule_y_snap - 1, 7);
        assert_eq!(rule_len_snap, rule_len_set);

        // (c) Tab expand animates panel height progressively at t+100ms vs t+500ms,
        // and collapses smoothly back down after second Tab.
        app.on_key_at(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), 2000);
        let exp_100 = draw_buf_at(&app, 140, 40, 2100);
        let (cb_100, _) = chip_border_info(&exp_100);
        let h_100 = panel_rows_below(&exp_100, cb_100);

        let exp_500 = draw_buf_at(&app, 140, 40, 2500);
        let (cb_500, _) = chip_border_info(&exp_500);
        let h_500 = panel_rows_below(&exp_500, cb_500);
        assert!(
            h_100 > 0 && h_100 < h_500,
            "expected progressive expand: h_100={h_100}, h_500={h_500}"
        );

        app.on_key_at(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), 3000);
        let col_100 = draw_buf_at(&app, 140, 40, 3100);
        let (cb_col, _) = chip_border_info(&col_100);
        let h_col = panel_rows_below(&col_100, cb_col);
        assert!(
            h_col < h_500,
            "expected collapsing panel h_col={h_col} < h_500={h_500}"
        );

        let col_500 = draw_buf_at(&app, 140, 40, 3500);
        let (cb_done, _) = chip_border_info(&col_500);
        assert_eq!(panel_rows_below(&col_500, cb_done), 0);
    }

    #[test]
    fn disagreement_chip_has_left_pad_and_no_bg_notch_after_the_bolt() {
        let d = Disagreement {
            topic: "Renderer".into(),
            opus_view: "a".into(),
            opus_reason: "b".into(),
            neon_view: "c".into(),
            neon_reason: "d".into(),
        };
        let a = app_with_doc("q", "Body.", vec![d.clone()], false);
        let pal = Pal {
            tier: a.tier,
            ascii: false,
        };
        let m = a.motion(1000);
        let bg = pal.c(chip_colors(pal, m).bg);
        // Read the frame buffer itself: the backend skips the cell a wide
        // glyph covers, which would hide the very notch under test.
        let mut term = Terminal::new(TestBackend::new(80, 3)).unwrap();
        let mut buf = ratatui::buffer::Buffer::default();
        term.draw(|f| {
            draw_disagreement_chip(f, pal, Rect::new(0, 0, 80, 3), &[d], false, m);
            buf = f.buffer_mut().clone();
        })
        .unwrap();
        assert_eq!(buf[(1, 1)].symbol(), " ", "pad before the bolt");
        assert_eq!(buf[(2, 1)].symbol(), "⚡");
        for x in 1..79 {
            assert_eq!(buf[(x, 1)].bg, bg, "x={x}");
        }
        // Demo fallback (no live answer): same pad, same background.
        let demo = App::new(Screen::Answering, 3.3, false, false, ColorTier::TrueColor);
        let mut term = Terminal::new(TestBackend::new(140, 40)).unwrap();
        let mut buf = ratatui::buffer::Buffer::default();
        term.draw(|f| {
            crate::ui::draw(f, &demo);
            buf = f.buffer_mut().clone();
        })
        .unwrap();
        let (x, y) = (0..40)
            .flat_map(|y| (0..140).map(move |x| (x, y)))
            .find(|&(x, y)| buf[(x, y)].symbol() == "⚡")
            .expect("demo chip drawn");
        assert_eq!(buf[(x - 1, y)].symbol(), " ");
        let chip_bg = buf[(x, y)].bg;
        for dx in 0..4 {
            assert_eq!(buf[(x + dx, y)].bg, chip_bg, "dx={dx}");
        }
    }

    #[test]
    fn compact_header_is_7_rows_on_full_tier_only_and_never_panics() {
        for (w, h, rows) in [
            (140, 40, 7),
            (116, 36, 7),
            (115, 40, 5),
            (100, 30, 5),
            (80, 24, 5),
        ] {
            let app = App::new(Screen::Answering, 3.3, false, false, ColorTier::TrueColor);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| crate::ui::draw(f, &app)).unwrap();
            let buf = term.backend().buffer();
            let rule_y = (1..h)
                .find(|&y| buf[(w / 2, y)].symbol() == "─")
                .expect("rule drawn");
            assert_eq!(rule_y - 1, rows, "{w}x{h}");
            // Full tier: a blank row above and below the brain's centre column.
            if rows == 7 {
                let blank = |y: u16| (w / 2 - 6..w / 2 + 6).all(|x| buf[(x, y)].symbol() == " ");
                assert!(blank(1) && blank(7), "{w}x{h}");
                assert!(!blank(2) && !blank(6), "{w}x{h}");
            }
        }
        for (w, h) in [(0, 0), (1, 1), (20, 5), (116, 36), (400, 120)] {
            let app = App::new(Screen::Answering, 3.3, true, false, ColorTier::TrueColor);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| crate::ui::draw(f, &app)).unwrap();
        }
    }

    #[test]
    fn answering_compact_wings_use_style_wing_and_keep_l2() {
        let mut r = crate::telemetry::reducer::Reducer::new();
        r.apply(&crate::telemetry::Envelope {
            ts_ms: 1000,
            event: crate::telemetry::Event::StandIn {
                active: true,
                model: Some("sonnet".into()),
            },
        });
        let mut app =
            App::new(Screen::Answering, 3.3, false, false, ColorTier::TrueColor).with_live(r);
        app.screen = Screen::Answering;
        let mut term = Terminal::new(TestBackend::new(140, 40)).unwrap();
        term.draw(|f| crate::ui::draw(f, &app)).unwrap();
        let buf = term.backend().buffer();
        let header_text: String = (0..18)
            .flat_map(|y| (0..140).map(move |x| (x, y)))
            .map(|(x, y)| buf[(x, y)].symbol())
            .collect();
        assert!(
            header_text.contains("stand-in") || header_text.contains("sonnet"),
            "expected StandIn state on answering header: {header_text}"
        );
        for (w, h) in [(0, 0), (1, 1), (20, 5)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| crate::ui::draw(f, &app)).unwrap();
        }
    }

    #[test]
    fn stacked_turns_cache_hits_on_scroll_and_invalidates() {
        let dir = tempfile::tempdir().unwrap();
        let d1 = AnswerDoc {
            id: "1".into(),
            ts_ms: 1000,
            prompt: "first?".into(),
            markdown: "one\ntwo\nthree\nfour\nfive".into(),
            disagreements: Vec::new(),
        };
        let d2 = AnswerDoc {
            id: "2".into(),
            ts_ms: 2000,
            prompt: "second?".into(),
            markdown: "alpha\nbeta\ngamma".into(),
            disagreements: Vec::new(),
        };
        save_answer(dir.path(), "s1", &d1).unwrap();
        save_answer(dir.path(), "s1", &d2).unwrap();

        let mut app = App::new(Screen::Answering, 3.3, false, false, ColorTier::TrueColor)
            .with_live(Reducer::new())
            .with_chat(crate::app::ChatCfg {
                session: "s1".into(),
                spool_dir: dir.path().to_path_buf(),
                relay: Some("t1".into()),
            });
        app.on_telemetry_at(
            &Envelope {
                ts_ms: 1000,
                event: Event::AnswerReady {
                    id: "1".into(),
                    gist: "g1".into(),
                    disagreement_count: 0,
                    top_topic: None,
                },
            },
            1000,
        );
        app.on_telemetry_at(
            &Envelope {
                ts_ms: 2000,
                event: Event::AnswerReady {
                    id: "2".into(),
                    gist: "g2".into(),
                    disagreement_count: 0,
                    top_topic: None,
                },
            },
            2000,
        );
        app.screen = Screen::Answering;

        let stats = || TURN_ROW_CACHE.with(|c| (c.borrow().hits, c.borrow().misses));
        let reset = || TURN_ROW_CACHE.with(|c| c.borrow_mut().reset_stats());

        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        TURN_ROW_CACHE.with(|c| c.borrow_mut().entries.clear());
        reset();
        term.draw(|f| crate::ui::draw(f, &app)).unwrap();
        assert_eq!(stats(), (0, 2), "first draw should miss for both turns");

        // Scrolling on steady turns must be 100% cache hits.
        reset();
        app.on_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::PageUp,
        ));
        term.draw(|f| crate::ui::draw(f, &app)).unwrap();
        assert_eq!(stats(), (2, 0), "scroll should hit cache for all turns");

        // Width change clears and misses for both turns.
        reset();
        let mut wide = Terminal::new(TestBackend::new(60, 24)).unwrap();
        wide.draw(|f| crate::ui::draw(f, &app)).unwrap();
        assert_eq!(stats(), (0, 2), "width change should invalidate cache");

        // Updating answer body invalidates only the changed turn.
        let d2_updated = AnswerDoc {
            markdown: "alpha\nbeta\ngamma\ndelta".into(),
            ..d2
        };
        save_answer(dir.path(), "s1", &d2_updated).unwrap();
        app.on_telemetry_at(
            &Envelope {
                ts_ms: 2000,
                event: Event::AnswerReady {
                    id: "2".into(),
                    gist: "g2".into(),
                    disagreement_count: 0,
                    top_topic: None,
                },
            },
            2001,
        );
        reset();
        wide.draw(|f| crate::ui::draw(f, &app)).unwrap();
        assert_eq!(
            stats(),
            (1, 1),
            "changing doc body should miss only that turn"
        );
    }
}
