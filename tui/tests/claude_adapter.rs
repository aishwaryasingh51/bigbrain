use bigbrain_tui::brain::Pool;
use bigbrain_tui::telemetry::claude::{
    STALE_MS, find_latest_in, find_opus_transcript_in, handle_hook_in, parse_iso_ms, retarget,
    settings_json, spawn_transcript, spawn_transcript_with, transcript_events,
};
use bigbrain_tui::telemetry::{DebugTap, Envelope, Event, Half, parse_line};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

fn fx(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/claude")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

fn hook(name: &str, dir: &Path, partner: Option<&str>) -> Vec<Event> {
    handle_hook_in(&fx(name), "s1", dir, partner)
}

#[test]
fn user_prompt_redacts_secrets() {
    let d = tempfile::tempdir().unwrap();
    let ev = hook("user_prompt.json", d.path(), Some("neon-7"));
    assert!(ev.contains(&Event::Working { half: Half::Opus }));
    let gist = ev.iter().find_map(|e| match e {
        Event::UserPrompt { gist } => Some(gist.clone()),
        _ => None,
    });
    let gist = gist.expect("user prompt");
    assert!(gist.contains("token=[redacted]"), "{gist}");
    assert!(!gist.contains("abc123"));
}

#[test]
fn partner_prompt_needs_matching_id() {
    let d = tempfile::tempdir().unwrap();
    let ev = hook("partner_prompt.json", d.path(), Some("neon-7"));
    let gist = ev.iter().find_map(|e| match e {
        Event::PartnerMsg {
            from: Half::Neon,
            to: Half::Opus,
            gist,
        } => Some(gist.clone()),
        _ => None,
    });
    let gist = gist.expect("partner msg");
    assert!(
        gist.contains("review the plan") && !gist.contains("sk-abc"),
        "{gist}"
    );
    // Wrong id and unset id: a relayed message is never the user's prompt.
    for p in [Some("someone-else"), None, Some("")] {
        let ev = hook("partner_prompt.json", d.path(), p);
        assert!(
            !ev.iter().any(|e| matches!(e, Event::UserPrompt { .. })),
            "{p:?}"
        );
        assert!(
            !ev.iter().any(|e| matches!(e, Event::PartnerMsg { .. })),
            "{p:?}"
        );
    }
}

fn status(ev: &[Event]) -> String {
    ev.iter()
        .find_map(|e| match e {
            Event::HalfStatus { line, .. } => Some(line.clone()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn tool_lines_are_short_and_safe() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(
        status(&hook("pre_edit.json", d.path(), None)),
        "editing app.rs"
    );
    let bash = status(&hook("pre_bash.json", d.path(), None));
    assert_eq!(bash, "running cargo test");
    assert!(!bash.contains("hunter2") && !bash.contains("secret"));
}

#[test]
fn foreground_agent_starts_and_ends() {
    let d = tempfile::tempdir().unwrap();
    let ev = hook("pre_agent.json", d.path(), None);
    assert!(ev.contains(&Event::LimbStart {
        id: "toolu_agent1".into(),
        half: Half::Opus,
        pool: Pool::Claude,
        model: "haiku".into(),
        job: "Find API endpoints".into(),
    }));
    let ev = hook("post_agent.json", d.path(), None);
    assert!(ev.contains(&Event::LimbEnd {
        id: "toolu_agent1".into(),
        ok: true
    }));
}

#[test]
fn background_agent_ends_on_subagent_stop() {
    let d = tempfile::tempdir().unwrap();
    assert!(
        hook("pre_agent_bg.json", d.path(), None)
            .iter()
            .any(|e| matches!(e, Event::LimbStart { .. }))
    );
    let post = hook("post_agent_bg.json", d.path(), None);
    assert!(!post.iter().any(|e| matches!(e, Event::LimbEnd { .. })));
    let stop = hook("subagent_stop.json", d.path(), None);
    assert_eq!(
        stop,
        vec![Event::LimbEnd {
            id: "toolu_bg1".into(),
            ok: true
        }]
    );
}

#[test]
fn approval_cycle_and_stop() {
    let d = tempfile::tempdir().unwrap();
    let ev = hook("notification_permission.json", d.path(), None);
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::ApprovalNeeded {
            half: Half::Opus,
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::Blocked {
            half: Half::Opus,
            ..
        }
    )));
    assert!(hook("notification_idle.json", d.path(), None).is_empty());
    for f in ["pre_edit.json", "stop.json"] {
        assert!(
            hook(f, d.path(), None).contains(&Event::ApprovalCleared { half: Half::Opus }),
            "{f}"
        );
    }
    assert!(hook("stop.json", d.path(), None).contains(&Event::Idle { half: Half::Opus }));
}

#[test]
fn malformed_and_unknown_input_is_empty() {
    let d = tempfile::tempdir().unwrap();
    for bad in [
        "",
        "not json",
        "{}",
        "[1,2]",
        r#"{"hook_event_name":"Weird"}"#,
        r#"{"hook_event_name":"PreToolUse"}"#,
    ] {
        assert!(
            handle_hook_in(bad, "s1", d.path(), None).is_empty(),
            "{bad}"
        );
    }
}

#[test]
fn settings_cover_all_events() {
    let v = settings_json(Path::new("/opt/bb tui"), "sess-1");
    let hooks = v["hooks"].as_object().unwrap();
    for ev in [
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "SubagentStop",
        "Notification",
        "Stop",
    ] {
        let cmd = hooks[ev][0]["hooks"][0]["command"].as_str().unwrap();
        assert_eq!(cmd, "'/opt/bb tui' hook 'sess-1'");
    }
}

#[test]
fn transcript_maps_like_hooks() {
    let evs = transcript_events(&fx("transcript.jsonl"), None);
    let kinds: Vec<&Event> = evs.iter().map(|e| &e.event).collect();
    assert!(kinds.contains(&&Event::UserPrompt {
        gist: "hello there".into()
    }));
    assert!(
        kinds
            .iter()
            .any(|e| matches!(e, Event::HalfStatus { line, .. } if line == "reading SPEC.md"))
    );
    assert!(kinds.contains(&&Event::LimbEnd {
        id: "toolu_a1".into(),
        ok: true
    }));
    assert!(
        !kinds
            .iter()
            .any(|e| matches!(e, Event::HalfStatus { line, .. } if line.contains("ls"))),
        "sidechain skipped"
    );
    assert!(kinds.contains(&&Event::Idle { half: Half::Opus }));
    assert_eq!(
        evs[0].ts_ms,
        parse_iso_ms("2026-12-07T10:00:00.000Z").unwrap()
    );
    assert_eq!(parse_iso_ms("1970-01-02T00:00:00.500Z"), Some(86_400_500));
}

#[test]
fn transcript_degrades_after_twenty_garbage_lines() {
    let text = "garbage\n".repeat(45);
    let evs = transcript_events(&text, None);
    assert_eq!(evs.len(), 1);
    assert!(matches!(
        &evs[0].event,
        Event::TelemetryDegraded {
            half: Half::Opus,
            ..
        }
    ));
}

#[test]
fn tailer_starts_at_end_and_follows() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("t.jsonl");
    std::fs::write(&p, fx("transcript.jsonl")).unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<Envelope>();
    spawn_transcript(p.clone(), tx).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(rx.try_recv().is_err(), "no replay");
    let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
    writeln!(f, r#"{{"type":"user","message":{{"content":"live one"}}}}"#).unwrap();
    let got = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(got.event, Event::Working { half: Half::Opus });
}

#[test]
fn find_latest_prefers_hinted_project() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("-work-proj");
    let b = d.path().join("-other");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("old.jsonl"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(b.join("new.jsonl"), "x").unwrap();
    assert_eq!(
        find_latest_in(d.path(), Some(Path::new("/work/proj"))),
        Some(a.join("old.jsonl"))
    );
    assert_eq!(find_latest_in(d.path(), None), Some(b.join("new.jsonl")));
    assert_eq!(
        find_latest_in(d.path(), Some(Path::new("/nope"))),
        Some(b.join("new.jsonl"))
    );
}

#[test]
fn hook_subcommand_is_silent_and_spools() {
    let d = tempfile::tempdir().unwrap();
    let exe = env!("CARGO_BIN_EXE_bigbrain-tui");
    let mut child = Command::new(exe)
        .args(["hook", "t1"])
        .env("BIGBRAIN_SPOOL_DIR", d.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(fx("pre_edit.json").as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "stdout must stay empty");
    let spool = std::fs::read_to_string(d.path().join("t1.jsonl")).unwrap();
    assert!(
        spool
            .lines()
            .filter_map(parse_line)
            .any(|e| matches!(e.event, Event::HalfStatus { .. }))
    );

    // Garbage still exits 0 with no output.
    let mut child = Command::new(exe)
        .args(["hook", "t1"])
        .env("BIGBRAIN_SPOOL_DIR", d.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"\xff\xfe nonsense")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && out.stdout.is_empty());
}

fn prompts(lines: &[&str], partner: Option<&str>) -> Vec<Event> {
    transcript_events(&lines.join("\n"), partner)
        .into_iter()
        .map(|e| e.event)
        .filter(|e| matches!(e, Event::UserPrompt { .. } | Event::PartnerMsg { .. }))
        .collect()
}

#[test]
fn transcript_skips_non_typed_user_lines() {
    let skipped = [
        r#"{"type":"user","isMeta":true,"message":{"content":"plain but meta"}}"#,
        r#"{"type":"user","isCompactSummary":true,"message":{"content":"summary text"}}"#,
        r#"{"type":"user","isSidechain":true,"message":{"content":"sidechain text"}}"#,
        r#"{"type":"user","message":{"content":"[Image: original 10x10, displayed at 5x5]"}}"#,
        r#"{"type":"user","message":{"content":"<system-reminder>x</system-reminder>"}}"#,
        r#"{"type":"user","message":{"content":"<command-name>/foo</command-name>"}}"#,
        r#"{"type":"user","message":{"content":"<local-command-stdout>x</local-command-stdout>"}}"#,
        r#"{"type":"user","message":{"content":"<task-notification>done</task-notification>"}}"#,
        r#"{"type":"user","message":{"content":"Caveat: messages below were generated"}}"#,
        r#"{"type":"user","message":{"content":"[Request interrupted by user]"}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"x","content":"ok"}]}}"#,
        r#"{"type":"user","message":{"content":[{"type":"image","source":{}}]}}"#,
    ];
    for l in skipped {
        assert!(prompts(&[l], None).is_empty(), "{l}");
    }
}

#[test]
fn transcript_mixed_image_note_and_text_uses_real_text() {
    let l = r#"{"type":"user","message":{"content":[{"type":"text","text":"[Image: original 1x1]"},{"type":"image","source":{}},{"type":"text","text":"look at this"},{"type":"text","text":"second"}]}}"#;
    assert_eq!(
        prompts(&[l], None),
        vec![Event::UserPrompt {
            gist: "look at this".into()
        }]
    );
}

#[test]
fn partner_tag_quoted_and_unquoted_need_discovered_id() {
    for tag in [
        r#"<hc from=\"tNEON\">hello from neon</hc>"#,
        r#"<hc from=tNEON>hello from neon</hc>"#,
    ] {
        let l = format!(r#"{{"type":"user","message":{{"content":"{tag}"}}}}"#);
        let got = prompts(&[&l], Some("tNEON"));
        assert_eq!(
            got,
            vec![Event::PartnerMsg {
                from: Half::Neon,
                to: Half::Opus,
                gist: "hello from neon".into()
            }],
            "{tag}"
        );
        assert!(
            !prompts(&[&l], Some("tOTHER"))
                .iter()
                .any(|e| matches!(e, Event::UserPrompt { .. }))
        );
    }
}

#[test]
fn partner_gist_is_capped_at_sixty_chars() {
    let body = "word ".repeat(40);
    let l = format!(r#"{{"type":"user","message":{{"content":"<hc from=\"t1\">{body}</hc>"}}}}"#);
    match &prompts(&[&l], Some("t1"))[0] {
        Event::PartnerMsg { gist, .. } => assert!(gist.chars().count() <= 60, "{gist}"),
        e => panic!("{e:?}"),
    }
}

#[test]
fn live_tailer_emits_partner_msg_with_passed_id() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("t.jsonl");
    std::fs::write(&p, "").unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<Envelope>();
    spawn_transcript_with(p.clone(), tx, Some("tNEON".into()), None).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
    writeln!(
        f,
        r#"{{"type":"user","message":{{"content":"<hc from=\"tNEON\">hello from neon</hc>"}}}}"#
    )
    .unwrap();
    let mut found = false;
    while let Ok(env) = rx.recv_timeout(Duration::from_secs(3)) {
        if let Event::PartnerMsg { from, to, gist } = env.event {
            assert_eq!((from, to), (Half::Neon, Half::Opus));
            assert!(gist.starts_with("hello from neon"), "{gist}");
            found = true;
            break;
        }
    }
    assert!(found, "no PartnerMsg");
}

#[test]
fn queued_mid_turn_partner_message_becomes_partner_msg() {
    // Real shape: an `attachment` line of type `queued_command` with the text in `prompt`.
    let line = r#"{"type":"attachment","attachment":{"type":"queued_command","prompt":"<hc from=\"t5g\">spark test reply</hc>"}}"#;
    let evs = transcript_events(line, Some("t5g"));
    assert!(evs.iter().any(|e| matches!(
        &e.event,
        Event::PartnerMsg { from: Half::Neon, to: Half::Opus, gist } if gist == "spark test reply"
    )));
    // The enqueue bookkeeping line alone must not double-count.
    let enq =
        r#"{"type":"queue-operation","operation":"enqueue","content":"<hc from=\"t5g\">x</hc>"}"#;
    assert!(transcript_events(enq, Some("t5g")).is_empty());
    // A system-injected queued note is not a prompt.
    let sys = r#"{"type":"attachment","attachment":{"type":"queued_command","prompt":"<task-notification>done</task-notification>"}}"#;
    assert!(transcript_events(sys, Some("t5g")).is_empty());
}

#[test]
fn opus_transcript_ignores_subdirs_and_sidechain_files() {
    let d = tempfile::tempdir().unwrap();
    let proj = d.path().join("-work-me");
    let sub = proj.join("abc/subagents");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(proj.join("main.jsonl"), "{\"type\":\"user\"}\n").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(proj.join("helper.jsonl"), "{\"isSidechain\":true}\n").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(sub.join("agent-1.jsonl"), "{\"isSidechain\":true}\n").unwrap();
    let (dir, p) = find_opus_transcript_in(d.path(), Path::new("/work/me")).unwrap();
    assert_eq!(dir, proj);
    assert_eq!(p, proj.join("main.jsonl"));
    // A cwd with no project dir must not fall back to some other project.
    assert!(find_opus_transcript_in(d.path(), Path::new("/nope")).is_none());
}

#[test]
fn retarget_only_after_current_goes_stale() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.jsonl");
    let b = d.path().join("b.jsonl");
    std::fs::write(&a, "x").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&b, "x").unwrap();
    let now = std::time::SystemTime::now();
    assert_eq!(
        retarget(d.path(), &a, now),
        None,
        "fresh file keeps the lock"
    );
    let later = now + Duration::from_millis(STALE_MS + 1000);
    assert_eq!(retarget(d.path(), &a, later), Some(b.clone()));
    assert_eq!(retarget(d.path(), &b, later), None, "already the newest");
}

#[test]
fn debug_tap_writes_0600_json_lines() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let t = DebugTap::open_in(d.path(), "s9").unwrap();
    t.envelope(&Envelope {
        ts_ms: 5,
        event: Event::Working { half: Half::Opus },
    });
    t.note(
        "claude_transcript",
        serde_json::json!({"transcript":"p/x.jsonl"}),
    );
    let f = d.path().join("s9.tap.jsonl");
    assert_eq!(
        std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let text = std::fs::read_to_string(&f).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("\"working\"") && text.contains("claude_transcript"));
}

fn assistant_line(model: &str, input: u64, cache_read: u64, cache_new: u64) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-12-07T20:24:50.973Z","message":{{"model":"{model}","content":[],"usage":{{"input_tokens":{input},"cache_read_input_tokens":{cache_read},"cache_creation_input_tokens":{cache_new},"output_tokens":9}}}}}}"#
    )
}

fn contexts(evs: &[Envelope]) -> Vec<u8> {
    evs.iter()
        .filter_map(|e| match e.event {
            Event::Context {
                half: Half::Opus,
                used_pct,
            } => Some(used_pct),
            _ => None,
        })
        .collect()
}

#[test]
fn context_percent_uses_input_plus_cache_against_the_window() {
    // 200k window by default.
    let t = assistant_line("claude-sonnet-5-5", 10, 40_000, 10_000);
    assert_eq!(contexts(&transcript_events(&t, None)), [25]);
    // [1m] models get a 1M window.
    let t = assistant_line("claude-opus-5-5[1m]", 10, 200_000, 60_000);
    assert_eq!(contexts(&transcript_events(&t, None)), [26]);
    // Already past 200k means the window is 1M.
    let t = assistant_line("claude-opus-5-5", 0, 260_000, 0);
    assert_eq!(contexts(&transcript_events(&t, None)), [26]);
    // Repeats are not re-emitted; synthetic and usage-less lines are ignored.
    let t = [
        assistant_line("claude-sonnet-5-5", 0, 20_000, 0),
        assistant_line("claude-sonnet-5-5", 0, 20_000, 0),
        assistant_line("<synthetic>", 0, 90_000, 0),
        r#"{"type":"assistant","message":{"content":[]}}"#.to_string(),
    ]
    .join("\n");
    assert_eq!(contexts(&transcript_events(&t, None)), [10]);
}

const NOW: u64 = 1_795_717_004_811 + 60_000;

fn usage_json(updated: &str, stale_flag: bool, resets: &str) -> String {
    format!(
        r#"{{"id":"claude","limits":[{{"label":"Session (5-hour)","title":"Session","percent":0.9,"resetsAt":"{resets}"}},{{"label":"Weekly (7-day)","title":"Weekly","percent":0.27,"resetsAt":"{resets}"}}],"limitsStale":{stale_flag},"limitsFetchedAt":1795717004811,"updatedAt":"{updated}"}}"#
    )
}

fn quota_of(env: Option<Envelope>) -> (Option<u8>, bool) {
    match env.unwrap().event {
        Event::Quota {
            pool: Pool::Claude,
            remaining_pct,
            stale,
            ..
        } => (remaining_pct, stale),
        other => panic!("not a claude quota: {other:?}"),
    }
}

#[test]
fn usage_file_gives_weekly_remaining_when_fresh() {
    use bigbrain_tui::telemetry::claude::parse_usage;
    let fresh = usage_json("2026-11-26T18:16:44.811Z", false, "2026-12-02T06:59:59Z");
    let mtime = Some(NOW - 1000);
    assert_eq!(quota_of(parse_usage(&fresh, mtime, NOW)), (Some(73), false));
}

#[test]
fn usage_file_is_stale_by_mtime_timestamp_flag_or_reset() {
    use bigbrain_tui::telemetry::claude::parse_usage;
    let six_h = 6 * 3600 * 1000;
    let fresh = usage_json("2026-11-26T18:16:44.811Z", false, "2026-12-02T06:59:59Z");
    let old_mtime = Some(NOW - six_h - 1);
    assert_eq!(quota_of(parse_usage(&fresh, old_mtime, NOW)), (None, true));
    assert_eq!(quota_of(parse_usage(&fresh, None, NOW)), (None, true));
    let old_ts = usage_json("2026-11-26T08:00:00Z", false, "2026-12-02T06:59:59Z");
    assert_eq!(quota_of(parse_usage(&old_ts, Some(NOW), NOW)), (None, true));
    let flagged = usage_json("2026-11-26T18:16:44.811Z", true, "2026-12-02T06:59:59Z");
    assert_eq!(
        quota_of(parse_usage(&flagged, Some(NOW), NOW)),
        (None, true)
    );
    let reset = usage_json("2026-11-26T18:16:44.811Z", false, "2026-11-26T00:00:00Z");
    assert_eq!(quota_of(parse_usage(&reset, Some(NOW), NOW)), (None, true));
    assert!(parse_usage("not json", Some(NOW), NOW).is_none());
}

#[test]
fn usage_file_older_than_a_day_shows_nothing() {
    use bigbrain_tui::telemetry::claude::parse_usage;
    let day = 24 * 3600 * 1000;
    let fresh = usage_json("2026-11-26T18:16:44.811Z", false, "2026-12-02T06:59:59Z");
    // 6h..24h stays "quota ?" (stale), past 24h by mtime or updatedAt is dropped.
    assert_eq!(
        quota_of(parse_usage(&fresh, Some(NOW - day + 1000), NOW)),
        (None, true)
    );
    assert!(parse_usage(&fresh, Some(NOW - day - 1), NOW).is_none());
    let weeks = usage_json("2026-11-01T00:00:00Z", false, "2026-12-02T06:59:59Z");
    assert!(parse_usage(&weeks, Some(NOW), NOW).is_none());
}

fn pre_json(tool: &str, id: &str, input: &str, sub: bool) -> String {
    let agent = if sub { r#","agent_id":"ag1""# } else { "" };
    format!(
        r#"{{"hook_event_name":"PreToolUse","tool_name":"{tool}","tool_use_id":"{id}","tool_input":{input}{agent}}}"#
    )
}

fn post_json(tool: &str, id: &str) -> String {
    format!(
        r#"{{"hook_event_name":"PostToolUse","tool_name":"{tool}","tool_use_id":"{id}","tool_input":{{}},"tool_response":"ok"}}"#
    )
}

#[test]
fn failed_tool_call_clears_its_pending_entry() {
    use bigbrain_tui::telemetry::pending::read_pending_in;
    let d = tempfile::tempdir().unwrap();
    let rd = || read_pending_in(d.path(), "s9", Half::Opus);
    handle_hook_in(
        &pre_json("Bash", "f1", r#"{"command":"false"}"#, false),
        "s9",
        d.path(),
        None,
    );
    assert!(rd().is_some());
    let fail = r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","tool_use_id":"f1","tool_input":{"command":"false"},"error":"exit 1"}"#;
    handle_hook_in(fail, "s9", d.path(), None);
    assert!(rd().is_none());
}

#[test]
fn permission_notification_is_generic_and_the_command_comes_from_the_side_file() {
    use bigbrain_tui::telemetry::pending::read_pending_in;
    let d = tempfile::tempdir().unwrap();
    let long = format!("echo {} ; git push origin main", "a".repeat(400));
    let pre = pre_json("Bash", "tu1", &format!(r#"{{"command":"{long}"}}"#), false);
    handle_hook_in(&pre, "s9", d.path(), None);
    let note = r#"{"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}"#;
    let evs = handle_hook_in(note, "s9", d.path(), None);
    assert!(evs.contains(&Event::ApprovalNeeded {
        half: Half::Opus,
        cmd: "Claude needs your permission to use Bash".into()
    }));
    // The side file holds the FULL, untruncated command.
    let p = read_pending_in(d.path(), "s9", Half::Opus).unwrap();
    assert_eq!(p.cmd, long);
    assert_eq!(p.cmds, vec![long.clone()]);
    assert_eq!(p.tool, "Bash");
}

#[test]
fn pending_side_file_is_private_per_call_and_cleared() {
    use bigbrain_tui::telemetry::pending::{pending_path, read_pending_in};
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let rd = |d: &std::path::Path| read_pending_in(d, "s9", Half::Opus);
    handle_hook_in(
        &pre_json(
            "Edit",
            "e1",
            r#"{"file_path":"src/a.rs","old_string":"x"}"#,
            false,
        ),
        "s9",
        d.path(),
        None,
    );
    let f = pending_path(d.path(), "s9", Half::Opus).unwrap();
    assert_eq!(
        std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let p = rd(d.path()).unwrap();
    assert_eq!(
        (p.tool.as_str(), p.cmd.as_str()),
        ("Edit", "Edit: src/a.rs")
    );
    // PostToolUse of that call clears it.
    handle_hook_in(&post_json("Edit", "e1"), "s9", d.path(), None);
    assert!(rd(d.path()).is_none());
    // Other tools: name plus compact input.
    handle_hook_in(
        &pre_json("WebFetch", "w1", r#"{"url":"https://x.test"}"#, false),
        "s9",
        d.path(),
        None,
    );
    assert!(rd(d.path()).unwrap().cmd.starts_with("WebFetch {"));
    // Stop clears everything; so does a new prompt.
    handle_hook_in(r#"{"hook_event_name":"Stop"}"#, "s9", d.path(), None);
    assert!(rd(d.path()).is_none());
    handle_hook_in(
        &pre_json("Bash", "b1", r#"{"command":"ls"}"#, false),
        "s9",
        d.path(),
        None,
    );
    handle_hook_in(
        r#"{"hook_event_name":"UserPromptSubmit","prompt":"hi"}"#,
        "s9",
        d.path(),
        None,
    );
    assert!(rd(d.path()).is_none());
}

#[test]
fn parallel_and_subagent_calls_are_all_listed() {
    use bigbrain_tui::telemetry::pending::read_pending_in;
    let d = tempfile::tempdir().unwrap();
    let rd = || read_pending_in(d.path(), "s9", Half::Opus).unwrap();
    // Two sibling calls: the prompt could be about either.
    handle_hook_in(
        &pre_json("Bash", "b1", r#"{"command":"ls"}"#, false),
        "s9",
        d.path(),
        None,
    );
    handle_hook_in(
        &pre_json("Bash", "b2", r#"{"command":"pwd"}"#, false),
        "s9",
        d.path(),
        None,
    );
    assert_eq!(rd().cmds.len(), 2);
    handle_hook_in(&post_json("Bash", "b1"), "s9", d.path(), None);
    assert_eq!(rd().cmds, vec!["pwd".to_string()]);
    handle_hook_in(&post_json("Bash", "b2"), "s9", d.path(), None);
    assert!(read_pending_in(d.path(), "s9", Half::Opus).is_none());
    // A subagent call is tracked (and gives no events), so a main-thread call
    // next to it is never mistaken for it.
    let evs = handle_hook_in(
        &pre_json("Bash", "s1", r#"{"command":"git push"}"#, true),
        "s9",
        d.path(),
        None,
    );
    assert!(evs.is_empty());
    handle_hook_in(
        &pre_json("Bash", "m1", r#"{"command":"ls"}"#, false),
        "s9",
        d.path(),
        None,
    );
    assert_eq!(rd().cmds.len(), 2);
}

#[test]
fn bad_session_ids_drop_only_the_side_files_not_the_events() {
    let d = tempfile::tempdir().unwrap();
    let pre = pre_json("Bash", "t1", r#"{"command":"ls"}"#, false);
    for bad in ["../evil", "a/b", "", "x y"] {
        let evs = handle_hook_in(&pre, bad, d.path(), None);
        assert!(
            evs.contains(&Event::Working { half: Half::Opus }),
            "{bad:?}"
        );
    }
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
}
