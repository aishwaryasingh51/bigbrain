//! Dev tool (not part of the shipped binary): plays a scripted, fully
//! synthetic Big Brain session through the real UI at wall-clock speed and
//! writes every frame's cell grid to a raw file. `tools/render-media/` turns
//! those grids into PNG / GIF / MP4.
//!
//!   cargo run --release --example render_frames -- <scene> <out.bin> [fps]
//!   scenes: hero | reel | safety | demo | ascii | static
//!
//! Frame format: u16 cols, u16 rows, then per cell fg rgb, bg rgb, bold,
//! symbol length, symbol bytes (all little endian / bytes).

use bigbrain_tui::app::{App, ChatCfg, Screen};
use bigbrain_tui::approval::{ApprovalResult, Classified, PromptShape};
use bigbrain_tui::brain::Pool;
use bigbrain_tui::peek::PeekResult;
use bigbrain_tui::telemetry::answer::{AnswerDoc, Disagreement, save_answer};
use bigbrain_tui::telemetry::reducer::Reducer;
use bigbrain_tui::telemetry::{Envelope, Event, Half, now_ms};
use bigbrain_tui::theme::ColorTier;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::{Color, Modifier};
use std::io::Write;
use std::time::{Duration, Instant};

const COLS: u16 = 140;
const ROWS: u16 = 40;

enum Act {
    Key(KeyEvent),
    Text(&'static str),
    Paste(&'static str),
    Ev(Event),
    Answer,
    Peek,
    Classify(&'static str, Option<&'static str>),
}

fn k(c: KeyCode) -> Act {
    Act::Key(KeyEvent::new(c, KeyModifiers::NONE))
}
fn ctrl(c: char) -> Act {
    Act::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

fn rgb(c: Color, d: (u8, u8, u8)) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => d,
    }
}

fn write_frame(out: &mut impl Write, buf: &ratatui::buffer::Buffer) {
    out.write_all(&COLS.to_le_bytes()).unwrap();
    out.write_all(&ROWS.to_le_bytes()).unwrap();
    for y in 0..ROWS {
        for x in 0..COLS {
            let c = &buf[(x, y)];
            let fg = rgb(c.fg, (200, 196, 205));
            let bg = rgb(c.bg, (11, 10, 16));
            let bold = u8::from(c.modifier.contains(Modifier::BOLD));
            let s = c.symbol().as_bytes();
            out.write_all(&[fg.0, fg.1, fg.2, bg.0, bg.1, bg.2, bold, s.len() as u8])
                .unwrap();
            out.write_all(s).unwrap();
        }
    }
}

fn long_md() -> String {
    "\
## Verdict\n\n\
Yes: the refresh path has a real race. Two requests that arrive with the same expiring token can both pass the expiry check, both mint a new session, and the loser silently overwrites the winner.\n\n\
## What we found\n\n\
- The session store is read, checked and written in three separate steps with no lock.\n\
- Token refresh is not idempotent, so a retried request rotates the secret twice.\n\
- The logout handler clears the cache after the response is sent, which leaves a short window where a revoked token still passes.\n\n\
## Fix\n\n\
1. Make refresh a single compare-and-swap on the session version.\n\
2. Return the already-rotated token to the loser instead of rotating again.\n\
3. Clear the cache before the logout response is written.\n\n\
## Tests to add\n\n\
- Fire 50 parallel refreshes with one token and assert exactly one rotation.\n\
- Replay a revoked token immediately after logout and assert a 401.\n\
- A property test over interleavings of refresh, logout and expiry.\n\
- Run the whole suite under the race detector in CI.\n\
- Add a load test that mixes refresh and logout.\n\n\
\
## Risk\n\n\
Low. The change is local to the session module and covered by the new tests. Roll back by reverting one commit.\n"
        .to_string()
}

fn answer_doc() -> AnswerDoc {
    AnswerDoc {
        id: "a1".into(),
        ts_ms: now_ms(),
        prompt: "Review our auth middleware for race conditions".into(),
        markdown: long_md(),
        disagreements: vec![Disagreement {
            topic: "Fix strategy".into(),
            opus_view: "Per-session mutex around refresh".into(),
            opus_reason: "Simple to reason about, easy to review".into(),
            neon_view: "Optimistic version check (compare-and-swap)".into(),
            neon_reason: "No lock held across I/O, scales across workers".into(),
        }],
    }
}

fn peek_lines() -> Vec<String> {
    [
        "> Review our auth middleware for race conditions",
        "",
        "* Reading src/auth/session.ts and the refresh handler",
        "  grep -rn \"refreshToken\" src/",
        "* Delegating three read-only scans to limbs",
        "  haiku      scan middleware for shared state",
        "  sonnet-5.6 trace the token refresh path",
        "* Partner (Neon) is checking the session store writes",
        "* Draft verdict: real race on refresh, fix with CAS",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn script(scene: &str) -> (Vec<(u64, Act)>, u64) {
    let e = |ev: Event| Act::Ev(ev);
    let limb = |id: &str, half, pool, model: &str, job: &str| {
        Act::Ev(Event::LimbStart {
            id: id.into(),
            half,
            pool,
            model: model.into(),
            job: job.into(),
        })
    };
    match scene {
        "hero" => (
            vec![
                (
                    500,
                    Act::Text("Review our auth middleware for race conditions"),
                ),
                (1800, k(KeyCode::Enter)),
                (1900, e(Event::Working { half: Half::Opus })),
                (
                    2000,
                    e(Event::HalfStatus {
                        half: Half::Opus,
                        line: "framing the review, splitting the work".into(),
                    }),
                ),
                (
                    2400,
                    e(Event::PartnerMsg {
                        from: Half::Opus,
                        to: Half::Neon,
                        gist: "you take the session store".into(),
                    }),
                ),
                (2700, e(Event::Working { half: Half::Neon })),
                (
                    2800,
                    limb(
                        "l1",
                        Half::Opus,
                        Pool::Claude,
                        "haiku",
                        "scan middleware for shared state",
                    ),
                ),
                (
                    3100,
                    limb(
                        "l2",
                        Half::Opus,
                        Pool::Claude,
                        "sonnet-5.6",
                        "trace the token refresh path",
                    ),
                ),
                (
                    3400,
                    limb(
                        "l3",
                        Half::Neon,
                        Pool::Gemini,
                        "flash-lite",
                        "grep session store writes",
                    ),
                ),
                (
                    4300,
                    e(Event::LimbEnd {
                        id: "l3".into(),
                        ok: true,
                    }),
                ),
                (
                    4600,
                    e(Event::LimbEnd {
                        id: "l1".into(),
                        ok: true,
                    }),
                ),
                (
                    4900,
                    e(Event::LimbEnd {
                        id: "l2".into(),
                        ok: true,
                    }),
                ),
                // Limbs linger 3 s after their end: answer only once they are gone.
                (8100, e(Event::Idle { half: Half::Neon })),
                (8150, Act::Answer),
                (8250, e(Event::Idle { half: Half::Opus })),
                (9800, k(KeyCode::PageDown)),
                (10100, k(KeyCode::PageDown)),
                (10400, k(KeyCode::PageDown)),
                (11100, k(KeyCode::Tab)),
                (12600, ctrl('p')),
                (12700, Act::Peek),
                (13700, k(KeyCode::Esc)),
            ],
            14000,
        ),
        "reel" => (
            vec![
                (
                    500,
                    Act::Text("Review our auth middleware for race conditions"),
                ),
                (2000, k(KeyCode::Enter)),
                (2100, e(Event::Working { half: Half::Opus })),
                (
                    2300,
                    e(Event::HalfStatus {
                        half: Half::Opus,
                        line: "framing the review, splitting the work".into(),
                    }),
                ),
                (
                    2800,
                    e(Event::PartnerMsg {
                        from: Half::Opus,
                        to: Half::Neon,
                        gist: "you take the session store".into(),
                    }),
                ),
                (3200, e(Event::Working { half: Half::Neon })),
                (
                    3500,
                    limb(
                        "l1",
                        Half::Opus,
                        Pool::Claude,
                        "haiku",
                        "scan middleware for shared state",
                    ),
                ),
                (
                    4000,
                    limb(
                        "l2",
                        Half::Opus,
                        Pool::Claude,
                        "sonnet-5.6",
                        "trace the token refresh path",
                    ),
                ),
                (
                    4500,
                    limb(
                        "l3",
                        Half::Neon,
                        Pool::Gemini,
                        "flash-lite",
                        "grep session store writes",
                    ),
                ),
                (
                    6000,
                    e(Event::LimbEnd {
                        id: "l3".into(),
                        ok: true,
                    }),
                ),
                (
                    6400,
                    e(Event::LimbEnd {
                        id: "l1".into(),
                        ok: true,
                    }),
                ),
                (
                    6800,
                    e(Event::LimbEnd {
                        id: "l2".into(),
                        ok: true,
                    }),
                ),
                // Limbs linger 3 s after their end: answer only once they are gone.
                (10000, e(Event::Idle { half: Half::Neon })),
                (10050, Act::Answer),
                (10150, e(Event::Idle { half: Half::Opus })),
                // Quick scroll to show the scrollbar.
                (12600, k(KeyCode::PageDown)),
                (12750, k(KeyCode::PageDown)),
                (12900, k(KeyCode::PageDown)),
                (13050, k(KeyCode::PageUp)),
                (13900, k(KeyCode::Tab)),
                (16000, ctrl('p')),
                (16100, Act::Peek),
                (17300, k(KeyCode::Esc)),
            ],
            17800,
        ),
        "safety" => (
            vec![
                (
                    300,
                    e(Event::ApprovalNeeded {
                        half: Half::Opus,
                        cmd: "git push origin main".into(),
                    }),
                ),
                (450, Act::Classify("git push origin main", Some("push"))),
                (1700, k(KeyCode::Esc)),
                (2400, k(KeyCode::Char('a'))),
                (3500, k(KeyCode::Char('a'))),
                (3900, e(Event::ApprovalCleared { half: Half::Opus })),
                (4200, k(KeyCode::Enter)),
                (
                    4400,
                    Act::Paste(
                        "Also check the logout handler\nand the cache invalidation order\nthen summarise the risk",
                    ),
                ),
                (5600, k(KeyCode::Esc)),
                (5900, k(KeyCode::Char('?'))),
            ],
            7500,
        ),
        "static" => (vec![], 100),
        _ => (vec![], 5000),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let scene = a.get(1).map_or("hero", String::as_str).to_string();
    let path = a.get(2).expect("out path").clone();
    let fps: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(24);
    let dir = std::env::temp_dir().join(format!("bb-render-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (screen, animate, ascii) = match scene.as_str() {
        "ascii" => (Screen::Thinking, true, true),
        "static" => (Screen::Thinking, false, false),
        "demo" => (Screen::Thinking, true, false),
        _ => (Screen::Idle, true, false),
    };
    let mut app = App::new(screen, 1.5, animate, ascii, ColorTier::TrueColor);
    if scene == "hero" || scene == "safety" || scene == "reel" {
        app = app.with_live(Reducer::new()).with_chat(ChatCfg {
            session: "demo".into(),
            spool_dir: dir.clone(),
            relay: Some("t1".into()),
        });
        app.auto_screen = true;
    }
    let (mut acts, dur) = script(&scene);
    acts.reverse();
    let mut term = Terminal::new(TestBackend::new(COLS, ROWS)).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    app.fx.boot(app.fx_enabled());
    let start = Instant::now();
    let mut last = start;
    let mut k_frame = 0u64;
    loop {
        let el = start.elapsed().as_millis() as u64;
        if el > dur {
            break;
        }
        while acts.last().is_some_and(|(t, _)| *t <= el) {
            let (_, act) = acts.pop().unwrap();
            let n = now_ms();
            match act {
                Act::Key(ke) => app.on_key_at(ke, n),
                Act::Text(s) => {
                    // Typed at human speed: push the rest back as timed keys.
                    let mut t = el;
                    for c in s.chars() {
                        acts.push((
                            t,
                            Act::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)),
                        ));
                        t += 22;
                    }
                    // Keep the list ordered: earliest last.
                    acts.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
                    acts.reverse();
                    acts.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
                    let first = acts.pop().unwrap();
                    if let Act::Key(ke) = first.1 {
                        app.on_key_at(ke, n);
                    }
                }
                Act::Paste(s) => app.on_paste(s),
                Act::Ev(event) => app.on_telemetry_at(&Envelope { ts_ms: n, event }, n),
                Act::Answer => {
                    save_answer(&dir, "demo", &answer_doc()).unwrap();
                    let ev = Event::AnswerReady {
                        id: "a1".into(),
                        gist: "real race on refresh".into(),
                        disagreement_count: 1,
                        top_topic: Some("Fix strategy".into()),
                    };
                    app.on_telemetry_at(
                        &Envelope {
                            ts_ms: n,
                            event: ev,
                        },
                        n,
                    );
                }
                Act::Peek => app.on_peek_result(
                    PeekResult::Screen {
                        half: Half::Opus,
                        terminal: Some("t1".into()),
                        lines: peek_lines(),
                        err: None,
                    },
                    n,
                ),
                Act::Classify(cmd, risk) => {
                    let jobs = app.take_approval_jobs();
                    if let Some(bigbrain_tui::approval::ApprovalJob::Classify { seq, .. }) = jobs
                        .iter()
                        .find(|j| matches!(j, bigbrain_tui::approval::ApprovalJob::Classify { .. }))
                    {
                        app.on_approval_result(
                            ApprovalResult::Classified {
                                seq: *seq,
                                terminal: Some("t1".into()),
                                outcome: Ok(Classified {
                                    shape: PromptShape::Standard {
                                        approve_keys: vec!["1".into()],
                                        deny_keys: vec!["esc".into()],
                                    },
                                    fingerprint: 5,
                                    preview: Some(cmd.into()),
                                    risk: risk.map(str::to_string),
                                    cmd_hash: Some(bigbrain_tui::approval::fnv1a(cmd)),
                                }),
                            },
                            n,
                        );
                    }
                }
            }
        }
        let _ = app.take_peek_jobs();
        let _ = app.take_outbox();
        if app.live.is_some() {
            app.sync_live(now_ms());
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32().min(0.25);
        last = now;
        // Static scenes hold t; animated ones follow the wall clock.
        if app.animating() {
            app.advance(dt);
        }
        let mut buf = ratatui::buffer::Buffer::default();
        term.draw(|f| {
            bigbrain_tui::ui::draw(f, &app);
            buf = f.buffer_mut().clone();
        })
        .unwrap();
        app.after_draw();
        write_frame(&mut out, &buf);
        k_frame += 1;
        let target = Duration::from_millis(k_frame * 1000 / fps);
        if let Some(w) = target.checked_sub(start.elapsed()) {
            std::thread::sleep(w);
        }
    }
    out.flush().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("{k_frame} frames");
}
