//! Copy text to the system clipboard with `pbcopy` (macOS) or `wl-copy` /
//! `xclip` (Linux). The write runs on a worker thread so the UI never waits.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The first of `names` found as a file in one of `dirs`.
pub fn find_tool(names: &[&str], dirs: &[PathBuf]) -> Option<(String, PathBuf)> {
    names.iter().find_map(|n| {
        dirs.iter()
            .map(|d| d.join(n))
            .find(|p| p.is_file())
            .map(|p| ((*n).to_string(), p))
    })
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

fn args_for(tool: &str) -> &'static [&'static str] {
    if tool == "xclip" {
        &["-selection", "clipboard"]
    } else {
        &[]
    }
}

/// Copy `text`. Ok(tool name) when a tool was found and started; the actual
/// write finishes in the background. Err(notice) when there is no tool.
pub fn copy(text: &str) -> Result<String, String> {
    copy_with(text, &path_dirs())
}

pub fn copy_with(text: &str, dirs: &[PathBuf]) -> Result<String, String> {
    let names: &[&str] = if cfg!(target_os = "macos") {
        &["pbcopy"]
    } else {
        &["wl-copy", "xclip"]
    };
    let (name, path) = find_tool(names, dirs)
        .ok_or_else(|| format!("no clipboard tool ({})", names.join(" or ")))?;
    let text = text.to_string();
    let p: &Path = &path;
    let mut child = Command::new(p)
        .args(args_for(&name))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot run {name}: {e}"))?;
    let mut stdin = child.stdin.take();
    let _ = std::thread::Builder::new()
        .name("bigbrain-copy".into())
        .spawn(move || {
            if let Some(mut s) = stdin.take() {
                let _ = s.write_all(text.as_bytes());
            }
            let _ = child.wait();
        });
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tool_is_a_notice_not_a_crash() {
        let e = copy_with("x", &[]).unwrap_err();
        assert!(e.starts_with("no clipboard tool"));
    }

    #[test]
    fn finds_a_tool_by_name_in_the_given_dirs() {
        let d = std::env::temp_dir().join(format!("bb-clip-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("wl-copy"), "").unwrap();
        let (n, p) = find_tool(&["pbcopy", "wl-copy"], std::slice::from_ref(&d)).unwrap();
        assert_eq!(n, "wl-copy");
        assert!(p.ends_with("wl-copy"));
        std::fs::remove_dir_all(&d).ok();
    }
}
