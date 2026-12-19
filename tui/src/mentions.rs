//! `@` file mentions: find the `@word` under the cursor, list the project's
//! files once on a background thread (`git ls-files`, else `rg --files`, else a
//! plain walk), and rank them with a small fuzzy matcher. `~/` and absolute
//! paths switch to listing that folder. Nothing here blocks the UI thread.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Folders never offered.
pub const EXCLUDED: &[&str] = &["target", ".git", "node_modules", ".worktrees"];
/// Most files kept in the index.
const MAX_FILES: usize = 50_000;
/// Most rows in the picker.
pub const MAX_RESULTS: usize = 50;

/// True when any component of `path` is an excluded folder.
pub fn excluded(path: &str) -> bool {
    path.split('/').any(|c| EXCLUDED.contains(&c))
}

/// The `@query` being typed at char position `cursor`: its start (the `@`) and
/// the text after it. The `@` must start the text or follow whitespace, and no
/// whitespace may sit between it and the cursor.
pub fn active_mention(text: &str, cursor: usize) -> Option<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let mut i = cursor;
    while i > 0 {
        let c = chars[i - 1];
        if c.is_whitespace() {
            return None;
        }
        if c == '@' {
            let ok = i == 1 || chars[i - 2].is_whitespace();
            return ok.then(|| (i - 1, chars[i..cursor].iter().collect()));
        }
        i -= 1;
    }
    None
}

/// What goes in the box for a picked path: `@path`, quoted when it has spaces.
pub fn insertion(path: &str) -> String {
    if path.contains(char::is_whitespace) || path.contains('"') {
        format!("@\"{}\"", path.replace('"', "\\\""))
    } else {
        format!("@{path}")
    }
}

/// Subsequence match score (higher is better); `None` when `query` does not
/// match. Rewards a filename match, consecutive letters and word starts, and
/// prefers shorter paths.
pub fn score(query: &str, path: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(-(path.len() as i64));
    }
    let q: Vec<char> = query.to_lowercase().chars().collect();
    let p: Vec<char> = path.to_lowercase().chars().collect();
    let base = path.rfind('/').map_or(0, |i| path[..=i].chars().count());
    let mut qi = 0;
    let mut s: i64 = 0;
    let mut prev: Option<usize> = None;
    for (i, &c) in p.iter().enumerate() {
        if qi < q.len() && c == q[qi] {
            s += 10;
            if prev.is_some_and(|pi| pi + 1 == i) {
                s += 15;
            }
            if i == 0 || matches!(p[i - 1], '/' | '_' | '-' | '.' | ' ') {
                s += 8;
            }
            if i >= base {
                s += 6;
            }
            prev = Some(i);
            qi += 1;
        }
    }
    (qi == q.len()).then(|| s - (p.len() as i64) / 4)
}

/// The best `limit` of `files` for `query`, best first.
pub fn rank(query: &str, files: &[String], limit: usize) -> Vec<String> {
    let mut hits: Vec<(i64, &String)> = files
        .iter()
        .filter_map(|f| score(query, f).map(|s| (s, f)))
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    hits.into_iter()
        .take(limit)
        .map(|(_, f)| f.clone())
        .collect()
}

/// Expand a leading `~/` (or a lone `~`) with `home`.
pub fn expand_home(q: &str, home: Option<&Path>) -> String {
    match (q, home) {
        ("~", Some(h)) => format!("{}/", h.display()),
        (_, Some(h)) if q.starts_with("~/") => format!("{}/{}", h.display(), &q[2..]),
        _ => q.to_string(),
    }
}

/// Folder listing for a path-style query (`~/x`, `/x`, `./x`, `../x`): entries
/// of the folder part whose name starts with the rest. Folders end in `/`.
pub fn list_dir(query: &str, home: Option<&Path>, cwd: &Path) -> Vec<String> {
    let q = expand_home(query, home);
    let (dir, prefix) = match q.rfind('/') {
        Some(i) => (&q[..=i], &q[i + 1..]),
        None => ("", q.as_str()),
    };
    let base = if Path::new(dir).is_absolute() {
        PathBuf::from(dir)
    } else {
        cwd.join(dir)
    };
    let Ok(rd) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let want = prefix.to_lowercase();
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.to_lowercase().starts_with(&want) || (name.starts_with('.') && want.is_empty())
            {
                return None;
            }
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            Some(format!("{dir}{name}{}", if is_dir { "/" } else { "" }))
        })
        .collect();
    out.sort();
    out.truncate(MAX_RESULTS);
    out
}

/// True for queries that browse folders instead of searching the project.
pub fn is_path_query(q: &str) -> bool {
    q == "~"
        || q.starts_with("~/")
        || q.starts_with('/')
        || q.starts_with("./")
        || q.starts_with("../")
}

fn run_lines(program: &str, args: &[&str], dir: &Path) -> Option<Vec<String>> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    })
}

/// Plain recursive walk (last resort), skipping excluded and hidden folders.
pub fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(root.join(&rel)) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if EXCLUDED.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            let r = rel.join(&name);
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(r);
            } else {
                out.push(r.to_string_lossy().to_string());
            }
            if out.len() >= MAX_FILES {
                return out;
            }
        }
    }
    out
}

/// All project files under `root`, excluded folders removed, sorted.
pub fn list_files(root: &Path) -> Vec<String> {
    let mut files = run_lines("git", &["ls-files", "-co", "--exclude-standard"], root)
        .or_else(|| run_lines("rg", &["--files"], root))
        .unwrap_or_else(|| walk(root));
    files.retain(|f| !excluded(f));
    files.sort();
    files.dedup();
    files.truncate(MAX_FILES);
    files
}

#[derive(Debug, Default)]
struct Shared {
    files: Vec<String>,
    started: bool,
    done: bool,
}

/// The project file list, built once in the background.
#[derive(Clone, Debug, Default)]
pub struct FileIndex {
    shared: Arc<Mutex<Shared>>,
}

impl FileIndex {
    /// Start the background listing (once). `root` is the project folder.
    pub fn ensure_started(&self, root: impl FnOnce() -> PathBuf + Send + 'static) {
        {
            let Ok(mut s) = self.shared.lock() else {
                return;
            };
            if s.started {
                return;
            }
            s.started = true;
        }
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("bigbrain-files".into())
            .spawn(move || {
                let files = list_files(&root());
                if let Ok(mut s) = shared.lock() {
                    s.files = files;
                    s.done = true;
                }
            });
        if spawned.is_err()
            && let Ok(mut s) = self.shared.lock()
        {
            s.done = true;
        }
    }

    /// `(files so far, finished)`; a lock held by the worker reads as empty.
    pub fn snapshot(&self) -> (Vec<String>, bool) {
        match self.shared.try_lock() {
            Ok(s) => (s.files.clone(), s.done),
            Err(_) => (Vec::new(), false),
        }
    }

    /// Install a ready list (tests).
    pub fn set(&self, files: Vec<String>) {
        if let Ok(mut s) = self.shared.lock() {
            s.files = files;
            s.started = true;
            s.done = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_mention_under_the_cursor() {
        assert_eq!(
            active_mention("look at @src/ap", 15),
            Some((8, "src/ap".into()))
        );
        assert_eq!(active_mention("@a", 2), Some((0, "a".into())));
        assert_eq!(active_mention("mail me@x.com", 13), None);
        assert_eq!(active_mention("@a b", 4), None);
        assert_eq!(active_mention("no at", 5), None);
        assert_eq!(active_mention("héllo @é", 8), Some((6, "é".into())));
        assert_eq!(active_mention("@x", 99), Some((0, "x".into())));
    }

    #[test]
    fn insertion_quotes_spaces() {
        assert_eq!(insertion("src/app.rs"), "@src/app.rs");
        assert_eq!(insertion("my docs/a b.png"), "@\"my docs/a b.png\"");
    }

    #[test]
    fn exclusions_apply_to_any_component() {
        assert!(excluded("tui/target/debug/x"));
        assert!(excluded("a/node_modules/b.js"));
        assert!(excluded(".worktrees/reel/x.rs"));
        assert!(!excluded("tui/src/targets.rs"));
    }

    #[test]
    fn fuzzy_prefers_filename_and_consecutive_matches() {
        let files: Vec<String> = [
            "tui/src/app.rs",
            "docs/specs/apple-pie.md",
            "tui/src/approval.rs",
            "README.md",
        ]
        .map(String::from)
        .to_vec();
        let r = rank("app", &files, 10);
        assert_eq!(r[0], "tui/src/app.rs");
        assert!(rank("zzz", &files, 10).is_empty());
        assert_eq!(rank("tsa", &files, 10)[0], "tui/src/app.rs");
        assert_eq!(rank("", &files, 2).len(), 2);
        assert_eq!(rank("READ", &files, 5)[0], "README.md");
    }

    #[test]
    fn home_expansion_and_folder_listing() {
        let tmp = std::env::temp_dir().join(format!("bb-mention-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("sub")).unwrap();
        std::fs::write(tmp.join("sub/a b.txt"), "x").unwrap();
        std::fs::write(tmp.join("sub/zed.txt"), "x").unwrap();
        assert_eq!(
            expand_home("~/x", Some(&tmp)),
            format!("{}/x", tmp.display())
        );
        assert_eq!(expand_home("x", Some(&tmp)), "x");
        let l = list_dir("~/sub/", Some(&tmp), Path::new("/"));
        assert_eq!(l.len(), 2);
        assert!(l[0].ends_with("sub/a b.txt"));
        let l = list_dir("~/s", Some(&tmp), Path::new("/"));
        assert_eq!(l, vec![format!("{}/sub/", tmp.display())]);
        assert!(is_path_query("~/x") && is_path_query("/x") && !is_path_query("src"));
        let w = walk(&tmp);
        assert_eq!(w.len(), 2);
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn index_is_built_off_thread_and_excludes() {
        let tmp = std::env::temp_dir().join(format!("bb-index-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("target")).unwrap();
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::write(tmp.join("target/junk"), "x").unwrap();
        std::fs::write(tmp.join("src/main.rs"), "x").unwrap();
        let idx = FileIndex::default();
        let t = tmp.clone();
        idx.ensure_started(move || t);
        for _ in 0..200 {
            if idx.snapshot().1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (files, done) = idx.snapshot();
        assert!(done);
        assert_eq!(files, vec!["src/main.rs".to_string()]);
        std::fs::remove_dir_all(&tmp).ok();
    }
}
