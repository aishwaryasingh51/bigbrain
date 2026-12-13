//! Picker render, parse and argument tests (no terminal needed).

use bigbrain_tui::picker::state::{Choice, Pair, PickerState, parse_pairs};
use bigbrain_tui::picker::view::{ConfirmHit, ViewOpts, confirm_hit, hit_test, render_to_string};
use bigbrain_tui::picker::{PickArgs, run};
use bigbrain_tui::theme::ColorTier;
use clap::Parser;
use ratatui::layout::Rect;

#[derive(Parser)]
struct W {
    #[command(flatten)]
    args: PickArgs,
}

fn pair(opus: &str, cwd: &str, state: &str, kind: &str, secs: Option<f64>) -> Pair {
    Pair {
        opus: opus.into(),
        neon: Some(format!("{opus}-neon")),
        kind: kind.into(),
        space: "work".into(),
        tab: "bb · api".into(),
        cwd: cwd.into(),
        state: state.into(),
        idle_secs: secs,
        ..Pair::default()
    }
}

fn opts(ascii: bool) -> ViewOpts {
    ViewOpts {
        tier: ColorTier::TrueColor,
        ascii,
        home: Some("/home/u".into()),
    }
}

fn two() -> PickerState {
    PickerState::new(
        vec![
            pair("t1", "/home/u/code/api", "working", "tui", None),
            pair("t2", "/srv/other", "idle", "panes", Some(7300.0)),
        ],
        "work",
        "/home/u/code/api",
    )
}

#[test]
fn two_pairs_readable_at_80x24() {
    let out = render_to_string(&two(), &opts(false), 80, 24);
    for s in [
        "pick a pair",
        "~/code/api",
        "/srv/other",
        "tui",
        "panes",
        "working",
        "idle 2h",
        "work / bb · api",
        "opus t1",
        "neon t2-neon",
        "[x]",
        "Start a new Big Brain",
        "Enter attach",
    ] {
        assert!(out.contains(s), "missing {s:?}\n{out}");
    }
    assert!(out.lines().all(|l| l.chars().count() <= 80), "{out}");
}

#[test]
fn broken_row_and_refresh_note() {
    let mut st = two();
    st.pairs.push(Pair {
        broken: true,
        neon: None,
        ..pair("t3", "/gone", "unknown", "panes", None)
    });
    st.refresh_failed = true;
    let out = render_to_string(&st, &opts(true), 80, 24);
    assert!(out.contains("broken"), "{out}");
    assert!(out.contains("neon gone"), "{out}");
    assert!(out.contains("refresh failed"), "{out}");
    assert!(out.contains("> "), "ascii marker\n{out}");
}

#[test]
fn only_new_row_after_last_pair() {
    let mut st = two();
    st.set_pairs(vec![]);
    let out = render_to_string(&st, &opts(false), 80, 24);
    assert!(out.contains("Start a new Big Brain"), "{out}");
    assert!(!out.contains("[x]"), "{out}");
    assert!(out.contains("▸ + Start"), "pre-selected\n{out}");
}

#[test]
fn confirm_names_folder_and_warns() {
    let mut st = two();
    st.request_close(0);
    let out = render_to_string(&st, &opts(false), 80, 24);
    assert!(out.contains("Close this Big Brain?"), "{out}");
    assert!(out.contains("~/code/api"), "{out}");
    assert!(out.contains("working right now"), "{out}");
    let mut st = two();
    st.request_close(1);
    let out = render_to_string(&st, &opts(false), 80, 24);
    assert!(out.contains("panes tab"), "{out}");
    assert!(!out.contains("working right now"), "{out}");
}

#[test]
fn too_small_shows_message_and_never_panics() {
    let out = render_to_string(&two(), &opts(false), 40, 8);
    assert!(out.contains("terminal too small"), "{out}");
    for (w, h) in [(0, 0), (1, 1), (60, 12), (200, 60), (59, 30)] {
        let _ = render_to_string(&two(), &opts(false), w, h);
        let mut st = two();
        st.request_close(0);
        let _ = render_to_string(&st, &opts(true), w, h);
    }
}

#[test]
fn hit_test_finds_rows_and_close_buttons() {
    let st = two();
    let area = Rect::new(0, 0, 80, 24);
    assert_eq!(hit_test(area, &st, 10, 2), Some((0, false)));
    assert_eq!(hit_test(area, &st, 10, 3), Some((0, false)));
    assert_eq!(hit_test(area, &st, 78, 5), Some((1, true)));
    assert_eq!(hit_test(area, &st, 10, 4), None, "gap line");
    assert_eq!(
        hit_test(area, &st, 78, 8),
        Some((2, false)),
        "new row has no button"
    );
    let mut confirming = two();
    confirming.request_close(0);
    assert_eq!(hit_test(area, &confirming, 10, 2), None);
}

#[test]
fn close_button_click_through_hit_test_opens_confirm_only() {
    let mut st = two();
    let (idx, close) = hit_test(Rect::new(0, 0, 80, 24), &st, 78, 5).unwrap();
    st.on_click(idx, close);
    assert_eq!(st.confirm.as_deref(), Some("t2"));
    assert_eq!(st.selected, 0);
    assert_eq!(st.choice, None);
}

#[test]
fn malformed_pairs_input_is_an_error() {
    assert!(parse_pairs("{").is_err());
    assert!(parse_pairs("").is_err());
}

#[test]
fn malformed_or_missing_pairs_file_writes_quit() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("pick.json");
    let args = |pairs: &str| PickArgs {
        pairs: dir.path().join(pairs),
        pick_out: out.clone(),
        space: "s".into(),
        cwd: "/c".into(),
        ascii: false,
    };
    std::fs::write(dir.path().join("bad.json"), "not json").unwrap();
    assert_eq!(
        run(&args("bad.json")),
        0,
        "malformed: a quit choice, exit 0"
    );
    let c: Choice = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(c, Choice::Quit);
    std::fs::remove_file(&out).unwrap();
    assert_eq!(run(&args("missing.json")), 2, "unreadable: exit 2");
    let c: Choice = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(c, Choice::Quit);
}

#[test]
fn pick_args_require_all_four() {
    let ok = W::try_parse_from([
        "pick",
        "--pairs",
        "p",
        "--pick-out",
        "o",
        "--space",
        "s",
        "--cwd",
        "/c",
    ])
    .unwrap();
    assert_eq!(ok.args.space, "s");
    assert!(!ok.args.ascii);
    for missing in ["--pairs", "--pick-out", "--space", "--cwd"] {
        let mut v = vec!["pick"];
        for (k, val) in [
            ("--pairs", "p"),
            ("--pick-out", "o"),
            ("--space", "s"),
            ("--cwd", "/c"),
        ] {
            if k != missing {
                v.push(k);
                v.push(val);
            }
        }
        assert!(W::try_parse_from(v).is_err(), "{missing} must be required");
    }
}

#[test]
fn close_zone_is_first_line_only() {
    let st = two();
    let area = Rect::new(0, 0, 80, 24);
    assert_eq!(hit_test(area, &st, 78, 2), Some((0, true)), "line 1");
    assert_eq!(hit_test(area, &st, 78, 3), Some((0, false)), "line 2 ids");
}

/// Find the screen position of `needle` in a rendered frame.
fn find(out: &str, needle: &str) -> (u16, u16) {
    for (y, l) in out.lines().enumerate() {
        if let Some(b) = l.find(needle) {
            return (l[..b].chars().count() as u16, y as u16);
        }
    }
    panic!("{needle} not found\n{out}");
}

#[test]
fn confirm_buttons_are_clickable() {
    let area = Rect::new(0, 0, 80, 24);
    for idx in [0, 1] {
        let mut st = two();
        st.request_close(idx);
        let out = render_to_string(&st, &opts(false), 80, 24);
        let (cx, cy) = find(&out, "[ Close (y) ]");
        let (nx, ny) = find(&out, "[ Cancel (n) ]");
        assert_eq!(cy, ny);
        assert_eq!(confirm_hit(area, &st, cx + 2, cy), Some(ConfirmHit::Close));
        assert_eq!(confirm_hit(area, &st, nx + 2, ny), Some(ConfirmHit::Cancel));
        assert_eq!(
            confirm_hit(area, &st, nx + 2, ny - 1),
            Some(ConfirmHit::None)
        );
    }
}

#[test]
fn confirm_click_outside_does_nothing_and_never_attaches() {
    let area = Rect::new(0, 0, 80, 24);
    let mut st = two();
    st.request_close(0);
    // On the first row (outside the dialog) and in the far corner.
    for (c, y) in [(10, 2), (0, 0), (79, 23)] {
        assert_eq!(confirm_hit(area, &st, c, y), Some(ConfirmHit::None));
        assert_eq!(hit_test(area, &st, c, y), None);
    }
    assert!(st.confirm.is_some() && st.choice.is_none());
    // Buttons drive the state.
    st.confirm_cancel();
    assert!(st.confirm.is_none() && st.choice.is_none());
    st.request_close(1);
    st.confirm_accept();
    assert_eq!(st.choice, Some(Choice::Close { opus: "t2".into() }));
}
