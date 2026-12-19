//! Markdown pieces beyond bold and code: italic, links, attachment chips and
//! tables. Pure string helpers; `answering.rs` applies the styles.

use unicode_width::UnicodeWidthStr;

/// `*word*` or `_word_` at the start of `s`: `(inner, rest)`. `*` needs a
/// non-space right after the opener; `_` is only emphasis at a word edge (so
/// `snake_case` stays plain). `prev_alnum`: the char before `s` is a letter or digit.
pub fn italic_at(s: &str, prev_alnum: bool) -> Option<(&str, &str)> {
    let mut it = s.chars();
    let open = it.next()?;
    if open != '*' && open != '_' {
        return None;
    }
    if open == '_' && prev_alnum {
        return None;
    }
    let body = &s[1..];
    let first = body.chars().next()?;
    if first.is_whitespace() || first == open {
        return None;
    }
    let end = body.find(open)?;
    let inner = &body[..end];
    if inner.is_empty() || inner.ends_with(char::is_whitespace) {
        return None;
    }
    let rest = &body[end + 1..];
    if open == '_' && rest.chars().next().is_some_and(char::is_alphanumeric) {
        return None;
    }
    Some((inner, rest))
}

/// `[text](url)` at the start of `s`: `(text, url, rest)`.
pub fn link_at(s: &str) -> Option<(&str, &str, &str)> {
    let body = s.strip_prefix('[')?;
    let close = body.find("](")?;
    let text = &body[..close];
    let after = &body[close + 2..];
    let end = after.find(')')?;
    let url = &after[..end];
    if text.is_empty() || text.contains('[') || url.is_empty() || url.contains(char::is_whitespace)
    {
        return None;
    }
    Some((text, url, &after[end + 1..]))
}

/// `[Image #N]` or `[File: name]` at the start of `s`: `(token, rest)`.
pub fn chip_at(s: &str) -> Option<(&str, &str)> {
    let body = s.strip_prefix('[')?;
    let end = body.find(']')?;
    let inner = &body[..end];
    let is_image = inner
        .strip_prefix("Image #")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    let is_file = inner
        .strip_prefix("File: ")
        .is_some_and(|n| !n.trim().is_empty());
    (is_image || is_file).then(|| (&s[..end + 2], &body[end + 1..]))
}

/// True for a table line: starts with `|` and has another `|` after it.
pub fn is_table_line(t: &str) -> bool {
    t.starts_with('|') && t[1..].contains('|')
}

/// The cells of a table line, trimmed.
pub fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

/// The `|---|:--:|` separator row.
pub fn is_separator(line: &str) -> bool {
    let c = cells(line);
    !c.is_empty()
        && c.iter().all(|x| {
            let x = x.trim_matches(':');
            !x.is_empty() && x.chars().all(|ch| ch == '-')
        })
}

/// Column widths for `rows` of cell text so the table fits `max_w` (columns
/// are shrunk from the widest down, never below 3).
pub fn col_widths(rows: &[Vec<String>], max_w: usize) -> Vec<usize> {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut w: Vec<usize> = (0..n)
        .map(|i| {
            rows.iter()
                .filter_map(|r| r.get(i))
                .map(|c| c.width())
                .max()
                .unwrap_or(0)
                .max(1)
        })
        .collect();
    // Drop trailing columns that cannot fit even at one cell each.
    while w.len() > 1 && w.len() + 3 * (w.len() - 1) > max_w {
        w.pop();
    }
    let n = w.len();
    if n == 1 {
        w[0] = w[0].min(max_w.max(1));
    }
    let seps = 3 * n.saturating_sub(1);
    let budget = max_w.saturating_sub(seps).max(n);
    while w.iter().sum::<usize>() > budget {
        let Some((i, _)) = w.iter().enumerate().max_by_key(|(_, v)| **v) else {
            break;
        };
        if w[i] <= 1 {
            break;
        }
        w[i] -= 1;
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn italic_rules() {
        assert_eq!(italic_at("*hi* there", false), Some(("hi", " there")));
        assert_eq!(italic_at("_hi_.", false), Some(("hi", ".")));
        assert_eq!(italic_at("_hi_", true), None);
        assert_eq!(italic_at("* not", false), None);
        assert_eq!(italic_at("_snake_case", false), None);
        assert_eq!(italic_at("**bold**", false), None);
        assert_eq!(italic_at("*open", false), None);
    }

    #[test]
    fn links_and_chips() {
        assert_eq!(
            link_at("[docs](https://x.y/z) end"),
            Some(("docs", "https://x.y/z", " end"))
        );
        assert_eq!(link_at("[a](b c)"), None);
        assert_eq!(link_at("[a] (b)"), None);
        assert_eq!(chip_at("[Image #3] ok"), Some(("[Image #3]", " ok")));
        assert_eq!(chip_at("[File: a b.txt]"), Some(("[File: a b.txt]", "")));
        assert_eq!(chip_at("[Image #x]"), None);
        assert_eq!(chip_at("[other]"), None);
    }

    #[test]
    fn table_parsing() {
        assert!(is_table_line("| a | b |"));
        assert!(!is_table_line("a | b"));
        assert_eq!(cells("| a | b |"), ["a", "b"]);
        assert_eq!(cells("a|b"), ["a", "b"]);
        assert!(is_separator("|---|:--:|"));
        assert!(!is_separator("| a | b |"));
        let rows = vec![cells("| name | v |"), cells("| a long cell here | 1 |")];
        assert_eq!(col_widths(&rows, 80), vec![16, 1]);
        let w = col_widths(&rows, 12);
        assert!(w.iter().sum::<usize>() + 3 <= 12 && w.iter().all(|x| *x >= 1));
        let wide = vec![
            cells("| aaaa | bbbb | cccc |"),
            cells("| dddd | eeee | ffff |"),
        ];
        for max_w in 1..40 {
            let w = col_widths(&wide, max_w);
            let total = w.iter().sum::<usize>() + 3 * (w.len() - 1);
            assert!(total <= max_w, "max_w={max_w} widths={w:?}");
        }
    }
}
