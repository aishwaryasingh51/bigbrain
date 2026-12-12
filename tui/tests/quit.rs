use bigbrain_tui::app::{App, ChatCfg, ExitMode, Screen};
use bigbrain_tui::theme::ColorTier;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

fn app(animate: bool) -> App {
    App::new(Screen::Idle, 0.0, animate, false, ColorTier::TrueColor)
}

fn k(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn shift_q() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn shift_q_arms_and_second_press_in_window_tears_down() {
    let t0 = Instant::now();
    let mut a = app(true);
    a.on_key_when(shift_q(), 0, t0);
    assert!(a.quit_armed_at.is_some());
    assert!(!a.quit && a.exiting.is_none());
    a.on_key_when(shift_q(), 0, t0 + ms(1000));
    assert_eq!(a.exiting.map(|e| e.0), Some(ExitMode::Teardown));
    a.tick_exit(t0 + ms(1000 + 221));
    assert!(a.quit);
    assert_eq!(a.exit_mode.code(), 42);
}

#[test]
fn second_press_inside_300ms_is_bounce() {
    let t0 = Instant::now();
    let mut a = app(true);
    a.on_key_when(shift_q(), 0, t0);
    a.on_key_when(shift_q(), 0, t0 + ms(100));
    assert!(a.exiting.is_none() && a.quit_armed_at.is_some());
    a.on_key_when(shift_q(), 0, t0 + ms(300));
    assert!(a.exiting.is_some());
}

#[test]
fn window_expires_after_4s() {
    let t0 = Instant::now();
    let mut a = app(true);
    a.on_key_when(shift_q(), 0, t0);
    assert!(a.quit_confirm_progress(t0 + ms(2000)).unwrap() > 0.49);
    assert!(a.quit_confirm_progress(t0 + ms(4000)).is_none());
    a.tick_exit(t0 + ms(4001));
    assert!(a.quit_armed_at.is_none());
    // A late Shift+Q just re-arms.
    a.on_key_when(shift_q(), 0, t0 + ms(5000));
    assert!(a.exiting.is_none() && a.quit_armed_at.is_some());
}

#[test]
fn esc_or_other_key_disarms() {
    let t0 = Instant::now();
    for other in [KeyCode::Esc, KeyCode::Char('1'), KeyCode::Char(' ')] {
        let mut a = app(true);
        a.on_key_when(shift_q(), 0, t0);
        a.on_key_when(k(other), 0, t0 + ms(500));
        assert!(a.quit_armed_at.is_none());
        a.on_key_when(shift_q(), 0, t0 + ms(1000));
        assert!(a.exiting.is_none(), "needs re-arming");
    }
}

#[test]
fn plain_q_while_armed_detaches() {
    let t0 = Instant::now();
    let mut a = app(true);
    a.on_key_when(shift_q(), 0, t0);
    a.on_key_when(k(KeyCode::Char('q')), 0, t0 + ms(1000));
    assert_eq!(a.exiting.map(|e| e.0), Some(ExitMode::Detach));
    a.tick_exit(t0 + ms(1000 + 161));
    assert!(a.quit);
    assert_eq!(a.exit_mode.code(), 0);
}

#[test]
fn ctrl_c_is_instant_ctrl_q_fades() {
    let t0 = Instant::now();
    let mut a = app(true);
    a.on_key_when(
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        0,
        t0,
    );
    assert!(a.quit && a.exiting.is_none());
    let mut b = app(true);
    b.on_key_when(
        KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL),
        0,
        t0,
    );
    assert!(!b.quit);
    let (m, p) = b.exit_fade(t0 + ms(80)).unwrap();
    assert_eq!(m, ExitMode::Detach);
    assert!((p - 0.5).abs() < 0.01);
}

#[test]
fn static_mode_exits_instantly() {
    let t0 = Instant::now();
    let mut a = app(false);
    a.on_key_when(shift_q(), 0, t0);
    a.on_key_when(shift_q(), 0, t0 + ms(500));
    assert!(a.quit && a.exit_mode == ExitMode::Teardown);
}

#[test]
fn typed_q_in_focused_input_stays_text() {
    let t0 = Instant::now();
    let dir = std::env::temp_dir();
    let mut a = app(true).with_chat(ChatCfg {
        session: "s".into(),
        spool_dir: dir,
        relay: None,
    });
    for c in ['q', 'Q', 'Q'] {
        a.on_key_when(k(KeyCode::Char(c)), 0, t0 + ms(500));
    }
    assert_eq!(a.input(), "qQQ");
    assert!(a.quit_armed_at.is_none() && a.exiting.is_none() && !a.quit);
}

#[test]
fn esc_still_starts_the_approvals_chord_after_arming() {
    let t0 = Instant::now();
    let mut a = app(true);
    a.on_key_when(shift_q(), 0, t0);
    a.on_key_when(k(KeyCode::Esc), 0, t0 + ms(400));
    assert!(a.quit_armed_at.is_none() && !a.quit);
}
