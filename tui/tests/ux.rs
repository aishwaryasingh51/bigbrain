//! Input, scrolling, mouse and paste behaviour, driven by synthetic events
//! against real frames (the app learns what was drawn from the last frame).

use bigbrain_tui::app::{App, ChatCfg, Screen};
use bigbrain_tui::approval::{ApprovalResult, Classified, PromptShape};
use bigbrain_tui::headless::render_to_string;
use bigbrain_tui::input::MAX_CHARS;
use bigbrain_tui::telemetry::answer::{AnswerDoc, save_answer};
use bigbrain_tui::telemetry::reducer::Reducer;
use bigbrain_tui::telemetry::{Envelope, Event, Half};
use bigbrain_tui::theme::ColorTier;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::path::Path;

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}
fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}
fn alt(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::ALT)
}

fn chat_app(dir: &Path) -> App {
    App::new(Screen::Idle, 0.0, false, false, ColorTier::TrueColor)
        .with_live(Reducer::new())
        .with_chat(ChatCfg {
            session: "s1".into(),
            spool_dir: dir.to_path_buf(),
            relay: Some("t1".into()),
        })
}

fn type_str(a: &mut App, s: &str, t: u64) {
    for c in s.chars() {
        a.on_key_at(key(KeyCode::Char(c)), t);
    }
}

/// Draw a frame the way the event loop does.
fn draw(a: &mut App, w: u16, h: u16) -> String {
    let s = render_to_string(a, w, h);
    a.after_draw();
    s
}

fn long_md(n: usize) -> String {
    (1..=n)
        .map(|i| format!("Line {i:02} of the answer"))
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn deliver(a: &mut App, dir: &Path, id: &str, md: &str, ts: u64) {
    let doc = AnswerDoc {
        id: id.into(),
        ts_ms: ts,
        prompt: format!("question {id}"),
        markdown: md.into(),
        disagreements: vec![],
    };
    save_answer(dir, "s1", &doc).unwrap();
    a.on_telemetry_at(
        &Envelope {
            ts_ms: ts,
            event: Event::AnswerReady {
                id: id.into(),
                gist: "g".into(),
                disagreement_count: 0,
                top_topic: None,
            },
        },
        ts,
    );
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}
fn click(x: u16, y: u16) -> MouseEvent {
    mouse(MouseEventKind::Down(MouseButton::Left), x, y)
}

/// A chat app showing one long answer, drawn once.
fn long_answer_app(dir: &Path) -> App {
    let mut a = chat_app(dir);
    deliver(&mut a, dir, "a1", &long_md(40), 1000);
    draw(&mut a, 100, 30);
    a
}

#[test]
fn overscroll_never_runs_past_the_end_so_pgup_moves_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = long_answer_app(dir.path());
    a.on_key_at(key(KeyCode::Esc), 2000); // blur: PgUp/PgDn work either way
    let top = draw(&mut a, 100, 30);
    assert!(top.contains("Line 01"), "{top}");
    let max = a.ui_layout().max_scroll();
    assert!(max > 10, "answer must overflow");
    for i in 0..60 {
        a.on_key_at(key(KeyCode::PageDown), 2000 + i);
    }
    let bottom = draw(&mut a, 100, 30);
    assert!(bottom.contains("Line 40"), "{bottom}");
    assert_eq!(a.scroll(), max, "scroll is clamped, not left far beyond");
    // One PgUp must change what is on screen.
    a.on_key_at(key(KeyCode::PageUp), 9000);
    let up = draw(&mut a, 100, 30);
    assert!(a.scroll() < max);
    assert_ne!(up, bottom);
    assert!(!up.contains("Line 40") || up.contains("Line 39"));
}

#[test]
fn wheel_scrolls_three_rows_per_notch_and_clamps() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = long_answer_app(dir.path());
    a.on_mouse(mouse(MouseEventKind::ScrollDown, 10, 10), 3000);
    assert_eq!(a.scroll(), 3);
    a.on_mouse(mouse(MouseEventKind::ScrollDown, 10, 10), 3010);
    assert_eq!(a.scroll(), 6);
    a.on_mouse(mouse(MouseEventKind::ScrollUp, 10, 10), 3020);
    assert_eq!(a.scroll(), 3);
    for i in 0..100 {
        a.on_mouse(mouse(MouseEventKind::ScrollDown, 10, 10), 4000 + i);
    }
    assert_eq!(a.scroll(), a.ui_layout().max_scroll());
}

#[test]
fn home_and_end_jump_to_the_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = long_answer_app(dir.path());
    a.on_key_at(key(KeyCode::End), 2000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("Line 40"), "{s}");
    a.on_key_at(key(KeyCode::Home), 2100);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("Line 01") && a.scroll() == 0, "{s}");
}

#[test]
fn scrollbar_appears_only_when_the_answer_overflows() {
    let dir = tempfile::tempdir().unwrap();
    let a = long_answer_app(dir.path());
    let l = a.ui_layout();
    let s = render_to_string(&a, 100, 30);
    let col = l.card.right() - 1;
    let lines: Vec<&str> = s.lines().collect();
    let has_bar = (l.card.y..l.card.bottom())
        .any(|y| lines[usize::from(y)].chars().nth(usize::from(col)) == Some('█'));
    assert!(has_bar, "{s}");
    let dir2 = tempfile::tempdir().unwrap();
    let mut b = chat_app(dir2.path());
    deliver(&mut b, dir2.path(), "a1", "short", 1000);
    let s = render_to_string(&b, 100, 30);
    assert!(!s.contains('█'), "{s}");
}

#[test]
fn up_down_recall_sent_messages_and_restore_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    draw(&mut a, 100, 30);
    type_str(&mut a, "first", 1);
    a.on_key_at(key(KeyCode::Enter), 2);
    type_str(&mut a, "second", 3);
    a.on_key_at(key(KeyCode::Enter), 4);
    assert_eq!(a.input(), "");
    a.on_key_at(key(KeyCode::Up), 5);
    assert_eq!(a.input(), "second");
    a.on_key_at(key(KeyCode::Up), 6);
    assert_eq!(a.input(), "first");
    a.on_key_at(key(KeyCode::Down), 7);
    assert_eq!(a.input(), "second");
    a.on_key_at(key(KeyCode::Down), 8);
    assert_eq!(a.input(), "");
    type_str(&mut a, "draft", 9);
    a.on_key_at(key(KeyCode::Up), 10);
    assert_eq!(a.input(), "second");
    a.on_key_at(key(KeyCode::Down), 11);
    assert_eq!(a.input(), "draft");
}

#[test]
fn word_editing_keys() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    type_str(&mut a, "one two three", 1);
    a.on_key_at(alt(KeyCode::Left), 2);
    assert_eq!(a.cursor(), 8);
    a.on_key_at(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL), 3);
    assert_eq!(a.cursor(), 4);
    a.on_key_at(alt(KeyCode::Right), 4);
    assert_eq!(a.cursor(), 7);
    a.on_key_at(ctrl('w'), 5);
    assert_eq!(a.input(), "one  three");
    a.on_key_at(ctrl('k'), 6);
    assert_eq!(a.input(), "one ");
    type_str(&mut a, "x y", 7);
    a.on_key_at(alt(KeyCode::Backspace), 8);
    assert_eq!(a.input(), "one x ");
}

#[test]
fn paste_keeps_newlines_never_submits_and_reports_trimming() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    draw(&mut a, 100, 30);
    a.on_paste("line one\r\nline two\nline three\n");
    assert_eq!(a.input(), "line one\nline two\nline three\n");
    assert!(a.take_outbox().is_empty(), "paste must never send");
    assert!(a.input_note().is_none());
    a.on_paste(&"y".repeat(MAX_CHARS));
    assert_eq!(a.input().chars().count(), MAX_CHARS);
    assert!(a.input_note().is_some());
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("cut at the character limit"), "{s}");
    assert!(s.contains(&format!("{MAX_CHARS}/{MAX_CHARS}")), "{s}");
    // Blurred: a paste focuses the box (it can never reach a shortcut).
    a.on_key_at(key(KeyCode::Esc), 5000);
    assert!(!a.input_focused());
    a.on_paste("qqq");
    assert!(a.input_focused());
    // The warning outlives keystrokes.
    a.on_key_at(key(KeyCode::Left), 5001);
    assert!(a.input_note().is_some());
}

#[test]
fn typing_at_the_limit_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    a.on_paste(&"z".repeat(MAX_CHARS));
    a.on_key_at(key(KeyCode::Char('a')), 1);
    assert_eq!(a.input().chars().count(), MAX_CHARS);
    assert_eq!(a.input_note(), Some("limit reached"));
    a.on_key_at(key(KeyCode::Left), 2);
    assert_eq!(a.input_note(), None);
}

#[test]
fn box_grows_to_five_rows_then_scrolls_inside() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    let h0 = {
        draw(&mut a, 100, 40);
        a.ui_layout().chat.height
    };
    assert_eq!(h0, 3);
    a.on_paste("a\nb\nc");
    draw(&mut a, 100, 40);
    assert_eq!(a.ui_layout().chat.height, 5);
    a.on_paste("\nd\ne\nf\ng\nh");
    let s = draw(&mut a, 100, 40);
    let l = a.ui_layout();
    assert_eq!(l.chat.height, 7, "5 text rows + border");
    assert_eq!(l.input_text.height, 5);
    // Cursor is on the last line, which is visible; the first lines scrolled away.
    assert!(
        s.contains("> h") || s.contains("❯") && s.contains(" h"),
        "{s}"
    );
    assert!(!s.contains("  a\n"), "{s}");
}

#[test]
fn clicking_the_box_focuses_and_places_the_cursor_by_column() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    draw(&mut a, 100, 30);
    type_str(&mut a, "hello world", 1);
    a.on_key_at(key(KeyCode::Esc), 2);
    assert!(!a.input_focused());
    draw(&mut a, 100, 30);
    let t = a.ui_layout().input_text;
    a.on_mouse(click(t.x + 4, t.y), 3);
    assert!(a.input_focused());
    assert_eq!(a.cursor(), 4);
    // Click far right of the text lands at the end.
    a.on_mouse(click(t.right() - 1, t.y), 4);
    assert_eq!(a.cursor(), 11);
}

#[test]
fn clicking_elsewhere_keeps_the_box_focused_in_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    draw(&mut a, 100, 30);
    assert!(a.input_focused());
    a.on_mouse(click(1, 1), 1);
    assert!(a.input_focused(), "only Esc leaves the box");
    type_str(&mut a, "quick", 2);
    assert_eq!(a.input(), "quick");
    assert!(!a.quit);
}

#[test]
fn wide_chars_click_by_display_width() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    draw(&mut a, 100, 30);
    a.on_paste("日本語");
    draw(&mut a, 100, 30);
    let t = a.ui_layout().input_text;
    a.on_mouse(click(t.x + 2, t.y), 1);
    assert_eq!(a.cursor(), 1);
    a.on_mouse(click(t.x + 5, t.y), 2);
    assert_eq!(a.cursor(), 2);
}

#[test]
fn real_cursor_follows_the_text() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| bigbrain_tui::ui::draw(f, &a)).unwrap();
    type_str(&mut a, "abc", 1);
    term.draw(|f| bigbrain_tui::ui::draw(f, &a)).unwrap();
    let t = a.ui_layout().input_text;
    let pos = term.get_cursor_position().unwrap();
    assert_eq!((pos.x, pos.y), (t.x + 3, t.y));
    // Blurred: no cursor is placed for the box (it is hidden).
    a.on_key_at(key(KeyCode::Esc), 2);
    term.draw(|f| bigbrain_tui::ui::draw(f, &a)).unwrap();
}

#[test]
fn prompt_mark_and_you_label_have_one_cell_of_padding() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    deliver(&mut a, dir.path(), "a1", "an answer", 1000);
    let s = draw(&mut a, 100, 30);
    // The chat box: border, one space, then the mark.
    let box_line = s.lines().find(|l| l.contains("Follow up")).unwrap();
    assert!(box_line.contains("│ ❯ Follow up"), "box line: {box_line:?}");
    // The user bubble: border, one space, then "you".
    let you = s.lines().find(|l| l.contains("you  question a1")).unwrap();
    assert!(you.contains("│ you  question a1"), "bubble line: {you:?}");
}

#[test]
fn older_turns_are_reached_by_scrolling_up_past_the_top() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    deliver(&mut a, dir.path(), "a1", "first answer body", 1000);
    // A second turn, as the user would send it.
    type_str(&mut a, "second question", 1100);
    a.on_key_at(key(KeyCode::Enter), 1100);
    deliver(&mut a, dir.path(), "a2", "second answer body", 2000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("second answer body"), "{s}");
    a.on_key_at(key(KeyCode::Esc), 2100);
    a.on_key_at(key(KeyCode::PageUp), 3000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("first answer body"), "{s}");
    assert!(s.contains("turn 1 of 2"), "{s}");
    // And back: PgDn at the bottom of an older turn steps forward.
    a.on_key_at(key(KeyCode::PageDown), 4000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("second answer body"), "{s}");
}

#[test]
fn a_held_scroll_key_stops_at_the_edge_instead_of_flying_through_turns() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    for i in 0..4 {
        deliver(&mut a, dir.path(), &format!("a{i}"), "body", 1000 + i);
        type_str(&mut a, "next", 1100);
        a.on_key_at(key(KeyCode::Enter), 1100);
    }
    deliver(&mut a, dir.path(), "a9", "last", 2000);
    draw(&mut a, 100, 30);
    a.on_key_at(key(KeyCode::Esc), 2100);
    // Ten quick presses: one step at most.
    for i in 0..10 {
        a.on_key_at(key(KeyCode::PageUp), 5000 + i * 30);
    }
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("turn 4 of 5"), "{s}");
}

#[test]
fn a_new_answer_while_reading_an_earlier_turn_does_not_yank_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    deliver(&mut a, dir.path(), "a1", "first answer body", 1000);
    type_str(&mut a, "q2", 1100);
    a.on_key_at(key(KeyCode::Enter), 1100);
    deliver(&mut a, dir.path(), "a2", "second answer body", 2000);
    draw(&mut a, 100, 30);
    a.on_key_at(key(KeyCode::Esc), 2100);
    a.on_key_at(key(KeyCode::PageUp), 3000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("first answer body"));
    // A third answer arrives unprompted.
    deliver(&mut a, dir.path(), "a3", "third answer body", 4000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("first answer body"), "{s}");
    assert!(s.contains("new answer"), "{s}");
    assert!(s.contains("turn 1 of 3"), "{s}");
    // Going to the newest turn clears the hint and shows it.
    a.on_key_at(key(KeyCode::End), 4100);
    a.on_key_at(key(KeyCode::PageDown), 6000);
    a.on_key_at(key(KeyCode::PageDown), 8000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("third answer body"), "{s}");
    assert!(!s.contains("new answer"), "{s}");
}

#[test]
fn a_new_answer_follows_when_the_reader_is_at_the_latest_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = long_answer_app(dir.path());
    a.on_key_at(key(KeyCode::End), 2000);
    draw(&mut a, 100, 30);
    type_str(&mut a, "again", 2100);
    a.on_key_at(key(KeyCode::Enter), 2100);
    deliver(&mut a, dir.path(), "a2", "brand new answer", 3000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("brand new answer"), "{s}");
    assert!(
        !s.contains("new answer ·") && !s.contains("↓ new answer"),
        "{s}"
    );
}

#[test]
fn question_mark_opens_help_and_any_key_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    a.on_key_at(key(KeyCode::Esc), 1);
    a.on_key_at(key(KeyCode::Char('?')), 2);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("any key closes") && s.contains("Mouse"), "{s}");
    a.on_key_at(key(KeyCode::Char('q')), 3);
    assert!(!a.quit && a.exiting.is_none(), "closing help must not quit");
    let s = draw(&mut a, 100, 30);
    assert!(!s.contains("any key closes"));
    // Typing '?' in the box is just text.
    a.on_key_at(key(KeyCode::Char('i')), 4);
    a.on_key_at(key(KeyCode::Char('?')), 5);
    assert_eq!(a.input(), "?");
}

// -- approval bar clicks -----------------------------------------------------

fn approval_app(cmd: &str, risky: bool, standard: bool) -> App {
    with_approval(
        App::new(Screen::Idle, 1.0, false, false, ColorTier::TrueColor),
        cmd,
        risky,
        standard,
    )
}

/// `a` with one classified approval pending.
fn with_approval(mut a: App, cmd: &str, risky: bool, standard: bool) -> App {
    a.approvals.on_event(
        &Event::ApprovalNeeded {
            half: Half::Opus,
            cmd: cmd.into(),
        },
        1000,
    );
    let seq = a.approvals.head().unwrap().seq;
    let shape = if standard {
        PromptShape::Standard {
            approve_keys: vec!["1".into()],
            deny_keys: vec!["esc".into()],
        }
    } else {
        PromptShape::ambiguous("odd prompt")
    };
    a.approvals.on_result(
        ApprovalResult::Classified {
            seq,
            terminal: Some("t1".into()),
            outcome: Ok(Classified {
                shape,
                fingerprint: 9,
                preview: Some(cmd.into()),
                risk: risky.then(|| "push".to_string()),
                cmd_hash: standard.then(|| bigbrain_tui::approval::fnv1a(cmd)),
            }),
        },
        1010,
    );
    // Drop the pane-read job queued by the new approval; only answers matter here.
    let _ = a.take_approval_jobs();
    a
}

fn centre(r: ratatui::layout::Rect) -> (u16, u16) {
    (r.x + r.width / 2, r.y)
}

#[test]
fn approve_button_runs_the_same_gates_as_the_key() {
    let mut a = approval_app("cargo test", false, true);
    let s = draw(&mut a, 120, 36);
    assert!(
        s.contains("Approve") && s.contains("Deny") && s.contains("Peek"),
        "{s}"
    );
    let b = a.ui_layout().bar.expect("buttons recorded");
    // Too soon after the prompt appeared: the settle gate holds, like the key.
    let (x, y) = centre(b.approve);
    a.on_mouse(click(x, y), 1100);
    assert!(a.take_approval_jobs().is_empty());
    a.on_mouse(click(x, y), 1500);
    assert_eq!(a.take_approval_jobs().len(), 1);
}

#[test]
fn risky_approve_by_click_needs_a_second_click_inside_the_window() {
    let mut a = approval_app("git push origin main", true, true);
    draw(&mut a, 120, 36);
    let b = a.ui_layout().bar.unwrap();
    let (x, y) = centre(b.approve);
    a.on_mouse(click(x, y), 2000);
    assert!(a.take_approval_jobs().is_empty(), "first click only arms");
    // A bounce right after is ignored, like a held key.
    a.on_mouse(click(x, y), 2100);
    assert!(a.take_approval_jobs().is_empty());
    // Too late: the window expired, so it re-arms instead of sending.
    a.approvals.tick(2000 + 6000);
    a.on_mouse(click(x, y), 2000 + 6100);
    assert!(a.take_approval_jobs().is_empty());
    // A deliberate second click in time goes through.
    a.on_mouse(click(x, y), 2000 + 6100 + 600);
    assert_eq!(a.take_approval_jobs().len(), 1);
}

#[test]
fn peek_only_prompts_offer_only_peek_and_cannot_be_answered() {
    let mut a = approval_app("something odd", false, false);
    let s = draw(&mut a, 120, 36);
    assert!(s.contains("Peek"), "{s}");
    assert!(!s.contains("[ Approve ]") && !s.contains("[ Deny ]"), "{s}");
    let b = a.ui_layout().bar.unwrap();
    assert_eq!(b.approve.width, 0);
    assert_eq!(b.deny.width, 0);
    // Even a click where Approve would be does nothing.
    a.on_mouse(click(b.peek.x.saturating_sub(15), b.peek.y), 3000);
    assert!(a.take_approval_jobs().is_empty());
}

#[test]
fn a_click_on_a_stale_bar_is_refused() {
    let mut a = approval_app("cargo test", false, true);
    draw(&mut a, 120, 36);
    let b = a.ui_layout().bar.unwrap();
    // The prompt changes under the old frame before the click lands.
    a.approvals
        .on_event(&Event::ApprovalCleared { half: Half::Opus }, 1200);
    a.approvals.on_event(
        &Event::ApprovalNeeded {
            half: Half::Opus,
            cmd: "rm -rf build".into(),
        },
        1300,
    );
    let (x, y) = centre(b.approve);
    a.on_mouse(click(x, y), 5000);
    let _ = a.take_approval_jobs();
    a.on_mouse(click(x, y), 5100);
    assert!(
        a.take_approval_jobs()
            .iter()
            .all(|j| !format!("{j:?}").contains("Act"))
    );
}

// -- tiny and odd sizes --------------------------------------------------------

#[test]
fn never_panics_at_odd_sizes_with_text_overlays_and_approvals() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    deliver(&mut a, dir.path(), "a1", &long_md(30), 1000);
    a.on_paste("some\nmulti\nline\ntext 日本語");
    a.approvals.on_event(
        &Event::ApprovalNeeded {
            half: Half::Opus,
            cmd: "git push".into(),
        },
        1000,
    );
    for (w, h) in [
        (0, 0),
        (1, 1),
        (5, 3),
        (20, 5),
        (40, 8),
        (80, 24),
        (140, 50),
    ] {
        for screen in [Screen::Idle, Screen::Thinking, Screen::Answering] {
            a.screen = screen;
            let _ = draw(&mut a, w, h);
        }
    }
    a.on_key_at(key(KeyCode::Esc), 10);
    a.on_key_at(key(KeyCode::Esc), 11);
    a.on_key_at(key(KeyCode::Char('?')), 12);
    for (w, h) in [(0, 0), (3, 2), (20, 5), (80, 24)] {
        let _ = draw(&mut a, w, h);
    }
    for (x, y) in [(0, 0), (500, 500), (3, 3)] {
        a.on_mouse(click(x, y), 20);
        a.on_mouse(mouse(MouseEventKind::ScrollUp, x, y), 21);
        a.on_mouse(mouse(MouseEventKind::ScrollDown, x, y), 22);
    }
}

// -- review round 1 regressions ------------------------------------------------

fn act_jobs(a: &mut App) -> usize {
    a.take_approval_jobs()
        .iter()
        .filter(|j| format!("{j:?}").contains("Act"))
        .count()
}

#[test]
fn clicks_never_leave_the_bar_armed_for_plain_letters() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = with_approval(chat_app(dir.path()), "cargo test", false, true);
    draw(&mut a, 120, 36);
    let _ = a.take_approval_jobs();
    // Esc goes into the bar (documented route), then the user clicks around.
    a.on_key_at(key(KeyCode::Esc), 5000);
    assert!(a.approvals.bar_focused());
    let chat = a.ui_layout().chat;
    a.on_mouse(click(chat.x + 3, chat.y + 1), 5100);
    assert!(a.input_focused());
    a.on_mouse(click(1, 1), 5200);
    assert!(!a.approvals.bar_focused());
    // A plain `a` or `d` now only types into the box.
    a.on_key_at(key(KeyCode::Char('a')), 6000);
    a.on_key_at(key(KeyCode::Char('d')), 6100);
    assert_eq!(act_jobs(&mut a), 0);
    // The explicit route still works: Esc, then a.
    a.on_key_at(key(KeyCode::Esc), 7000);
    a.on_key_at(key(KeyCode::Char('a')), 7100);
    assert_eq!(act_jobs(&mut a), 1);
}

#[test]
fn wheel_and_pgup_on_the_thinking_screen_do_not_step_turns() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    deliver(&mut a, dir.path(), "a1", "first answer body", 1000);
    type_str(&mut a, "second", 1100);
    a.on_key_at(key(KeyCode::Enter), 1100);
    assert_eq!(a.screen, Screen::Thinking);
    draw(&mut a, 100, 30);
    a.on_mouse(mouse(MouseEventKind::ScrollUp, 10, 10), 5000);
    a.on_key_at(key(KeyCode::PageUp), 6000);
    a.on_key_at(key(KeyCode::Esc), 6100);
    a.on_key_at(key(KeyCode::PageUp), 7000);
    assert_eq!(a.viewed_position(), (2, 2));
    // The answer then lands normally: revealed, no "new" pill.
    deliver(&mut a, dir.path(), "a2", "second answer body", 8000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("second answer body"), "{s}");
    assert!(!s.contains("new answer"), "{s}");
}

#[test]
fn thinking_starting_leaves_an_earlier_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    deliver(&mut a, dir.path(), "a1", "first answer body", 1000);
    type_str(&mut a, "q2", 1100);
    a.on_key_at(key(KeyCode::Enter), 1100);
    deliver(&mut a, dir.path(), "a2", "second answer body", 2000);
    draw(&mut a, 100, 30);
    a.on_key_at(key(KeyCode::Esc), 2100);
    a.on_key_at(key(KeyCode::PageUp), 3000);
    assert_eq!(a.viewed_position(), (1, 2));
    // The halves start work on something new.
    for event in [
        Event::UserPrompt { gist: "new".into() },
        Event::Working { half: Half::Opus },
    ] {
        a.on_telemetry_at(&Envelope { ts_ms: 4000, event }, 4000);
    }
    a.sync_live(4000);
    assert_eq!(a.screen, Screen::Thinking);
    assert_eq!(a.viewed_position(), (2, 2));
}

#[test]
fn a_new_turn_while_scrolled_up_in_the_newest_keeps_the_reader_where_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = long_answer_app(dir.path());
    // Top of a long answer: scrolled up as far as it goes.
    assert_eq!(a.scroll(), 0);
    assert!(a.ui_layout().max_scroll() > 0);
    deliver(&mut a, dir.path(), "a2", "a different answer", 3000);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("Line 01"), "{s}");
    assert!(s.contains("new answer"), "{s}");
    assert_eq!(a.viewed_position(), (1, 2));
}

#[test]
fn the_last_line_is_reachable_under_a_grown_box_and_the_approval_bar() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = with_approval(chat_app(dir.path()), "cargo test", false, true);
    deliver(&mut a, dir.path(), "a1", &long_md(40), 1000);
    a.on_paste("a\nb\nc\nd\ne");
    draw(&mut a, 100, 30);
    assert!(a.ui_layout().chat.height >= 7, "box grew to 5 rows");
    assert!(a.ui_layout().bar.is_some(), "approval bar is showing");
    a.on_key_at(key(KeyCode::Esc), 2000);
    a.on_key_at(key(KeyCode::End), 2100);
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("Line 40"), "{s}");
    let s = draw(&mut a, 100, 30);
    assert!(s.contains("Line 40"), "{s}");
}

#[test]
fn editing_a_recalled_message_keeps_the_draft_safe() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    type_str(&mut a, "sent", 1);
    a.on_key_at(key(KeyCode::Enter), 2);
    type_str(&mut a, "my draft", 3);
    a.on_key_at(key(KeyCode::Up), 4);
    assert_eq!(a.input(), "sent");
    a.on_key_at(key(KeyCode::Char('!')), 5);
    a.on_key_at(key(KeyCode::Up), 6);
    a.on_key_at(key(KeyCode::Down), 7);
    assert_eq!(a.input(), "my draft");
}

#[test]
fn help_card_pads_its_content_and_truncates_nothing_at_140x40() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat_app(dir.path());
    a.on_key_at(key(KeyCode::Esc), 1);
    a.on_key_at(key(KeyCode::Char('?')), 2);
    let s = draw(&mut a, 140, 40);
    let rows: Vec<&str> = s
        .lines()
        .skip_while(|l| !l.contains("any key closes"))
        .skip(1)
        .take_while(|l| !l.contains('╰'))
        .collect();
    assert!(rows.len() >= 15, "{s}");
    assert!(!rows.iter().any(|l| l.contains('…')), "truncated: {s}");
    for head in ["Chat box", "Not typing", "Mouse"] {
        let l = rows.iter().find(|l| l.contains(head)).expect(head);
        assert!(
            l.contains(&format!("│  {head}")),
            "2 cells of left padding: {l}"
        );
    }
    assert!(s.contains("approve/deny/peek"), "{s}");
    // Narrow terminals still draw (and may truncate) without panicking.
    for (w, h) in [(0, 0), (12, 4), (30, 10), (60, 20)] {
        draw(&mut a, w, h);
    }
}
