//! Headless rendering into a ratatui `TestBackend` (tests and `--dump`).

use crate::app::App;
use crate::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use unicode_width::UnicodeWidthStr;

/// Render one frame at `cols` x `rows` and return the plain-text buffer.
pub fn render_to_string(app: &App, cols: u16, rows: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(cols, rows)).expect("test backend is infallible");
    if term.draw(|f| ui::draw(f, app)).is_err() {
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
mod watch_tests {
    use super::*;
    use crate::app::Screen;
    use crate::telemetry::reducer::Reducer;
    use crate::telemetry::{Envelope, Event, Half};
    use crate::theme::ColorTier;

    const DEMO: [&str; 8] = [
        "Design the Big Brain",
        "3 limbs",
        "hooks, not scraping",
        "reading hook docs",
        "checking ToS",
        "Agreed Direction",
        "disagreement",
        "scan hook docs",
    ];

    fn app(screen: Screen, r: Reducer) -> App {
        let mut a = App::new(screen, 1.0, false, false, ColorTier::TrueColor);
        a.live = Some(r);
        a
    }

    #[test]
    fn empty_watch_has_no_demo_strings() {
        for s in [Screen::Idle, Screen::Thinking, Screen::Answering] {
            let out = render_to_string(&app(s, Reducer::new()), 140, 40);
            for d in DEMO {
                assert!(!out.contains(d), "{s:?} leaked demo text {d:?}");
            }
        }
        let t = render_to_string(&app(Screen::Thinking, Reducer::new()), 140, 40);
        assert!(t.contains("watching Big Brain") && t.contains("no limbs"));
        let a = render_to_string(&app(Screen::Answering, Reducer::new()), 140, 40);
        assert!(a.contains("No answer yet"));
    }

    #[test]
    fn watch_shows_real_prompt_and_limbs() {
        let mut r = Reducer::new();
        let e = |ts_ms, event| Envelope { ts_ms, event };
        r.apply(&e(
            1,
            Event::UserPrompt {
                gist: "fix the login bug".into(),
            },
        ));
        r.apply(&e(
            2,
            Event::LimbStart {
                id: "a".into(),
                half: Half::Opus,
                pool: crate::brain::Pool::Claude,
                model: "haiku".into(),
                job: "scan".into(),
            },
        ));
        let out = render_to_string(&app(Screen::Thinking, r), 140, 40);
        assert!(out.contains("fix the login bug"));
        assert!(out.contains("1 limb"));
        assert!(!out.contains("1 limbs"));
    }

    #[test]
    fn partner_spark_gist_is_visible_within_spark_ms() {
        use crate::telemetry::reducer::SPARK_MS;
        for (from, to, tag) in [
            (Half::Neon, Half::Opus, "Neon → Opus · spark test reply"),
            (Half::Opus, Half::Neon, "Opus → Neon · spark test reply"),
        ] {
            for frac in [0.1_f64, 0.5, 0.9] {
                let mut r = Reducer::new();
                r.apply(&Envelope {
                    ts_ms: 10_000,
                    event: Event::PartnerMsg {
                        from,
                        to,
                        gist: "spark test reply".into(),
                    },
                });
                r.tick(10_000 + (SPARK_MS as f64 * frac) as u64);
                let out = render_to_string(&app(Screen::Thinking, r), 140, 40);
                assert!(out.contains(tag), "missing {tag:?} at {frac}:\n{out}");
            }
        }
    }

    #[test]
    fn stand_in_and_idle_quota_show_in_the_wings() {
        let e = |ts_ms, event| Envelope { ts_ms, event };
        let mut r = Reducer::new();
        r.apply(&e(
            1,
            Event::Quota {
                pool: crate::brain::Pool::Gemini,
                remaining_pct: Some(84),
                stale: false,
                resets_at: None,
            },
        ));
        let out = render_to_string(&app(Screen::Idle, r.clone()), 140, 40);
        assert!(out.contains("gemini 84%"), "{out}");
        r.apply(&e(
            2,
            Event::StandIn {
                active: true,
                model: None,
            },
        ));
        let out = render_to_string(&app(Screen::Idle, r), 140, 40);
        assert!(out.contains("stand-in (Sonnet)"), "{out}");
    }
}

#[cfg(test)]
mod motion_render_tests {
    use super::*;
    use crate::app::Screen;
    use crate::theme::ColorTier;

    #[test]
    fn settled_thinking_keeps_the_spinner_off_and_text_in_place() {
        let a = App::new(Screen::Thinking, 1.0, false, false, ColorTier::TrueColor);
        let out = render_to_string(&a, 140, 40);
        assert!(out.contains("◐ thinking"));
        assert!(out.contains("Design the Big Brain"));
    }

    #[test]
    fn mid_transition_frames_render_at_every_size_and_tier() {
        let key = |c| {
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(c),
                crossterm::event::KeyModifiers::NONE,
            )
        };
        for tier in [
            ColorTier::TrueColor,
            ColorTier::Color256,
            ColorTier::Ansi16,
            ColorTier::NoColor,
        ] {
            for (w, h) in [(0, 0), (1, 1), (20, 6), (80, 22), (100, 30), (140, 40)] {
                let mut a = App::new(Screen::Idle, 1.0, true, tier != ColorTier::NoColor, tier);
                a.on_key_at(key('2'), crate::telemetry::now_ms());
                let _ = render_to_string(&a, w, h);
                a.on_key_at(key('3'), crate::telemetry::now_ms());
                let _ = render_to_string(&a, w, h);
                a.on_key_at(key('1'), crate::telemetry::now_ms());
                let _ = render_to_string(&a, w, h);
            }
        }
    }

    /// Renders every honest state at 140x40 and checks the text is on screen.
    /// Set `BB_HONEST_DUMP=<file>` to also save the plain-text renders.
    #[test]
    fn honest_states_render() {
        use crate::app::{App, Screen};
        use crate::telemetry::reducer::Reducer;
        use crate::telemetry::{Envelope, Event, Half};
        use crate::theme::ColorTier;
        let app = |screen, r: Reducer| {
            let mut a = App::new(screen, 1.0, false, false, ColorTier::TrueColor);
            a.live = Some(r);
            a
        };
        let e = |ts_ms, event| Envelope { ts_ms, event };
        let degraded = |half, reason: &str| Event::TelemetryDegraded {
            half,
            reason: reason.into(),
        };
        let quota = |pool, pct, stale, resets: Option<&str>| Event::Quota {
            pool,
            remaining_pct: pct,
            stale,
            resets_at: resets.map(str::to_string),
        };
        use crate::brain::Pool;
        let cases: Vec<(&str, Vec<Event>, Vec<&str>)> = vec![
            (
                "1 no pair",
                vec![
                    degraded(Half::Opus, "no pair"),
                    degraded(Half::Neon, "no pair"),
                ],
                vec!["No Big Brain pair running", "run bigbrain tui to start one"],
            ),
            (
                "2 Neon left",
                vec![Event::HalfLeft { half: Half::Neon }],
                vec!["Neon left", "Opus is still running", "Opus"],
            ),
            (
                "3 stand-in",
                vec![Event::StandIn {
                    active: true,
                    model: None,
                }],
                vec![
                    "Neon · stand-in (Sonnet)",
                    "Gemini quota out, back when it resets",
                ],
            ),
            (
                "4a quota out",
                vec![quota(
                    Pool::Claude,
                    Some(0),
                    false,
                    Some("1970-01-01T02:00:01Z"),
                )],
                vec!["out of quota · resets in"],
            ),
            (
                "4b quota stale",
                vec![quota(Pool::Gemini, None, true, None)],
                vec!["quota ?"],
            ),
            (
                "5a Neon needs sign-in",
                vec![Event::Blocked {
                    half: Half::Neon,
                    reason: "auth".into(),
                }],
                vec!["Neon needs sign-in", "^p peek to answer in her pane"],
            ),
            (
                "5b Neon trust folder",
                vec![Event::Blocked {
                    half: Half::Neon,
                    reason: "trust".into(),
                }],
                vec!["Neon asks to trust this folder"],
            ),
        ];
        let mut dump = String::new();
        for (name, events, expect) in cases {
            let mut r = Reducer::new();
            for ev in events {
                r.apply(&e(1_000, ev));
            }
            r.tick(1_000);
            let out = render_to_string(&app(Screen::Idle, r), 140, 40);
            for want in expect {
                assert!(out.contains(want), "{name}: missing {want:?}\n{out}");
            }
            dump.push_str(&format!("===== {name} =====\n{out}\n\n"));
        }
        if let Ok(path) = std::env::var("BB_HONEST_DUMP") {
            std::fs::write(path, dump).unwrap();
        }
    }
}
