//! Focus, shortcut, quit and queue behaviour of the chat box (UX review fixes).

use super::*;
use crate::telemetry::answer::{AnswerDoc, Disagreement};

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn chat(dir: &std::path::Path) -> App {
    App::new(Screen::Idle, 0.0, true, false, ColorTier::TrueColor)
        .with_live(Reducer::new())
        .with_chat(ChatCfg {
            session: "s1".into(),
            spool_dir: dir.to_path_buf(),
            relay: Some("t1".into()),
        })
}

fn typ(a: &mut App, s: &str) {
    for c in s.chars() {
        a.on_key_at(key(KeyCode::Char(c)), 0);
    }
}

fn idle_both(a: &mut App, ms: u64) {
    for half in [Half::Opus, Half::Neon] {
        a.on_telemetry_at(
            &Envelope {
                ts_ms: ms,
                event: Event::Idle { half },
            },
            ms,
        );
    }
}

/// A chat whose pair is working on "go", with one queued follow-up.
fn working_with_queue(dir: &std::path::Path) -> App {
    let mut a = chat(dir);
    typ(&mut a, "go");
    a.on_key_at(key(KeyCode::Enter), 1);
    a.take_outbox();
    typ(&mut a, "later");
    a.on_key_at(key(KeyCode::Enter), 2);
    assert_eq!(a.queued().len(), 1);
    a
}

#[test]
fn a_click_elsewhere_keeps_the_box_focused_in_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    a.on_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 5,
            modifiers: KeyModifiers::NONE,
        },
        0,
    );
    assert!(a.input_focused());
    typ(&mut a, "quick question");
    assert!(!a.quit && a.exiting.is_none());
    assert_eq!(a.input(), "quick question");
}

#[test]
fn typing_after_esc_with_a_draft_refocuses_and_never_acts_as_a_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "draft ");
    a.on_key_at(key(KeyCode::Esc), 1);
    assert!(!a.input_focused());
    // `c`, `q`, `x`, `?`, `1`, space: all text.
    typ(&mut a, "cqx?1 ");
    assert!(a.input_focused());
    assert_eq!(a.input(), "draft cqx?1 ");
    assert!(!a.quit && !a.help_open() && a.auto_screen);
}

#[test]
fn shortcuts_need_a_deliberate_esc_on_an_empty_box() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = working_with_queue(dir.path());
    // Esc only arms the stop while working; finish the work first.
    a.cx.paused = true;
    idle_both(&mut a, 3);
    a.on_key_at(key(KeyCode::Esc), 4);
    assert!(!a.input_focused());
    a.on_key_at(key(KeyCode::Char('?')), 5);
    assert!(a.help_open());
    a.on_key_at(key(KeyCode::Char(' ')), 6);
    a.on_key_at(key(KeyCode::Char('x')), 7);
    assert!(a.queued().is_empty(), "x unqueues after a deliberate Esc");
    // Any other letter types instead of acting.
    a.on_key_at(key(KeyCode::Esc), 8);
    a.on_key_at(key(KeyCode::Char('h')), 9);
    assert!(a.input_focused());
    assert_eq!(a.input(), "h");
}

#[test]
fn q_and_digits_never_act_in_a_live_chat_or_watch_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    a.on_key_at(key(KeyCode::Esc), 0);
    for c in ['1', '2', '3', 'q'] {
        a.on_key_at(key(KeyCode::Esc), 0);
        a.on_key_at(key(KeyCode::Char(c)), 0);
    }
    assert!(
        a.auto_screen,
        "demo screen keys must not pin the live screen"
    );
    assert!(!a.quit && a.exiting.is_none());
    assert_eq!(a.input(), "123q");
    // Watch-only (live, no chat): digits do nothing.
    let mut w =
        App::new(Screen::Idle, 0.0, true, false, ColorTier::TrueColor).with_live(Reducer::new());
    w.on_key_at(key(KeyCode::Char('3')), 0);
    assert!(w.auto_screen && w.screen == Screen::Idle);
    // Demo: digits still switch screens.
    let mut d = App::new(Screen::Idle, 0.0, true, false, ColorTier::TrueColor);
    d.on_key_at(key(KeyCode::Char('3')), 0);
    assert_eq!(d.screen, Screen::Answering);
}

#[test]
fn esc_esc_stops_but_keeps_the_box_focused() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "go");
    a.on_key_at(key(KeyCode::Enter), 1);
    a.take_outbox();
    typ(&mut a, "half-typed");
    let t0 = Instant::now();
    a.on_key_when(key(KeyCode::Esc), 2, t0);
    assert!(a.input_focused());
    a.on_key_when(key(KeyCode::Esc), 3, t0 + Duration::from_millis(300));
    assert_eq!(a.take_interrupts(), 1);
    assert!(a.input_focused());
    typ(&mut a, "!");
    assert_eq!(a.input(), "half-typed!");
}

#[test]
fn an_esc_that_closes_a_menu_does_not_count_toward_stop() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "go");
    a.on_key_at(key(KeyCode::Enter), 1);
    a.take_outbox();
    typ(&mut a, "/");
    assert!(a.popup().is_some());
    let t0 = Instant::now();
    a.on_key_when(key(KeyCode::Esc), 2, t0);
    assert!(a.popup().is_none());
    a.on_key_when(key(KeyCode::Esc), 3, t0 + Duration::from_millis(200));
    assert_eq!(
        a.take_interrupts(),
        0,
        "closing a menu never stops the pair"
    );
}

#[test]
fn stop_pauses_the_queue_until_enter_resumes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = working_with_queue(dir.path());
    a.interrupt(5);
    assert!(a.queue_paused());
    a.sync_live(6);
    assert!(a.take_outbox().is_empty(), "stopped means stopped");
    assert_eq!(a.queued().len(), 1);
    // Enter on the empty box resumes and delivers the oldest queued message.
    a.on_key_at(key(KeyCode::Enter), 7);
    let out = a.take_outbox();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].text, "later");
    assert!(!a.queue_paused());
}

#[test]
fn sending_a_new_message_after_stop_lets_the_queue_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = working_with_queue(dir.path());
    a.interrupt(5);
    typ(&mut a, "fresh");
    a.on_key_at(key(KeyCode::Enter), 6);
    assert_eq!(a.take_outbox()[0].text, "fresh");
    assert!(!a.queue_paused());
}

#[test]
fn ctrl_c_clears_a_draft_then_needs_two_presses_to_quit() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "precious text");
    let t0 = Instant::now();
    a.on_key_when(ctrl('c'), 1, t0);
    assert!(!a.quit && a.input().is_empty());
    // The draft is not lost: Up recalls it.
    a.on_key_at(key(KeyCode::Up), 2);
    assert_eq!(a.input(), "precious text");
    a.on_key_when(ctrl('c'), 3, t0);
    assert!(a.input().is_empty() && !a.quit);
    a.on_key_when(ctrl('c'), 4, t0);
    assert!(!a.quit && a.notice_at(4) == Some("^c again to quit"));
    // A slow second press only re-arms.
    a.on_key_when(ctrl('c'), 5, t0 + Duration::from_secs(10));
    assert!(!a.quit);
    a.on_key_when(ctrl('c'), 6, t0 + Duration::from_secs(11));
    assert!(a.quit);
}

#[test]
fn ctrl_c_while_working_stops_instead_of_quitting() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "go");
    a.on_key_at(key(KeyCode::Enter), 1);
    a.take_outbox();
    a.on_key_at(ctrl('c'), 2);
    assert_eq!(a.take_interrupts(), 1);
    assert!(!a.quit);
}

#[test]
fn ctrl_q_with_a_draft_asks_first_and_any_key_cancels() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "unsent");
    a.on_key_at(ctrl('q'), 1);
    assert!(!a.quit && a.exiting.is_none());
    typ(&mut a, "x");
    a.on_key_at(ctrl('q'), 2);
    assert!(!a.quit && a.exiting.is_none(), "another key cancelled it");
    a.on_key_at(ctrl('q'), 3);
    assert!(a.quit || a.exiting.is_some());
    // An empty box quits at once.
    let mut b = chat(dir.path());
    b.on_key_at(ctrl('q'), 1);
    assert!(b.quit || b.exiting.is_some());
}

#[test]
fn backslash_enter_and_shift_enter_make_a_newline() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "one\\");
    a.on_key_at(key(KeyCode::Enter), 1);
    typ(&mut a, "two");
    assert_eq!(a.input(), "one\ntwo");
    assert!(a.take_outbox().is_empty());
    a.on_key_at(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT), 2);
    assert_eq!(a.input(), "one\ntwo\n");
}

#[test]
fn ctrl_s_steers_now_while_working() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "go");
    a.on_key_at(key(KeyCode::Enter), 1);
    a.take_outbox();
    typ(&mut a, "use rust");
    a.on_key_at(ctrl('s'), 2);
    let out = a.take_outbox();
    assert!(out[0].steer && out[0].text == "use rust");
}

#[test]
fn a_paste_into_a_blurred_box_focuses_and_inserts() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    a.on_key_at(key(KeyCode::Esc), 0);
    a.on_paste("some log line\nsecond line");
    assert!(a.input_focused());
    assert_eq!(a.input(), "some log line\nsecond line");
}

fn answering_with(dir: &std::path::Path, disagreements: usize) -> App {
    let mut a = chat(dir);
    typ(&mut a, "hi");
    a.on_key_at(key(KeyCode::Enter), 1);
    a.take_outbox();
    let doc = AnswerDoc {
        id: "a1".into(),
        ts_ms: 2,
        prompt: "hi".into(),
        markdown: "answer".into(),
        disagreements: vec![Disagreement::default(); disagreements],
    };
    crate::telemetry::answer::save_answer(dir, "s1", &doc).unwrap();
    a.on_telemetry_at(
        &Envelope {
            ts_ms: 2,
            event: Event::AnswerReady {
                id: "a1".into(),
                gist: "g".into(),
                disagreement_count: disagreements as u32,
                top_topic: None,
            },
        },
        2,
    );
    idle_both(&mut a, 3);
    a.sync_live(4);
    a
}

#[test]
fn tab_picks_a_menu_row_on_the_answering_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = answering_with(dir.path(), 2);
    assert_eq!(a.screen, Screen::Answering);
    typ(&mut a, "/he");
    assert!(a.popup().is_some());
    a.on_key_at(key(KeyCode::Tab), 5);
    assert!(a.input().starts_with("/help"), "{:?}", a.input());
    assert!(!a.expanded());
    // With no menu open, Tab toggles the split.
    a.input.clear();
    a.on_key_at(key(KeyCode::Tab), 6);
    assert!(a.expanded());
}

#[test]
fn tab_does_nothing_when_there_is_nothing_to_split() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = answering_with(dir.path(), 0);
    assert_eq!(a.screen, Screen::Answering);
    a.on_key_at(key(KeyCode::Tab), 5);
    assert!(!a.expanded());
}

#[test]
fn a_failed_send_restores_the_text_and_drops_the_ghost_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "important message");
    a.on_key_at(key(KeyCode::Enter), 1);
    let out = a.take_outbox();
    assert_eq!(a.turns().len(), 1);
    assert!(a.input().is_empty());
    a.on_send_done(out[0].id, Err("send failed: boom".into()), 5);
    assert_eq!(a.input(), "important message");
    assert!(a.turns().is_empty(), "no ghost turn");
    assert!(a.send_error().unwrap().contains("boom"));
    assert!(!a.brains_working());
    // Enter retries.
    a.on_key_at(key(KeyCode::Enter), 6);
    assert_eq!(a.take_outbox()[0].text, "important message");
}

#[test]
fn a_failed_send_with_a_new_draft_keeps_the_draft_and_says_how_to_recall() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "first");
    a.on_key_at(key(KeyCode::Enter), 1);
    let out = a.take_outbox();
    typ(&mut a, "next thought");
    a.on_send_done(out[0].id, Err("send timed out".into()), 5);
    assert_eq!(a.input(), "next thought");
    assert!(a.send_error().unwrap().contains("Up recalls"));
}

#[test]
fn a_failed_queued_send_goes_back_to_the_front_of_a_paused_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = working_with_queue(dir.path());
    idle_both(&mut a, 5);
    let out = a.take_outbox();
    assert_eq!(out[0].text, "later");
    assert!(a.queued().is_empty());
    a.on_send_done(out[0].id, Err("no relay".into()), 6);
    assert_eq!(a.queued(), ["later".to_string()]);
    assert!(a.queue_paused());
    assert_eq!(a.turns().len(), 1, "only the first message's turn remains");
}

#[test]
fn a_successful_send_leaves_everything_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    typ(&mut a, "ok");
    a.on_key_at(key(KeyCode::Enter), 1);
    let out = a.take_outbox();
    a.on_send_done(out[0].id, Ok(()), 2);
    assert_eq!(a.turns().len(), 1);
    assert!(a.send_error().is_none());
}

#[test]
fn a_big_paste_keeps_up_to_the_limit_and_the_warning_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = chat(dir.path());
    let big = "x".repeat(INPUT_MAX_CHARS + 500);
    a.on_paste(&big);
    assert_eq!(a.input().chars().count(), INPUT_MAX_CHARS);
    assert!(a.input_note().is_some_and(|n| n.contains("cut")));
    // The next key does not erase the warning.
    a.on_key_at(key(KeyCode::Left), 1);
    assert!(a.input_note().is_some());
    // Emptying the box clears it.
    a.on_key_at(ctrl('u'), 2);
    assert!(a.input_note().is_none());
}
