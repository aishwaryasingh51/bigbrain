//! Pure picker logic: pairs, selection, confirm flow and the choice JSON.
//! Nothing here touches a terminal, so all of it is unit-testable.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::{Deserialize, Deserializer, Serialize};

/// Accept `null` where a string is expected (treated as empty).
fn null_str<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// One Opus+Neon pair as the launcher lists it (see the spec's pairs JSON).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Pair {
    #[serde(deserialize_with = "null_str", default)]
    pub opus: String,
    #[serde(default)]
    pub neon: Option<String>,
    #[serde(deserialize_with = "null_str", default)]
    pub kind: String,
    #[serde(deserialize_with = "null_str", default)]
    pub space: String,
    #[serde(deserialize_with = "null_str", default)]
    pub tab: String,
    #[serde(deserialize_with = "null_str", default)]
    pub cwd: String,
    #[serde(deserialize_with = "null_str", default)]
    pub state: String,
    #[serde(default)]
    pub idle_secs: Option<f64>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub broken: bool,
}

/// Live state of a pair; anything unrecognised is `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    Working,
    Blocked,
    Idle,
    Done,
    Unknown,
}

impl Pair {
    pub fn is_tui(&self) -> bool {
        self.kind == "tui"
    }

    pub fn live_state(&self) -> LiveState {
        match self.state.as_str() {
            "working" => LiveState::Working,
            "blocked" => LiveState::Blocked,
            "idle" => LiveState::Idle,
            "done" => LiveState::Done,
            _ => LiveState::Unknown,
        }
    }

    /// Cwd or space unknown: such a pair is never used for pre-selection.
    fn locatable(&self) -> bool {
        !self.cwd.is_empty() && self.cwd != "?" && !self.space.is_empty() && self.space != "?"
    }
}

/// Parse the pairs file / `--list-json` output. Entries without an Opus id are dropped.
pub fn parse_pairs(text: &str) -> Result<Vec<Pair>, String> {
    let mut v: Vec<Pair> =
        serde_json::from_str(text).map_err(|e| format!("bad pairs JSON: {e}"))?;
    v.retain(|p| !p.opus.is_empty());
    Ok(v)
}

/// What the picker tells the launcher (the only thing written to `--pick-out`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Choice {
    Attach { opus: String },
    New,
    Close { opus: String },
    Quit,
}

impl Choice {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| r#"{"action":"quit"}"#.to_string())
    }
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// Index to select first: the first live pair whose space AND cwd equal the
/// launching terminal's, else the most recently active live pair (the list is
/// newest first), else the "new" row (index `pairs.len()`). Broken rows never.
pub fn preselect(pairs: &[Pair], space: &str, cwd: &str) -> usize {
    let known = !space.is_empty() && space != "?" && !cwd.is_empty() && cwd != "?";
    if known
        && let Some(i) = pairs
            .iter()
            .position(|p| !p.broken && p.locatable() && p.space == space && same_path(&p.cwd, cwd))
    {
        return i;
    }
    pairs.iter().position(|p| !p.broken).unwrap_or(pairs.len())
}

pub struct PickerState {
    pub pairs: Vec<Pair>,
    /// Index into the rows: pairs first, then the "new" row at `pairs.len()`.
    pub selected: usize,
    /// Opus id of the pair the close dialog is asking about.
    pub confirm: Option<String>,
    /// One-line hint (for example a broken row's Enter).
    pub flash: Option<String>,
    pub refresh_failed: bool,
    pub choice: Option<Choice>,
    space: String,
    cwd: String,
}

impl PickerState {
    pub fn new(pairs: Vec<Pair>, space: &str, cwd: &str) -> Self {
        let selected = preselect(&pairs, space, cwd);
        Self {
            pairs,
            selected,
            confirm: None,
            flash: None,
            refresh_failed: false,
            choice: None,
            space: space.to_string(),
            cwd: cwd.to_string(),
        }
    }

    /// Number of rows including the "new" row.
    pub fn rows(&self) -> usize {
        self.pairs.len() + 1
    }

    pub fn new_row(&self) -> usize {
        self.pairs.len()
    }

    pub fn selected_pair(&self) -> Option<&Pair> {
        self.pairs.get(self.selected)
    }

    pub fn confirm_pair(&self) -> Option<&Pair> {
        let id = self.confirm.as_deref()?;
        self.pairs.iter().find(|p| p.opus == id)
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.rows() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        self.flash = None;
    }

    /// Enter / click on the selected row.
    pub fn activate(&mut self) {
        match self.pairs.get(self.selected) {
            None => self.choice = Some(Choice::New),
            Some(p) if p.broken => self.flash = Some("broken: press x to close".into()),
            Some(p) => {
                self.choice = Some(Choice::Attach {
                    opus: p.opus.clone(),
                })
            }
        }
    }

    /// Ask to close row `idx` (opens the confirm dialog). The new row cannot be closed.
    pub fn request_close(&mut self, idx: usize) {
        if let Some(p) = self.pairs.get(idx) {
            self.confirm = Some(p.opus.clone());
            self.flash = None;
        }
    }

    /// A left click on row `idx`; `on_close` when it landed on the close button.
    pub fn on_click(&mut self, idx: usize, on_close: bool) {
        if self.confirm.is_some() || idx >= self.rows() {
            return;
        }
        self.flash = None;
        if on_close && idx < self.pairs.len() {
            self.request_close(idx);
        } else if idx == self.selected {
            self.activate();
        } else {
            self.selected = idx;
        }
    }

    /// Confirm the close dialog (Close button or Enter/y).
    pub fn confirm_accept(&mut self) {
        if let Some(opus) = self.confirm.take() {
            self.choice = Some(Choice::Close { opus });
        }
    }

    pub fn confirm_cancel(&mut self) {
        self.confirm = None;
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.choice = Some(Choice::Quit);
            return;
        }
        if self.confirm.is_some() {
            match key.code {
                KeyCode::Enter | KeyCode::Char('y' | 'Y') => self.confirm_accept(),
                KeyCode::Esc | KeyCode::Char('n' | 'N' | 'q') => self.confirm_cancel(),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::Enter => self.activate(),
            KeyCode::Char('n') => self.choice = Some(Choice::New),
            KeyCode::Char('x') | KeyCode::Delete => self.request_close(self.selected),
            KeyCode::Char('q') | KeyCode::Esc => self.choice = Some(Choice::Quit),
            _ => {}
        }
    }

    /// Replace the list after a refresh. The selection follows its pair; if that
    /// pair is gone it is re-chosen by the pre-selection rules. A pending close
    /// dialog for a vanished pair is cancelled.
    pub fn set_pairs(&mut self, pairs: Vec<Pair>) {
        let was_new = self.selected >= self.pairs.len();
        let followed = self.selected_pair().map(|p| p.opus.clone());
        self.pairs = pairs;
        if self.confirm_pair().is_none() {
            self.confirm = None;
        }
        self.selected = match followed {
            Some(id) => match self.pairs.iter().position(|p| p.opus == id) {
                Some(i) => i,
                None => preselect(&self.pairs, &self.space, &self.cwd),
            },
            None if was_new && self.pairs.iter().any(|p| !p.broken) => self.new_row(),
            None => preselect(&self.pairs, &self.space, &self.cwd),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;

    fn pair(opus: &str, space: &str, cwd: &str) -> Pair {
        Pair {
            opus: opus.into(),
            neon: Some(format!("n-{opus}")),
            kind: "tui".into(),
            space: space.into(),
            tab: "bb".into(),
            cwd: cwd.into(),
            state: "idle".into(),
            idle_secs: Some(60.0),
            ..Pair::default()
        }
    }

    fn broken(opus: &str) -> Pair {
        Pair {
            broken: true,
            neon: None,
            ..pair(opus, "s", "/x")
        }
    }

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn preselect_prefers_matching_space_and_cwd() {
        let ps = vec![
            pair("a", "other", "/p"),
            pair("b", "work", "/q"),
            pair("c", "work", "/p"),
        ];
        assert_eq!(preselect(&ps, "work", "/p"), 2);
        assert_eq!(preselect(&ps, "work", "/p/"), 2);
    }

    #[test]
    fn preselect_needs_both_space_and_cwd() {
        let ps = vec![pair("a", "other", "/p"), pair("b", "work", "/q")];
        // No pair matches both, so the most recent (first) live pair wins.
        assert_eq!(preselect(&ps, "work", "/p"), 0);
    }

    #[test]
    fn preselect_skips_broken_and_unknown_cwd() {
        let mut unknown = pair("a", "work", "?");
        unknown.cwd = "?".into();
        let ps = vec![broken("z"), unknown, pair("b", "work", "/p")];
        assert_eq!(
            preselect(&ps, "work", "?"),
            1,
            "falls back to most recent live"
        );
        assert_eq!(preselect(&ps, "work", "/p"), 2);
    }

    #[test]
    fn preselect_new_row_only_without_live_pairs() {
        assert_eq!(preselect(&[], "s", "/p"), 0);
        assert_eq!(preselect(&[broken("z")], "s", "/p"), 1);
        assert_eq!(preselect(&[pair("a", "s", "/p")], "x", "/y"), 0);
    }

    #[test]
    fn navigation_wraps_both_ways() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a"), pair("b", "s", "/b")], "", "");
        assert_eq!(st.selected, 0);
        st.on_key(key(KeyCode::Up));
        assert_eq!(st.selected, 2, "up from first wraps to the new row");
        st.on_key(key(KeyCode::Down));
        assert_eq!(st.selected, 0);
        st.on_key(key(KeyCode::Char('j')));
        st.on_key(key(KeyCode::Char('k')));
        assert_eq!(st.selected, 0);
    }

    #[test]
    fn enter_attaches_live_and_new_row_starts_new() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a")], "", "");
        st.on_key(key(KeyCode::Enter));
        assert_eq!(st.choice, Some(Choice::Attach { opus: "a".into() }));
        let mut st = PickerState::new(vec![pair("a", "s", "/a")], "", "");
        st.on_key(key(KeyCode::Down));
        st.on_key(key(KeyCode::Enter));
        assert_eq!(st.choice, Some(Choice::New));
        let mut st = PickerState::new(vec![pair("a", "s", "/a")], "", "");
        st.on_key(key(KeyCode::Char('n')));
        assert_eq!(st.choice, Some(Choice::New));
    }

    #[test]
    fn broken_rows_cannot_attach() {
        let mut st = PickerState::new(vec![broken("z")], "", "");
        st.selected = 0;
        st.on_key(key(KeyCode::Enter));
        assert_eq!(st.choice, None);
        assert!(st.flash.as_deref().unwrap().contains("press x"));
        st.on_click(0, false);
        assert_eq!(
            st.choice, None,
            "second click on the selected broken row neither"
        );
        st.on_key(key(KeyCode::Char('x')));
        assert_eq!(st.confirm.as_deref(), Some("z"), "but it can be closed");
    }

    #[test]
    fn confirm_cancel_then_confirm() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a")], "", "");
        st.on_key(key(KeyCode::Char('x')));
        assert_eq!(st.confirm.as_deref(), Some("a"));
        st.on_key(key(KeyCode::Esc));
        assert!(
            st.confirm.is_none() && st.choice.is_none(),
            "cancel does nothing"
        );
        st.on_key(key(KeyCode::Delete));
        st.on_key(key(KeyCode::Enter));
        assert_eq!(st.choice, Some(Choice::Close { opus: "a".into() }));
    }

    #[test]
    fn new_row_cannot_be_closed() {
        let mut st = PickerState::new(vec![], "", "");
        st.on_key(key(KeyCode::Char('x')));
        assert!(st.confirm.is_none());
    }

    #[test]
    fn quit_keys_and_ctrl_c() {
        for k in [key(KeyCode::Char('q')), key(KeyCode::Esc)] {
            let mut st = PickerState::new(vec![pair("a", "s", "/a")], "", "");
            st.on_key(k);
            assert_eq!(st.choice, Some(Choice::Quit));
        }
        let mut st = PickerState::new(vec![pair("a", "s", "/a")], "", "");
        st.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(st.choice, Some(Choice::Quit));
    }

    #[test]
    fn last_pair_closed_leaves_only_new_row_preselected() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a")], "s", "/a");
        st.set_pairs(vec![]);
        assert_eq!(st.rows(), 1);
        assert_eq!(st.selected, st.new_row());
        st.on_key(key(KeyCode::Char('q')));
        assert_eq!(st.choice, Some(Choice::Quit));
        // A fresh picker over only the new row (plus broken) also starts on "new".
        let st = PickerState::new(vec![broken("z")], "s", "/a");
        assert_eq!(st.selected, 1);
    }

    #[test]
    fn click_close_button_opens_confirm_without_selecting_or_attaching() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a"), pair("b", "s", "/b")], "", "");
        assert_eq!(st.selected, 0);
        st.on_click(1, true);
        assert_eq!(st.confirm.as_deref(), Some("b"));
        assert_eq!(st.selected, 0, "not selected");
        assert_eq!(st.choice, None, "not attached");
    }

    #[test]
    fn click_selects_then_activates() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a"), pair("b", "s", "/b")], "", "");
        st.on_click(1, false);
        assert_eq!((st.selected, st.choice.clone()), (1, None));
        st.on_click(1, false);
        assert_eq!(st.choice, Some(Choice::Attach { opus: "b".into() }));
    }

    #[test]
    fn refresh_follows_selection_and_cancels_stale_confirm() {
        let mut st = PickerState::new(vec![pair("a", "s", "/a"), pair("b", "s", "/b")], "", "");
        st.selected = 1;
        st.set_pairs(vec![pair("c", "s", "/c"), pair("b", "s", "/b")]);
        assert_eq!(st.selected, 1, "still on b");
        st.request_close(1);
        st.set_pairs(vec![pair("c", "s", "/c")]);
        assert!(st.confirm.is_none(), "b vanished, dialog cancelled");
        assert_eq!(st.selected, 0);
    }

    #[test]
    fn choice_json() {
        assert_eq!(Choice::New.to_json(), r#"{"action":"new"}"#);
        assert_eq!(Choice::Quit.to_json(), r#"{"action":"quit"}"#);
        assert_eq!(
            Choice::Attach { opus: "t1".into() }.to_json(),
            r#"{"action":"attach","opus":"t1"}"#
        );
        assert_eq!(
            Choice::Close { opus: "t1".into() }.to_json(),
            r#"{"action":"close","opus":"t1"}"#
        );
    }

    #[test]
    fn parse_pairs_tolerates_nulls_extras_and_unknown_state() {
        let ps = parse_pairs(
            r#"[{"opus":"o1","neon":null,"kind":"panes","space":null,"tab":"t","cwd":"/a",
                "state":"weird","idle_secs":null,"session":null,"broken":true,"extra":1},{"opus":""}]"#,
        )
        .unwrap();
        assert_eq!(ps.len(), 1);
        assert!(ps[0].broken && ps[0].neon.is_none() && ps[0].space.is_empty());
        assert_eq!(ps[0].live_state(), LiveState::Unknown);
    }

    #[test]
    fn parse_pairs_rejects_garbage() {
        assert!(parse_pairs("not json").is_err());
        assert!(parse_pairs("").is_err());
        assert!(parse_pairs(r#"{"opus":"x"}"#).is_err());
    }
}
