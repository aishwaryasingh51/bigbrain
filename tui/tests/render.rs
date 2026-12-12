use bigbrain_tui::app::{App, Screen};
use bigbrain_tui::headless::render_to_string;
use bigbrain_tui::theme::ColorTier;

const SIZES: [(u16, u16); 5] = [(140, 40), (100, 30), (85, 24), (60, 20), (1, 1)];
const SCREENS: [Screen; 3] = [Screen::Idle, Screen::Thinking, Screen::Answering];

fn app(screen: Screen) -> App {
    App::new(screen, 1.0, false, false, ColorTier::TrueColor)
}

#[test]
fn no_panic_at_any_size() {
    for s in SCREENS {
        for (w, h) in SIZES {
            for ascii in [false, true] {
                for toggled in [false, true] {
                    let mut a = app(s);
                    a.ascii = ascii;
                    a.cortex_toggled = toggled;
                    a.expanded = toggled;
                    let _ = render_to_string(&a, w, h);
                }
            }
        }
    }
    // Extremes, including zero-sized.
    for (w, h) in [(0, 0), (0, 10), (10, 0), (300, 100), (5, 60)] {
        for s in SCREENS {
            let _ = render_to_string(&app(s), w, h);
        }
    }
}

#[test]
fn idle_strings() {
    for (w, h) in [(140, 40), (100, 30), (85, 24), (60, 20)] {
        let out = render_to_string(&app(Screen::Idle), w, h);
        assert!(out.contains("Ask Big Brain anything..."), "{w}x{h}\n{out}");
    }
    let out = render_to_string(&app(Screen::Idle), 140, 40);
    for s in [
        "Opus · ready",
        "Neon · ready",
        "opus-5.5 · 22% sess",
        "gemini-4 · 84% rem",
        "█▀▀▀▄",
        "^b focus cortex",
    ] {
        assert!(out.contains(s), "missing {s}\n{out}");
    }
    let mut ascii_app = app(Screen::Idle);
    ascii_app.ascii = true;
    let ascii_out = render_to_string(&ascii_app, 140, 40);
    assert!(
        ascii_out.contains("Big Brain"),
        "missing ascii Big Brain\n{ascii_out}"
    );
}

#[test]
fn thinking_strings() {
    let out = render_to_string(&app(Screen::Thinking), 140, 40);
    for s in [
        "Type to steer or interrupt...",
        "thinking",
        "hooks, not scraping",
        "cell shader",
        "sonnet-5.5",
        "flash-lite",
        "enter steer",
    ] {
        assert!(out.contains(s), "missing {s}\n{out}");
    }
}

#[test]
fn answering_strings_and_expand() {
    for (w, h) in [(140, 40), (100, 30)] {
        let out = render_to_string(&app(Screen::Answering), w, h);
        for s in [
            "you  Design the Big Brain TUI",
            "1 disagreement · Stack choice (Ratatui vs OpenTUI) · [Tab to expand]",
            "Follow up or press Tab to inspect where we split...",
            "Opus · synced",
        ] {
            assert!(out.contains(s), "{w}x{h} missing {s}\n{out}");
        }
    }
    let mut a = app(Screen::Answering);
    a.expanded = true;
    let out = render_to_string(&a, 140, 50);
    assert!(
        out.contains("Opus · arch") && out.contains("Neon · ToS & UI"),
        "{out}"
    );
}

#[test]
fn ultra_header() {
    let out = render_to_string(&app(Screen::Answering), 60, 20);
    assert!(out.contains("Opus") && out.contains("Neon"), "{out}");
}

/// Regression: on tall terminals the wings used to sit near the top while the
/// brain was anchored elsewhere. The wing text must fall inside the brain's
/// row span (taken from the shared `brain::layout`, applied to the stage found
/// in the rendered output) and the block must be roughly centred: the gap above
/// vs below may differ by at most 25% of the free space (plus 1 row rounding).
#[test]
fn wings_align_with_brain_and_block_is_centred() {
    use bigbrain_tui::brain::{BrainMode, layout};
    use ratatui::layout::Rect;

    for screen in [Screen::Idle, Screen::Thinking] {
        for (w, h) in [(200_u16, 120_u16), (140, 40)] {
            let a = app(screen);
            let out = render_to_string(&a, w, h);
            let rows: Vec<&str> = out.lines().collect();
            let find = |needle: &str| {
                rows.iter()
                    .position(|l| l.contains(needle))
                    .unwrap_or_else(|| panic!("missing {needle:?} {screen:?} {w}x{h}\n{out}"))
                    as u16
            };
            let idle = screen == Screen::Idle;
            let wing_row = find(if idle {
                "Opus · ready"
            } else {
                "Opus · reading"
            });
            let prompt_text = find(if idle {
                "Ask Big Brain anything"
            } else {
                "Type to steer"
            });
            let prompt_top = prompt_text - 1;

            // Free region the block is centred in, and the stage the brain gets.
            let (free_top, free_bottom, stage) = if idle {
                // Between the chrome row and the gap + footer rows.
                let word = rows
                    .iter()
                    .position(|l| l.contains("█▀▀▀▄") || l.trim() == "Big Brain")
                    .expect("wordmark row") as u16;
                (1, h - 2, Rect::new(0, word, w, prompt_top - 1 - word))
            } else {
                // Between the prompt strip and the prompt box.
                (4, prompt_top, Rect::new(0, 4, w, prompt_top - 4))
            };
            let l = layout(stage, &a.brain_state(BrainMode::Hero, idle));
            assert!(
                (l.brain.y..l.brain.bottom()).contains(&wing_row),
                "{screen:?} {w}x{h}: wing row {wing_row} outside brain {:?}",
                l.brain
            );
            assert_eq!(wing_row, l.wing_row, "{screen:?} {w}x{h}");

            // Centring. Idle: brain block + prompt box; thinking: brain block.
            let block_top = l.block.y;
            let block_bottom = if idle {
                prompt_top + 3
            } else {
                l.block.bottom()
            };
            let above = u32::from(block_top - free_top);
            let below = u32::from(free_bottom - block_bottom);
            let free = above + below;
            assert!(
                above.abs_diff(below) <= free / 4 + 1,
                "{screen:?} {w}x{h}: gaps above {above} / below {below}"
            );
        }
    }
}
