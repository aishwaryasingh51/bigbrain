//! Slash commands in the chat box: the command table, the filtered menu and
//! the routing of one typed command to the halves. Pure data, no I/O, so the
//! routing table is unit-tested. Nothing is ever broadcast blindly: a command
//! only goes where the table says, and an unknown one sends nothing.

use crate::telemetry::Half;

/// agy 1.5.32 accepts an interactive `/clear` and `/compact` (confirmed), so
/// both go to both halves. Set false to hold them back for Claude only.
pub const AGY_CLEAR_COMPACT_CONFIRMED: bool = true;

/// Where a command is handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Handled inside the TUI; nothing is sent.
    Local(Local),
    /// Sent to both halves (some with a per-half rename).
    Shared,
    /// Sent to one half only.
    Half(Half),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {
    Help,
    /// Clear the transcript view only.
    Cls,
    Quit,
}

/// One menu entry.
#[derive(Clone, Copy, Debug)]
pub struct Cmd {
    pub name: &'static str,
    pub desc: &'static str,
    pub kind: Kind,
    /// Takes arguments (the menu completes with a trailing space).
    pub args: bool,
}

pub const COMMANDS: &[Cmd] = &[
    Cmd {
        name: "/help",
        desc: "show the key card",
        kind: Kind::Local(Local::Help),
        args: false,
    },
    Cmd {
        name: "/cls",
        desc: "clear this view only",
        kind: Kind::Local(Local::Cls),
        args: false,
    },
    Cmd {
        name: "/quit",
        desc: "detach from Big Brain",
        kind: Kind::Local(Local::Quit),
        args: false,
    },
    Cmd {
        name: "/clear",
        desc: "clear both halves and the view",
        kind: Kind::Shared,
        args: false,
    },
    Cmd {
        name: "/compact",
        desc: "compact both halves",
        kind: Kind::Shared,
        args: true,
    },
    Cmd {
        name: "/model",
        desc: "model picker, both halves",
        kind: Kind::Shared,
        args: true,
    },
    Cmd {
        name: "/usage",
        desc: "usage (/quota for Neon)",
        kind: Kind::Shared,
        args: false,
    },
    Cmd {
        name: "/opus",
        desc: "send a command to Claude only",
        kind: Kind::Half(Half::Opus),
        args: true,
    },
    Cmd {
        name: "/neon",
        desc: "send a command to agy only",
        kind: Kind::Half(Half::Neon),
        args: true,
    },
    Cmd {
        name: "/effort",
        desc: "Claude: reasoning effort",
        kind: Kind::Half(Half::Opus),
        args: true,
    },
    Cmd {
        name: "/cost",
        desc: "Claude: session cost",
        kind: Kind::Half(Half::Opus),
        args: false,
    },
    Cmd {
        name: "/context",
        desc: "Claude: context use",
        kind: Kind::Half(Half::Opus),
        args: false,
    },
    Cmd {
        name: "/quota",
        desc: "agy: quota",
        kind: Kind::Half(Half::Neon),
        args: false,
    },
    Cmd {
        name: "/credits",
        desc: "agy: credits",
        kind: Kind::Half(Half::Neon),
        args: false,
    },
];

/// What to do with a submitted slash command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Local(Local),
    /// Raw text for each half (no relay footer), in order, plus an optional notice.
    Send {
        sends: Vec<(Half, String)>,
        notice: Option<String>,
    },
    /// Nothing is sent; show this.
    Notice(String),
}

/// True when `text` is a slash command and not ordinary prose (`/` first, then a
/// letter). A path such as `/Users/x` has a second slash in its first word.
pub fn is_command(text: &str) -> bool {
    let t = text.trim_start();
    let mut c = t.chars();
    c.next() == Some('/')
        && c.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && !t.split_whitespace().next().unwrap_or("")[1..].contains('/')
}

/// Commands whose name starts with `typed` (the whole first word, with its `/`),
/// in table order. `/` alone lists everything.
pub fn filter(typed: &str) -> Vec<&'static Cmd> {
    let t = typed.to_ascii_lowercase();
    COMMANDS.iter().filter(|c| c.name.starts_with(&t)).collect()
}

/// The text that picking `cmd` puts in the box.
pub fn completion(cmd: &Cmd) -> String {
    if cmd.args {
        format!("{} ", cmd.name)
    } else {
        cmd.name.to_string()
    }
}

/// Route one submitted command line.
pub fn route(text: &str) -> Route {
    let text = text.trim();
    let (word, rest) = match text.split_once(char::is_whitespace) {
        Some((w, r)) => (w, r.trim()),
        None => (text, ""),
    };
    let word = word.to_ascii_lowercase();
    let with_args = |name: &str| {
        if rest.is_empty() {
            name.to_string()
        } else {
            format!("{name} {rest}")
        }
    };
    let Some(cmd) = COMMANDS.iter().find(|c| c.name == word) else {
        return Route::Notice(format!("unknown command {word} (nothing sent)"));
    };
    match cmd.kind {
        Kind::Local(l) => Route::Local(l),
        Kind::Half(h) if word == "/opus" || word == "/neon" => {
            if rest.is_empty() {
                return Route::Notice(format!("{word} needs a command, e.g. {word} /model"));
            }
            let inner = if rest.starts_with('/') {
                rest.to_string()
            } else {
                format!("/{rest}")
            };
            Route::Send {
                sends: vec![(h, inner)],
                notice: None,
            }
        }
        Kind::Half(h) => Route::Send {
            sends: vec![(h, with_args(cmd.name))],
            notice: None,
        },
        Kind::Shared => {
            let opus = (Half::Opus, with_args(cmd.name));
            let neon_text = if cmd.name == "/usage" {
                with_args("/quota")
            } else {
                with_args(cmd.name)
            };
            let held = !AGY_CLEAR_COMPACT_CONFIRMED && matches!(cmd.name, "/clear" | "/compact");
            if held {
                Route::Send {
                    sends: vec![opus],
                    notice: Some(format!(
                        "{} sent to Claude only (agy not verified)",
                        cmd.name
                    )),
                }
            } else {
                Route::Send {
                    sends: vec![opus, (Half::Neon, neon_text)],
                    notice: None,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sends(r: Route) -> Vec<(Half, String)> {
        match r {
            Route::Send { sends, .. } => sends,
            other => panic!("not a send: {other:?}"),
        }
    }

    #[test]
    fn detects_commands_not_paths() {
        assert!(is_command("/model"));
        assert!(is_command("  /usage now"));
        assert!(!is_command("/Users/x/file.png"));
        assert!(!is_command("/"));
        assert!(!is_command("hello /model"));
    }

    #[test]
    fn local_commands_send_nothing() {
        assert_eq!(route("/help"), Route::Local(Local::Help));
        assert_eq!(route("/cls"), Route::Local(Local::Cls));
        assert_eq!(route("/quit"), Route::Local(Local::Quit));
    }

    #[test]
    fn model_goes_to_both_halves() {
        assert_eq!(
            sends(route("/model sonnet")),
            vec![
                (Half::Opus, "/model sonnet".to_string()),
                (Half::Neon, "/model sonnet".to_string())
            ]
        );
    }

    #[test]
    fn usage_is_quota_for_agy() {
        assert_eq!(
            sends(route("/usage")),
            vec![
                (Half::Opus, "/usage".to_string()),
                (Half::Neon, "/quota".to_string())
            ]
        );
    }

    #[test]
    fn clear_and_compact_go_to_both_halves() {
        for c in ["/clear", "/compact"] {
            match route(c) {
                Route::Send { sends, notice } => {
                    assert_eq!(
                        sends,
                        vec![(Half::Opus, c.to_string()), (Half::Neon, c.to_string())]
                    );
                    assert!(notice.is_none());
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn half_prefixes_target_one_half() {
        assert_eq!(
            sends(route("/opus /effort high")),
            vec![(Half::Opus, "/effort high".to_string())]
        );
        assert_eq!(
            sends(route("/neon credits")),
            vec![(Half::Neon, "/credits".to_string())]
        );
        assert_eq!(
            sends(route("/cost")),
            vec![(Half::Opus, "/cost".to_string())]
        );
        assert_eq!(
            sends(route("/quota")),
            vec![(Half::Neon, "/quota".to_string())]
        );
        assert!(matches!(route("/opus"), Route::Notice(_)));
    }

    #[test]
    fn unknown_sends_nothing() {
        assert!(matches!(route("/frobnicate x"), Route::Notice(m) if m.contains("nothing sent")));
    }

    #[test]
    fn filter_is_a_prefix_match_and_slash_lists_all() {
        assert_eq!(filter("/").len(), COMMANDS.len());
        let c: Vec<_> = filter("/c").iter().map(|c| c.name).collect();
        assert_eq!(
            c,
            [
                "/cls", "/clear", "/compact", "/cost", "/context", "/credits"
            ]
        );
        assert!(filter("/zzz").is_empty());
        assert_eq!(completion(&COMMANDS[0]), "/help");
        assert_eq!(completion(&COMMANDS[4]), "/compact ");
    }
}
