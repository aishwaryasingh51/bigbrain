//! `bigbrain-tui pick`: the pair picker the launcher shows when several pairs exist.
//! `state` is pure logic, `view` draws it, this module runs the terminal loop.
//! The choice goes only to the `--pick-out` file, never to stdout.

pub mod state;
pub mod view;

use crossterm::event::{self, Event, KeyEventKind, MouseButton, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use state::{Choice, PickerState, parse_pairs};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use view::ViewOpts;

/// Arguments of `bigbrain-tui pick` (all four are required).
#[derive(clap::Args, Debug, Clone)]
pub struct PickArgs {
    /// JSON file the launcher wrote: the pairs to list
    #[arg(long, value_name = "FILE")]
    pub pairs: PathBuf,
    /// File the choice JSON is written to (never stdout)
    #[arg(long, value_name = "FILE")]
    pub pick_out: PathBuf,
    /// Herdr space name of the launching terminal (for pre-selection)
    #[arg(long)]
    pub space: String,
    /// Folder of the launching terminal (for pre-selection)
    #[arg(long)]
    pub cwd: String,
    /// ASCII glyphs only
    #[arg(long)]
    pub ascii: bool,
}

const REFRESH_EVERY: Duration = Duration::from_secs(2);
const FLASH_FOR: Duration = Duration::from_secs(3);

/// Same rule as the main TUI: on unless `BIGBRAIN_MOUSE` is off/0/false/no.
pub fn mouse_enabled(env: Option<&str>) -> bool {
    !env.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    })
}

/// Where the launcher lives: `BIGBRAIN_TUI_LAUNCH`, else `bin/bigbrain-tui-launch`
/// above this binary (repo checkout) or next to it, else the name on PATH.
pub fn launcher_path(env: Option<&str>, exe: Option<&Path>) -> PathBuf {
    if let Some(p) = env.filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    if let Some(exe) = exe {
        for dir in exe.ancestors().skip(1) {
            for cand in [
                dir.join("bigbrain-tui-launch"),
                dir.join("bin").join("bigbrain-tui-launch"),
            ] {
                if cand.is_file() {
                    return cand;
                }
            }
        }
    }
    PathBuf::from("bigbrain-tui-launch")
}

fn write_choice(path: &Path, c: &Choice) -> io::Result<()> {
    std::fs::write(path, format!("{}\n", c.to_json()))
}

fn restore_terminal() {
    let _ = crossterm::execute!(
        io::stdout(),
        crossterm::event::DisableMouseCapture,
        crossterm::cursor::Show
    );
    ratatui::restore();
}

/// Restores the terminal on every exit path (return, error, unwinding).
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

type Term = Terminal<CrosstermBackend<io::Stdout>>;

fn init_terminal(mouse: bool) -> io::Result<Term> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        hook(info);
    }));
    let setup = || -> io::Result<Term> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(io::stdout(), crossterm::terminal::EnterAlternateScreen)?;
        if mouse {
            crossterm::execute!(io::stdout(), crossterm::event::EnableMouseCapture)?;
        }
        Terminal::new(CrosstermBackend::new(io::stdout()))
    };
    setup().inspect_err(|_| restore_terminal())
}

/// Run `launcher --list-json` once; any failure is an Err (the caller keeps the old list).
fn fetch_pairs(launcher: &Path) -> Result<Vec<state::Pair>, String> {
    let out = std::process::Command::new(launcher)
        .arg("--list-json")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("exit {}", out.status));
    }
    parse_pairs(&String::from_utf8_lossy(&out.stdout))
}

fn spawn_refresher(launcher: PathBuf) -> mpsc::Receiver<Result<Vec<state::Pair>, String>> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("bigbrain-pick-refresh".into())
        .spawn(move || {
            loop {
                std::thread::sleep(REFRESH_EVERY);
                if tx.send(fetch_pairs(&launcher)).is_err() {
                    return;
                }
            }
        });
    rx
}

fn event_loop(term: &mut Term, st: &mut PickerState, o: &ViewOpts, mouse: bool) -> io::Result<()> {
    let launcher = launcher_path(
        std::env::var("BIGBRAIN_TUI_LAUNCH").ok().as_deref(),
        std::env::current_exe().ok().as_deref(),
    );
    let refresh = spawn_refresher(launcher);
    let mut flash_at: Option<Instant> = None;
    while st.choice.is_none() {
        term.draw(|f| view::draw(f, st, o))?;
        while let Ok(res) = refresh.try_recv() {
            match res {
                Ok(p) => {
                    st.set_pairs(p);
                    st.refresh_failed = false;
                }
                Err(_) => st.refresh_failed = true,
            }
        }
        if !event::poll(Duration::from_millis(250))? {
            if flash_at.is_some_and(|t| t.elapsed() > FLASH_FOR) {
                st.flash = None;
                flash_at = None;
            }
            continue;
        }
        match event::read()? {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                st.on_key(k);
                flash_at = st.flash.is_some().then(Instant::now);
            }
            Event::Mouse(m) if mouse => {
                let (w, h) = crossterm::terminal::size().unwrap_or((0, 0));
                let area = Rect::new(0, 0, w, h);
                match m.kind {
                    MouseEventKind::Down(MouseButton::Left) if st.confirm.is_some() => {
                        match view::confirm_hit(area, st, m.column, m.row) {
                            Some(view::ConfirmHit::Close) => st.confirm_accept(),
                            Some(view::ConfirmHit::Cancel) => st.confirm_cancel(),
                            _ => {}
                        }
                    }
                    MouseEventKind::Down(MouseButton::Left) => {
                        if let Some((idx, close)) = view::hit_test(area, st, m.column, m.row) {
                            st.on_click(idx, close);
                        }
                    }
                    MouseEventKind::ScrollUp if st.confirm.is_none() => st.move_by(-1),
                    MouseEventKind::ScrollDown if st.confirm.is_none() => st.move_by(1),
                    _ => {}
                }
                flash_at = st.flash.is_some().then(Instant::now);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Run the picker; returns the process exit code (0 choice written, 2 bad
/// arguments/unreadable pairs, 3 terminal setup failed).
pub fn run(args: &PickArgs) -> i32 {
    let text = match std::fs::read_to_string(&args.pairs) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("pick: cannot read {}: {e}", args.pairs.display());
            let _ = write_choice(&args.pick_out, &Choice::Quit);
            return 2;
        }
    };
    let pairs = match parse_pairs(&text) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("pick: {e}");
            return finish(args, &Choice::Quit);
        }
    };
    let mouse = mouse_enabled(std::env::var("BIGBRAIN_MOUSE").ok().as_deref());
    let o = ViewOpts {
        tier: crate::theme::ColorTier::detect(),
        ascii: args.ascii,
        home: std::env::var("HOME").ok(),
    };
    let mut st = PickerState::new(pairs, &args.space, &args.cwd);
    let mut term = match init_terminal(mouse) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("pick: cannot set up the terminal: {e}");
            return 3;
        }
    };
    let guard = Guard;
    let res = event_loop(&mut term, &mut st, &o, mouse);
    drop(guard);
    if let Err(e) = res {
        eprintln!("pick: terminal error: {e}");
        return finish(args, &Choice::Quit);
    }
    finish(args, st.choice.as_ref().unwrap_or(&Choice::Quit))
}

fn finish(args: &PickArgs, c: &Choice) -> i32 {
    match write_choice(&args.pick_out, c) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("pick: cannot write {}: {e}", args.pick_out.display());
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_follows_env() {
        assert!(mouse_enabled(None));
        assert!(mouse_enabled(Some("1")));
        assert!(!mouse_enabled(Some("0")));
        assert!(!mouse_enabled(Some(" Off ")));
    }

    #[test]
    fn launcher_env_wins() {
        assert_eq!(launcher_path(Some("/x/l"), None), PathBuf::from("/x/l"));
        assert_eq!(
            launcher_path(None, None),
            PathBuf::from("bigbrain-tui-launch")
        );
    }
}
