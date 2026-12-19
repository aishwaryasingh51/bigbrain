//! The prompt footer the TUI appends to every message it sends to the relay
//! half, and the helper that strips it again so it never shows in the UI.
//!
//! Layout of a sent message: `<user text>\n\n<!-- bigbrain-tui:session=<s> -->\n<instruction>`.
//! Everything from [`SENTINEL_PREFIX`] onward is the footer.

/// Start of the footer marker (an HTML comment, so it is inert in markdown).
pub const SENTINEL_PREFIX: &str = "<!-- bigbrain-tui:session=";

/// Shell-quote `s` only when it needs it (single quotes, `'` escaped).
fn shell_quote(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+'));
    if plain {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// How the relay should invoke this binary: its absolute, canonical path
/// (shell-quoted), because the relay's pane may not have it on PATH. Falls
/// back to the bare name when the path is unknown or the running executable
/// is not the `bigbrain-tui` binary itself.
pub fn tui_command() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .filter(|p| p.file_stem().is_some_and(|n| n == "bigbrain-tui"))
        .and_then(|p| p.to_str().map(shell_quote))
        .unwrap_or_else(|| "bigbrain-tui".to_string())
}

/// Build the full message: the user's text plus the footer for `session`.
pub fn with_footer(text: &str, session: &str) -> String {
    with_footer_bin(text, session, &tui_command())
}

/// [`with_footer`] with an explicit (already quoted) command for the binary.
pub fn with_footer_bin(text: &str, session: &str, bin: &str) -> String {
    format!(
        "{}\n\n{SENTINEL_PREFIX}{session} -->\nBig Brain TUI: work this together as usual. \
When you both agree, the relay delivers the final answer with: {bin} answer {session} \
(markdown on stdin; disagreements in front matter, see {bin} answer --help). \
Either half may flag a live disagreement with: {bin} emit {session} \
'{{\"type\":\"disagree\",\"half\":\"opus|neon\",\"topic\":\"...\"}}'.\n",
        text.trim_end()
    )
}

/// Same message joined onto one line (no newlines), for terminals where a
/// pasted newline would submit early. The sentinel is still present.
pub fn with_footer_oneline(text: &str, session: &str) -> String {
    with_footer(text, session)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `s` with the footer (the sentinel and everything after it) removed and the
/// remainder right-trimmed. Text without a footer is returned unchanged.
pub fn strip_footer(s: &str) -> &str {
    match s.find(SENTINEL_PREFIX) {
        Some(i) => s[..i].trim_end(),
        None => s,
    }
}

/// Prompt text as typed: the footer removed and any `<pasted_content id="..">`
/// wrapper tags (opening and closing, closing with or without an id) dropped,
/// keeping the inner text.
pub fn clean_prompt(s: &str) -> String {
    split_hc(&clean_prompt_keep_hc(s)).1
}

/// Leading `<hc from="X">` and trailing `</hc>` taken off a cleaned prompt:
/// the sender (if any) and the body. Only wrappers at the very start or end
/// are removed; an `<hc from=` the user typed mid-message stays.
pub fn split_hc(s: &str) -> (Option<String>, String) {
    let t = s.trim();
    let mut from = None;
    let mut body = t;
    if let Some(rest) = t.strip_prefix("<hc from=")
        && let Some(end) = rest.find('>')
    {
        let id = rest[..end].trim().trim_matches(['"', '\'']);
        from = Some(id.to_string());
        body = rest[end + 1..].trim();
        body = body.strip_suffix("</hc>").unwrap_or(body).trim();
    }
    (from, body.to_string())
}

/// Harness-injected notes that appear as user-role text but were never typed.
const HARNESS_PREFIXES: [&str; 22] = [
    "[Image:",
    "[Image #",
    "<system-reminder",
    "<command-",
    "<local-command",
    "<task-notification",
    "<agent-message",
    "<teammate-message",
    "<user-prompt-submit-hook",
    "<session-start-hook",
    "<hook",
    "<bash-input",
    "<bash-stdout",
    "<bash-stderr",
    "<tool_result",
    "<function_results",
    "Caveat:",
    "[Request interrupted",
    "[SYSTEM NOTIFICATION",
    "[Subagent",
    "[Tool result",
    "[System",
];

/// True for text that is empty or a harness/system note, not a typed prompt.
pub fn is_harness_text(text: &str) -> bool {
    let t = text.trim_start();
    t.trim().is_empty() || HARNESS_PREFIXES.iter().any(|p| t.starts_with(p))
}

/// [`clean_prompt`] without the `<hc>` unwrap, for callers that need the sender.
pub fn clean_prompt_keep_hc(s: &str) -> String {
    let s = strip_footer(s);
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let name = tail.strip_prefix("</").or_else(|| tail.strip_prefix('<'));
        let is_tag = name.is_some_and(|n| n.starts_with("pasted_content"));
        match (is_tag, tail.find('>')) {
            (true, Some(end)) => rest = &tail[end + 1..],
            _ => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_uses_given_binary_path_and_quotes_it() {
        let m = with_footer_bin("q", "s1", &shell_quote("/opt/my tools/bin/bigbrain-tui"));
        assert!(m.contains("'/opt/my tools/bin/bigbrain-tui' answer s1"));
        assert!(m.contains("'/opt/my tools/bin/bigbrain-tui' emit s1"));
        assert_eq!(shell_quote("/a/b-tui"), "/a/b-tui");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(tui_command(), "bigbrain-tui"); // test exe has another name
    }

    #[test]
    fn strips_footer_and_keeps_text() {
        let m = with_footer("fix the bug\nplease", "s1");
        assert!(m.contains("bigbrain-tui answer s1"));
        assert_eq!(strip_footer(&m), "fix the bug\nplease");
        assert_eq!(strip_footer("plain"), "plain");
    }

    #[test]
    fn oneline_has_no_newlines_and_still_strips() {
        let m = with_footer_oneline("a\nb", "s1");
        assert!(!m.contains('\n'));
        assert_eq!(strip_footer(&m), "a b");
    }

    #[test]
    fn clean_prompt_unwraps_pasted_content_and_footer() {
        let raw = format!(
            "<pasted_content id=\"eafd\"> why is there 1 disagreement?</pasted_content id=\"eafd\">\n\n{}",
            with_footer("", "s1").trim_start()
        );
        assert_eq!(clean_prompt(&raw), "why is there 1 disagreement?");
        assert_eq!(
            clean_prompt("<pasted_content id=\"a\"> hi</pasted_content>"),
            "hi"
        );
        assert_eq!(clean_prompt("a < b"), "a < b");
    }

    #[test]
    fn clean_prompt_hides_hc_wrapper() {
        let raw = format!(
            "<pasted_content id=\"23f3\">\n<hc from=\"t7z\">and fix it\n\n{}\n</hc>\n</pasted_content id=\"23f3\">",
            with_footer("", "bb-t8y").trim_start()
        );
        assert_eq!(clean_prompt(&raw), "and fix it");
        assert_eq!(clean_prompt("<hc from=\"t7z\">hello</hc>"), "hello");
        assert_eq!(clean_prompt("  \n<hc from=\"t7z\">hello"), "hello");
        assert_eq!(
            clean_prompt("<pasted_content id=\"a\"><hc from=\"x\">hi</hc></pasted_content>"),
            "hi"
        );
        let mid = "use <hc from=\"x\"> to send";
        assert_eq!(clean_prompt(mid), mid);
        assert_eq!(
            split_hc(&clean_prompt_keep_hc("<hc from=\"t7z\">yo</hc>")),
            (Some("t7z".to_string()), "yo".to_string())
        );
    }
}
