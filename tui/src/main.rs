use bigbrain_tui::app::{self, App, ChatCfg, ExitMode, Screen, next_deadline};
use bigbrain_tui::approval::{self, Hc, RealHc};
use bigbrain_tui::chat;
use bigbrain_tui::fx::redraw_due;
use bigbrain_tui::headless::render_to_string;
use bigbrain_tui::peek::{self, PeekJob, PeekResult, RealPeekBackend};
use bigbrain_tui::sound::{self, Cue, Sound};
use bigbrain_tui::telemetry::reducer::Reducer;
use bigbrain_tui::telemetry::{
    self, DebugTap, Envelope, Event as BusEvent, SpoolReader, SpoolWriter,
};
use bigbrain_tui::telemetry::{agy, claude, herdr};
use bigbrain_tui::theme::ColorTier;
use bigbrain_tui::ui;
use clap::{Parser, Subcommand, ValueEnum};
use crossterm::event::{self, Event};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{BufWriter, Stdout};
use std::sync::Arc;

type Term = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

/// True for the sound worker thread (see `sound::THREAD_NAME`).
fn is_sound_thread(name: Option<&str>) -> bool {
    name == Some(sound::THREAD_NAME)
}

/// Give the terminal back: mouse reporting and bracketed paste off, cursor shown,
/// then raw mode and the alternate screen as `ratatui::restore()` does. Safe to
/// call more than once, or when a mode was never switched on.
/// Set when the kitty keyboard flags were pushed, so restore pops exactly once.
static KEYS_ENHANCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn restore_terminal() {
    if KEYS_ENHANCED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        let _ = crossterm::execute!(io::stdout(), crossterm::event::PopKeyboardEnhancementFlags);
    }
    let _ = crossterm::execute!(
        io::stdout(),
        crossterm::event::DisableMouseCapture,
        crossterm::event::DisableBracketedPaste,
        crossterm::terminal::EndSynchronizedUpdate,
        crossterm::cursor::Show
    );
    ratatui::restore();
}

/// Draw one frame wrapped in synchronized-update markers (DEC 2026) so the
/// terminal presents it atomically. End is always queued and flushed, even if
/// the draw fails, so a Begin is never left open.
fn draw_synced<W: io::Write>(
    term: &mut Terminal<CrosstermBackend<W>>,
    f: impl FnOnce(&mut ratatui::Frame),
) -> io::Result<()> {
    use crossterm::terminal::EndSynchronizedUpdate;
    use crossterm::{QueueableCommand, terminal::BeginSynchronizedUpdate};
    term.backend_mut().queue(BeginSynchronizedUpdate)?;
    let drawn = term.draw(f).map(|_| ());
    let end = term
        .backend_mut()
        .queue(EndSynchronizedUpdate)
        .map(|_| ())
        .and_then(|_| io::Write::flush(term.backend_mut()));
    drawn.and(end)
}

/// Only wheel turns and left clicks do anything; everything else (motion,
/// drags, releases, other buttons) must not trigger a redraw.
fn mouse_matters(kind: crossterm::event::MouseEventKind) -> bool {
    use crossterm::event::{MouseButton, MouseEventKind as K};
    matches!(
        kind,
        K::ScrollUp | K::ScrollDown | K::Down(MouseButton::Left)
    )
}

/// Mouse capture is on unless `--no-mouse` or `BIGBRAIN_MOUSE=0` (off, false, no):
/// then the terminal keeps native text selection.
fn mouse_enabled(no_mouse_flag: bool, env: Option<&str>) -> bool {
    let off = env.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    });
    !(no_mouse_flag || off)
}

/// Same setup as `ratatui::init()` (panic hook, raw mode, alternate screen) plus
/// bracketed paste and, when `mouse`, mouse capture, with a 64 KB buffered
/// writer; `Terminal::draw` flushes the backend after every frame. If any step
/// fails the terminal is restored before the error is returned.
fn init_terminal(mouse: bool) -> io::Result<Term> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // The sound worker's panics are caught and ignored: don't tear down or print over the TUI.
        if is_sound_thread(std::thread::current().name()) {
            return;
        }
        restore_terminal();
        hook(info);
    }));
    let setup = || -> io::Result<Term> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(
            io::stdout(),
            crossterm::terminal::EnterAlternateScreen,
            crossterm::event::EnableBracketedPaste
        )?;
        if mouse {
            crossterm::execute!(io::stdout(), crossterm::event::EnableMouseCapture)?;
        }
        // Where the terminal speaks the kitty keyboard protocol, ask it to report
        // Shift+Enter as its own key (the new-line key on macOS).
        if crossterm::terminal::supports_keyboard_enhancement().unwrap_or(false)
            && crossterm::execute!(
                io::stdout(),
                crossterm::event::PushKeyboardEnhancementFlags(
                    crossterm::event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                )
            )
            .is_ok()
        {
            KEYS_ENHANCED.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        Terminal::new(CrosstermBackend::new(BufWriter::with_capacity(
            64 * 1024,
            io::stdout(),
        )))
    };
    setup().inspect_err(|_| restore_terminal())
}
use std::io;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, ValueEnum)]
enum ScreenArg {
    Idle,
    Thinking,
    Answering,
}

#[derive(Parser)]
#[command(version, about = "Big Brain TUI")]
struct Cli {
    /// Screen to start on
    #[arg(long, value_enum, default_value = "idle")]
    screen: ScreenArg,
    /// Fixed animation time in seconds
    #[arg(long)]
    t: Option<f32>,
    /// No animation loop; redraw on events only
    #[arg(long = "static")]
    static_mode: bool,
    /// ASCII glyphs only
    #[arg(long)]
    ascii: bool,
    /// Disable animation (also REDUCE_MOTION=1)
    #[arg(long)]
    reduce_motion: bool,
    /// Render once to plain text at COLSxROWS and print it
    #[arg(long, value_name = "COLSxROWS")]
    dump: Option<String>,
    /// Follow a live telemetry session (see `emit`) instead of the demo data
    #[arg(long, value_name = "SESSION")]
    watch: Option<String>,
    /// With --watch: follow this Claude Code transcript (default: auto-find the latest)
    #[arg(long, value_name = "PATH")]
    claude_transcript: Option<std::path::PathBuf>,
    /// With --watch: do not follow any Claude Code transcript
    #[arg(long)]
    no_claude_transcript: bool,
    /// Leave the mouse to the terminal (native text selection); also BIGBRAIN_MOUSE=0
    #[arg(long)]
    no_mouse: bool,
    /// Optional sound cues (also BIGBRAIN_SOUND=1); silent with --static or reduced motion
    #[arg(long)]
    sound: bool,
    /// With --watch: terminal id of the relay half that chat messages are sent to
    /// (default: the Opus terminal, via BIGBRAIN_OPUS_TERM or Herdr discovery)
    #[arg(long, value_name = "TERMINAL")]
    relay: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Append one event (JSON, e.g. '{"type":"working","half":"opus"}') to a session spool
    Emit { session: String, event: String },
    /// Deliver the joint answer: markdown on stdin, optional disagreements in front matter
    #[command(after_long_help = telemetry::answer::FRONT_MATTER_HELP)]
    Answer {
        session: String,
        /// The prompt this answers (shown with the answer)
        #[arg(long)]
        prompt: Option<String>,
    },
    /// Claude Code hook handler: reads a hook payload on stdin, appends events, prints nothing
    Hook { session: String },
    /// Print Claude Code settings JSON (hooks only) for `claude --settings`
    ClaudeSettings { session: String },
    /// Pair picker for the launcher: list pairs, write the choice JSON to --pick-out
    Pick(bigbrain_tui::picker::PickArgs),
    /// Play one sound cue and exit (manual check)
    #[command(hide = true)]
    SoundTest { cue: SoundArg },
}

#[derive(Clone, Copy, ValueEnum)]
enum SoundArg {
    Answer,
    Approval,
    Spark,
}

/// Where the Claude tailer reads: a fixed file, or a project directory it follows.
struct Transcript {
    path: std::path::PathBuf,
    follow_dir: Option<std::path::PathBuf>,
}

/// Pick the transcript of the Claude session running in the Opus Herdr
/// terminal: its cwd names the project directory, and only top-level session
/// files there count. Falls back to this process's cwd, then to the newest
/// anywhere, only when Herdr cannot say where Opus is.
fn pick_transcript(session: &str) -> Option<Transcript> {
    if let Some(cwd) = claude::discover_opus_cwd(session) {
        return claude::find_opus_transcript(&cwd).map(|(dir, path)| Transcript {
            path,
            follow_dir: Some(dir),
        });
    }
    claude::find_latest_transcript(std::env::current_dir().ok().as_deref()).map(|path| Transcript {
        path,
        follow_dir: None,
    })
}

/// History window folded into the initial state when attaching.
const ATTACH_WINDOW_MS: u64 = 60_000;

fn emit(session: &str, json: &str) -> Result<(), String> {
    let event: BusEvent = serde_json::from_str(json).map_err(|e| format!("bad event JSON: {e}"))?;
    let mut w = SpoolWriter::open(session).map_err(|e| e.to_string())?;
    w.append(&event).map_err(|e| e.to_string())
}

/// What `attach` hands back: folded reducer, live feed, watcher handle, and an
/// answer delivered shortly before attaching (to show instead of Thinking).
type AttachState = (
    Reducer,
    Receiver<Envelope>,
    telemetry::WatchHandle,
    Option<Envelope>,
);

/// Attach to a session: fold recent history, then follow live. The returned
/// handle keeps the watcher thread alive.
fn attach(
    session: &str,
    transcript: Option<Transcript>,
    tap: Option<DebugTap>,
) -> Result<AttachState, String> {
    let path =
        telemetry::spool_path(&telemetry::spool_dir(), session).map_err(|e| e.to_string())?;
    // Create the reader first so nothing written during the fold is lost.
    let reader = SpoolReader::new(&path, true);
    let mut reducer = Reducer::new();
    let mut last_answer = None;
    for env in reader.fold_recent(ATTACH_WINDOW_MS) {
        reducer.apply(&env);
        if matches!(env.event, BusEvent::AnswerReady { .. }) {
            last_answer = Some(env);
        }
    }
    // Only show it if no newer prompt has started another turn.
    let last_answer = last_answer.filter(|_| reducer.answered());
    let (tx, rx) = mpsc::channel();
    let handle = SpoolReader::watch_reader(reader, tx.clone()).map_err(|e| e.to_string())?;
    // Other producers are best effort: a failure here never blocks the UI.
    if let Some(t) = &tap {
        let (t2, sess) = (t.clone(), session.to_string());
        // Herdr lookups shell out to `hc`, so keep them off the UI thread.
        let _ = std::thread::Builder::new()
            .name("bigbrain-debug-pair".into())
            .spawn(move || {
                t2.note(
                    "pair",
                    serde_json::json!({
                        "opus": claude::discover_opus_id(&sess),
                        "neon": claude::discover_partner_id(&sess),
                    }),
                );
            });
        t.note(
            "adapters",
            serde_json::json!({ "agy": true, "herdr": true }),
        );
    }
    match transcript {
        Some(Transcript { path, follow_dir }) => {
            let r = claude::spawn_transcript_follow(
                path,
                follow_dir,
                tx.clone(),
                None,
                Some(session.to_string()),
                tap.clone(),
            );
            if let (Err(e), Some(t)) = (&r, &tap) {
                t.note(
                    "claude_transcript_error",
                    serde_json::json!({ "error": e.to_string() }),
                );
            }
        }
        None => {
            if let Some(t) = &tap {
                t.note(
                    "claude_transcript",
                    serde_json::json!({ "transcript": null }),
                );
            }
        }
    }
    let _ = claude::spawn_usage(tx.clone());
    let _ = agy::spawn(session, tx.clone());
    let _ = herdr::spawn(session, tx);
    Ok((reducer, rx, handle, last_answer))
}

fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (c, r) = s.split_once(['x', 'X'])?;
    Some((c.parse().ok()?, r.parse().ok()?))
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    if let Some(Cmd::Emit { session, event }) = &cli.cmd {
        if let Err(e) = emit(session, event) {
            eprintln!("emit: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if let Some(Cmd::Answer { session, prompt }) = &cli.cmd {
        let mut input = String::new();
        if let Err(e) = io::Read::read_to_string(&mut io::stdin().lock(), &mut input) {
            eprintln!("answer: cannot read stdin: {e}");
            std::process::exit(1);
        }
        match telemetry::answer::publish_now(session, prompt.as_deref().unwrap_or(""), &input) {
            Ok(id) => println!("{id}"),
            Err(e) => {
                eprintln!("answer: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if let Some(Cmd::Pick(args)) = &cli.cmd {
        std::process::exit(bigbrain_tui::picker::run(args));
    }
    match &cli.cmd {
        Some(Cmd::Hook { session }) => {
            claude::run_hook(session);
            return Ok(());
        }
        Some(Cmd::ClaudeSettings { session }) => {
            if let Err(e) = claude::print_settings(session) {
                eprintln!("claude-settings: {e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        Some(Cmd::SoundTest { cue }) => {
            let cue = match cue {
                SoundArg::Answer => Cue::AnswerReady,
                SoundArg::Approval => Cue::ApprovalNeeded,
                SoundArg::Spark => Cue::PartnerSpark { opus_to_neon: true },
            };
            if let Err(e) = sound::play_blocking(cue) {
                eprintln!("sound-test: {e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {}
    }
    let reduce = cli.reduce_motion || std::env::var("REDUCE_MOTION").is_ok_and(|v| v == "1");
    let screen = match cli.screen {
        ScreenArg::Idle => Screen::Idle,
        ScreenArg::Thinking => Screen::Thinking,
        ScreenArg::Answering => Screen::Answering,
    };
    let animate = !(cli.static_mode || reduce);
    let mut app = App::new(
        screen,
        cli.t.unwrap_or(1.0),
        animate,
        cli.ascii,
        ColorTier::detect(),
    );

    let mut feed = None;
    if let Some(session) = &cli.watch {
        bigbrain_tui::attachments::prune_stale_pastes(
            &telemetry::spool_dir(),
            bigbrain_tui::attachments::STALE_PASTE_AGE,
            Some(session),
        );
        let transcript = if cli.no_claude_transcript {
            None
        } else if let Some(path) = cli.claude_transcript.clone() {
            Some(Transcript {
                path,
                follow_dir: None,
            })
        } else {
            pick_transcript(session)
        };
        let tap = DebugTap::open(session);
        match attach(session, transcript, tap.clone()) {
            Ok((reducer, rx, handle, last_answer)) => {
                app = app.with_live(reducer);
                app = app.with_chat(ChatCfg {
                    session: session.clone(),
                    spool_dir: telemetry::spool_dir(),
                    relay: cli.relay.clone(),
                });
                app.load_history(telemetry::answer::load_recent_answers(
                    &telemetry::spool_dir(),
                    session,
                    telemetry::answer::HISTORY_MAX,
                ));
                match &last_answer {
                    Some(env) => app.load_answer(env, telemetry::now_ms()),
                    None => app.show_history(telemetry::now_ms()),
                }
                feed = Some((rx, handle, tap));
            }
            Err(e) => {
                eprintln!("--watch: {e}");
                std::process::exit(2);
            }
        }
    }

    if let Some(spec) = cli.dump {
        let Some((c, r)) = parse_size(&spec) else {
            eprintln!("--dump expects COLSxROWS, e.g. 140x40");
            std::process::exit(2);
        };
        print!("{}", render_to_string(&app, c, r));
        return Ok(());
    }

    let sound = Sound::start(sound::enabled(
        cli.sound,
        std::env::var("BIGBRAIN_SOUND").ok().as_deref(),
        cli.static_mode,
        reduce,
    ));
    if sound.is_on() {
        app.enable_cues();
    }
    let mouse = mouse_enabled(
        cli.no_mouse,
        std::env::var("BIGBRAIN_MOUSE").ok().as_deref(),
    );
    let mut term = init_terminal(mouse).expect("failed to initialize terminal");
    let watching = feed.is_some();
    let (feed_rx, _keep_watcher) = match feed {
        Some((rx, handle, tap)) => (Some((rx, tap)), Some(handle)),
        None => (None, None),
    };
    let res = event_loop(&mut term, &mut app, feed_rx, sound);
    restore_terminal();
    res?;
    if app.exit_mode == ExitMode::Teardown
        && let Some(cfg) = &app.chat
    {
        bigbrain_tui::attachments::remove_session_pastes(&cfg.spool_dir, &cfg.session);
    }
    if app.exit_mode == ExitMode::Detach && watching {
        println!("detached \u{2014} run bigbrain tui to reattach");
    }
    std::process::exit(app.exit_mode.code());
}

/// Messages the event loop sleeps on: terminal input or a telemetry event.
enum Msg {
    Input(Event),
    Telemetry(Envelope),
    /// A background `hc send` finished.
    /// A relay send finished (`id` 0: a raw command or an interrupt).
    Sent(u64, Result<(), String>),
    /// A background approval job (pane read or key send) finished.
    Approval(approval::ApprovalResult),
    /// A background peek job (pane read or Herdr focus) finished.
    Peek(peek::PeekResult),
    /// A background clipboard paste or image conversion finished.
    Attachment(bigbrain_tui::attachments::AttachmentResult),
    /// The terminal input stream ended.
    InputClosed,
}

/// Send queued chat messages on background threads (`hc` can be slow).
fn spawn_sends(app: &mut App, tx: &mpsc::Sender<Msg>) {
    for out in app.take_outbox() {
        let Some(cfg) = app.chat.clone() else {
            continue;
        };
        let tx = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("bigbrain-send".into())
            .spawn(move || {
                let res = match out.dest {
                    app::Dest::Relay => chat::send(cfg.relay.as_deref(), &cfg.session, &out.text),
                    app::Dest::Raw(half) => {
                        chat::send_raw(half, cfg.relay.as_deref(), &cfg.session, &out.text)
                    }
                };
                let _ = tx.send(Msg::Sent(out.id, res));
            });
        if spawned.is_err() {
            app.on_send_done(out.id, Err("cannot start send".into()), telemetry::now_ms());
        }
    }
}

/// Press the interrupt keys on a worker thread when the user asked to stop.
fn spawn_interrupts(app: &mut App, tx: &mpsc::Sender<Msg>) {
    for _ in 0..app.take_interrupts() {
        let Some(cfg) = app.chat.clone() else {
            continue;
        };
        let tx = tx.clone();
        let _ = std::thread::Builder::new()
            .name("bigbrain-interrupt".into())
            .spawn(move || {
                let errs = chat::interrupt(cfg.relay.as_deref(), &cfg.session);
                if !errs.is_empty() {
                    let _ = tx.send(Msg::Sent(0, Err(format!("stop: {}", errs.join("; ")))));
                }
            });
    }
}

/// Run queued approval work (pane reads, guarded key sends) on worker threads.
fn spawn_approval_jobs(app: &mut App, tx: &mpsc::Sender<Msg>, hc: &Option<Arc<RealHc>>) {
    for job in app.take_approval_jobs() {
        let Some(hc) = hc.clone() else {
            app.on_approval_result(job.failed("no Herdr link"), telemetry::now_ms());
            continue;
        };
        let (tx, j) = (tx.clone(), job.clone());
        let spawned = std::thread::Builder::new()
            .name("bigbrain-approval".into())
            .spawn(move || {
                let hc: Arc<dyn Hc> = hc;
                let _ = tx.send(Msg::Approval(approval::run_job(&*hc, j)));
            });
        if spawned.is_err() {
            app.on_approval_result(job.failed("cannot start worker"), telemetry::now_ms());
        }
    }
}

fn demo_peek_result(job: &PeekJob, why: &str) -> PeekResult {
    match job {
        PeekJob::Read { half } => PeekResult::Screen {
            half: *half,
            terminal: None,
            lines: Vec::new(),
            err: Some(why.to_string()),
        },
        PeekJob::FocusOrOverlay { half } | PeekJob::OpenInHerdr { half } => {
            PeekResult::FocusFallbackToOverlay {
                half: *half,
                terminal: None,
                lines: Vec::new(),
                err: Some(why.to_string()),
                focus_note: "no live Herdr session".into(),
            }
        }
    }
}

/// Run queued peek work (pane reads, Herdr focus) on worker threads.
fn spawn_peek_jobs(app: &mut App, tx: &mpsc::Sender<Msg>, hc: &Option<Arc<RealHc>>) {
    for job in app.take_peek_jobs() {
        let Some(hc) = hc.clone() else {
            let res = demo_peek_result(&job, "Run with --watch to peek live Herdr panes");
            app.on_peek_result(res, telemetry::now_ms());
            continue;
        };
        let (tx, j) = (tx.clone(), job.clone());
        let spawned = std::thread::Builder::new()
            .name("bigbrain-peek".into())
            .spawn(move || {
                let backend = RealPeekBackend::new(hc);
                let _ = tx.send(Msg::Peek(peek::run_peek_job(&backend, j)));
            });
        if spawned.is_err() {
            let res = demo_peek_result(&job, "cannot start peek worker");
            app.on_peek_result(res, telemetry::now_ms());
        }
    }
}

/// Run queued clipboard/image-conversion work on short-lived worker threads.
fn spawn_attachment_jobs(app: &mut App, tx: &mpsc::Sender<Msg>) {
    for job in app.take_attachment_jobs() {
        let tx = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("bigbrain-attach".into())
            .spawn(move || {
                let res = bigbrain_tui::attachments::run_attachment_job(job);
                let _ = tx.send(Msg::Attachment(res));
            });
        if spawned.is_err() {
            app.on_attachment_result(bigbrain_tui::attachments::AttachmentResult::Clipboard(Err(
                "cannot start worker".into(),
            )));
        }
    }
}

fn event_loop(
    term: &mut Term,
    app: &mut App,
    feed: Option<(Receiver<Envelope>, Option<DebugTap>)>,
    mut sound: Sound,
) -> io::Result<()> {
    let (tx, rx) = mpsc::channel::<Msg>();
    // Blocking readers feed one queue, so the loop can sleep until the next
    // frame deadline instead of polling.
    let tx_in = tx.clone();
    std::thread::Builder::new()
        .name("bigbrain-input".into())
        .spawn(move || {
            while let Ok(ev) = event::read() {
                if tx_in.send(Msg::Input(ev)).is_err() {
                    return;
                }
            }
            let _ = tx_in.send(Msg::InputClosed);
        })?;
    let live = feed.is_some();
    let hc: Option<Arc<RealHc>> = app
        .chat
        .as_ref()
        .filter(|_| live)
        .map(|c| Arc::new(RealHc::new(&c.session, c.relay.clone())));
    if let Some((frx, tap)) = feed {
        let tx_t = tx.clone();
        std::thread::Builder::new()
            .name("bigbrain-feed".into())
            .spawn(move || {
                for env in frx {
                    if let Some(t) = &tap {
                        t.envelope(&env);
                    }
                    if tx_t.send(Msg::Telemetry(env)).is_err() {
                        break;
                    }
                }
            })?;
    }

    let mut last_draw: Option<Instant> = None;
    let mut last_tick = Instant::now();
    let mut dirty = true;
    let mut urgent = false;
    app.fx.boot(app.fx_enabled());
    let mut epoch = if app.animating() { 0 } else { app.epoch() };
    while !app.quit {
        app.tick_exit(Instant::now());
        if app.quit {
            break;
        }
        if app.exit_timers_live() {
            dirty = true;
        }
        let since = last_draw.map_or(Duration::MAX, |t| t.elapsed());
        if redraw_due(urgent, dirty, app.motion_live(), app.change_only(), since) {
            draw_synced(term, |f| ui::draw(f, app))?;
            app.after_draw();
            last_draw = Some(Instant::now());
            dirty = false;
            urgent = false;
        }
        let since = last_draw.map_or(Duration::MAX, |t| t.elapsed());
        let wait = next_deadline(dirty, app.motion_live(), app.change_only(), live, since);
        let wait = if app.exit_timers_live() {
            let cap = Duration::from_millis(16);
            Some(wait.map_or(cap, |d| d.min(cap)))
        } else {
            wait
        };
        let wait = if app.peek.open {
            let cap = Duration::from_millis(peek::PEEK_REFRESH_MS);
            Some(wait.map_or(cap, |d| d.min(cap)))
        } else {
            wait
        };
        let first = match wait {
            Some(d) => match rx.recv_timeout(d) {
                Ok(m) => Some(m),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            },
        };
        for msg in first
            .into_iter()
            .chain(std::iter::from_fn(|| rx.try_recv().ok()))
        {
            // Pointer motion, drags and releases change nothing on screen and
            // are not input worth an urgent redraw. Wheel, click, key and
            // paste are.
            let matters = !matches!(&msg, Msg::Input(Event::Mouse(m)) if !mouse_matters(m.kind));
            if matters {
                dirty = true;
                urgent |= matches!(msg, Msg::Input(_));
            }
            match msg {
                Msg::Input(Event::Key(k)) => app.on_key(k),
                Msg::Input(Event::Mouse(m)) => app.on_mouse(m, telemetry::now_ms()),
                Msg::Input(Event::Paste(text)) => app.on_paste(&text),
                Msg::Input(_) => {}
                Msg::Telemetry(env) => {
                    app.on_telemetry(&env);
                    for cue in app.take_cues() {
                        sound.play(cue);
                    }
                }
                Msg::Sent(id, res) => app.on_send_done(id, res, telemetry::now_ms()),
                Msg::Approval(res) => app.on_approval_result(res, telemetry::now_ms()),
                Msg::Peek(res) => app.on_peek_result(res, telemetry::now_ms()),
                Msg::Attachment(res) => app.on_attachment_result(res),
                Msg::InputClosed => app.request_exit(ExitMode::Detach, true, Instant::now()),
            }
        }
        spawn_sends(app, &tx);
        spawn_interrupts(app, &tx);
        spawn_approval_jobs(app, &tx, &hc);
        spawn_attachment_jobs(app, &tx);
        app.poll_peek(telemetry::now_ms());
        spawn_peek_jobs(app, &tx, &hc);
        if live {
            app.sync_live(telemetry::now_ms());
        }
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32().min(0.25);
        last_tick = now;
        if app.animating() {
            app.advance(dt);
        } else {
            // Change-only mode: redraw when what is shown differs.
            let e = app.epoch();
            if e != epoch {
                dirty = true;
            }
            epoch = e;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn draw_synced_wraps_frame_in_sync_markers() {
        #[derive(Clone, Default)]
        struct Shared(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl io::Write for Shared {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let sink = Shared::default();
        let backend = CrosstermBackend::new(sink.clone());
        let mut term = Terminal::new(backend).unwrap();
        draw_synced(&mut term, |f| {
            f.render_widget(ratatui::widgets::Paragraph::new("hi"), f.area());
        })
        .unwrap();
        let out = String::from_utf8_lossy(&sink.0.lock().unwrap()).to_string();
        let b = out.find("\x1b[?2026h").expect("begin");
        let e = out.rfind("\x1b[?2026l").expect("end");
        assert!(b < e && out.contains("hi"));
        assert!(out[..b].is_empty());
        assert!(out.ends_with("\x1b[?2026l"));
    }

    use super::*;

    #[test]
    fn only_wheel_and_left_click_redraw() {
        use crossterm::event::{MouseButton, MouseEventKind as K};
        assert!(mouse_matters(K::ScrollUp) && mouse_matters(K::ScrollDown));
        assert!(mouse_matters(K::Down(MouseButton::Left)));
        for k in [
            K::Moved,
            K::Drag(MouseButton::Left),
            K::Up(MouseButton::Left),
            K::Down(MouseButton::Right),
            K::ScrollLeft,
        ] {
            assert!(!mouse_matters(k), "{k:?}");
        }
    }

    #[test]
    fn mouse_is_on_unless_opted_out() {
        assert!(mouse_enabled(false, None));
        assert!(mouse_enabled(false, Some("1")));
        assert!(!mouse_enabled(true, None));
        assert!(!mouse_enabled(false, Some("0")));
        assert!(!mouse_enabled(false, Some("Off")));
        assert!(!mouse_enabled(false, Some(" false ")));
    }

    #[test]
    fn panic_hook_recognises_only_the_sound_worker() {
        assert!(is_sound_thread(Some(sound::THREAD_NAME)));
        assert!(!is_sound_thread(Some("bigbrain-feed")));
        assert!(!is_sound_thread(None));
    }
}
