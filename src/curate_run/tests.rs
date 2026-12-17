use super::*;

#[test]
fn a_failed_deck_command_says_why() {
    let failed = r#"{"type":"user","message":{"content":[{"type":"tool_result",
        "is_error":true,"content":"Exit code 1\ndeck: Curated has nothing to go on yet"}]}}"#;
    assert_eq!(
        deck_error(failed).as_deref(),
        Some("Curated has nothing to go on yet")
    );
    // Another tool's error, or a Deck command that worked, is no reason.
    let denied = r#"{"type":"user","message":{"content":[{"type":"tool_result",
        "is_error":true,"content":"Permission to use Bash has been denied"}]}}"#;
    assert_eq!(deck_error(denied), None);
    let ok = r#"{"type":"user","message":{"content":[{"type":"tool_result",
        "content":"deck: fine"}]}}"#;
    assert_eq!(deck_error(ok), None);
    assert_eq!(deck_error("not json"), None);
}

#[test]
fn describes_start_and_end() {
    assert_eq!(
        describe(r#"{"type":"system","subtype":"init","model":"claude-opus-5-5"}"#),
        ["start: model claude-opus-5-5"]
    );
    assert_eq!(
        describe(
            r#"{"type":"result","subtype":"success","num_turns":15,
                "duration_ms":218345,"total_cost_usd":1.1049}"#
        ),
        ["end: success, 15 turns, 218 s, $1.10"]
    );
    assert!(describe(r#"{"type":"system","subtype":"hook"}"#).is_empty());
}

#[test]
fn describes_tool_calls() {
    let line = r#"{"type":"assistant","message":{"content":[
        {"type":"text","text":"Reading the profile."},
        {"type":"tool_use","name":"Bash","input":{"command":"deck taste"}},
        {"type":"tool_use","name":"ToolSearch","input":{"query":"x"}},
        {"type":"tool_use","name":"WebSearch","input":{"query":"Gene Clark No Other"}},
        {"type":"tool_use","name":"Write","input":{"file_path":"/w/round-1.json",
            "content":"[{\"artist\":\"a\"},{\"artist\":\"b\"}]"}},
        {"type":"tool_use","name":"Glob","input":{"pattern":"*"}}]}}"#;
    assert_eq!(
        describe(line),
        [
            "claude: Reading the profile.",
            "$ deck taste",
            "search: Gene Clark No Other",
            "write: /w/round-1.json (2 candidates)",
            r#"Glob: {"pattern":"*"}"#,
        ]
    );
}

#[test]
fn describes_results_and_reports() {
    let report = r#"{\"accepted\":[{},{}],\"rejected\":[{\"reason\":\"not_found\",\"artist\":\"Gene Clark\",\"album\":\"No Other\"}],\"unused\":[],\"missing\":18,\"searched\":3,\"searches_left\":27}"#;
    let line = format!(
        r#"{{"type":"user","message":{{"content":[
            {{"type":"tool_result","content":"{report}"}},
            {{"type":"tool_result","content":[{{"type":"text","text":"abc"}}]}},
            {{"type":"tool_result","is_error":true,"content":"Permission denied"}}]}}}}"#
    );
    assert_eq!(
        describe(&line),
        [
            "  accepted 2, unused 0, missing 18, searched 3, searches left 27\n    \
             rejected not_found: Gene Clark – No Other",
            "  ok (3 chars)",
            "  ! Permission denied",
        ]
    );
}

#[test]
fn keeps_other_lines() {
    assert_eq!(describe("Error: not signed in"), ["Error: not signed in"]);
}

#[test]
fn slug_replaces_everything_but_letters_and_digits() {
    assert_eq!(
        project_slug(Path::new("/Users/me/.cache/deck/curate")),
        "-Users-me--cache-deck-curate"
    );
}

#[test]
fn claude_may_only_submit() {
    let tools = allowed_tools(Path::new("/w"));
    assert!(tools.contains(&"Bash(deck curate submit:*)".to_owned()));
    assert!(!tools.iter().any(|t| t == "Bash(deck curate:*)"));
    assert!(tools.contains(&"Edit(./**)".to_owned()));
}

#[test]
fn finds_commands_in_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("claude"), "").unwrap();
    let path = std::env::join_paths([Path::new("/nonexistent"), dir.path()]).unwrap();
    assert_eq!(
        find_in_path("claude", &path),
        Some(dir.path().join("claude"))
    );
    assert_eq!(find_in_path("jq", &path), None);
}

#[test]
fn removes_only_candidate_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("round-1.json"), "[]").unwrap();
    std::fs::write(dir.path().join(".start"), "").unwrap();
    remove_candidates(dir.path()).unwrap();
    assert!(!dir.path().join("round-1.json").exists());
    assert!(dir.path().join(".start").exists());
}

#[test]
fn describes_an_error_reported_as_success() {
    let line = r#"{"type":"result","subtype":"success","is_error":true,"num_turns":1,
        "duration_ms":300,"total_cost_usd":0,"result":"Invalid API key · Please run /login"}"#;
    assert_eq!(describe(line), ["end: error, 1 turns, 0 s, $0.00"]);
    assert_eq!(
        claude_error(line).as_deref(),
        Some("Invalid API key · Please run /login")
    );
    assert_eq!(claude_error(r#"{"type":"result","is_error":false}"#), None);
}

/// A run with `claude` faked by a shell script, in a temporary folder.
#[cfg(unix)]
fn fake_run(script: &str) -> (tempfile::TempDir, Run, Log, PathBuf) {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let claude = dir.path().join("claude");
    std::fs::write(&claude, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let run = Run {
        claude,
        path: std::env::var_os("PATH").unwrap_or_default(),
        work: dir.path().join("curate"),
        files: CuratedFiles::in_dir(&data),
    };
    let log_path = dir.path().join("curate.log");
    let log = Log::open(&log_path).unwrap();
    (dir, run, log, log_path)
}

/// The log's lines without their times.
#[cfg(unix)]
fn log_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| {
            line.split_once("  ")
                .map_or(line, |(_, rest)| rest)
                .to_owned()
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn a_failed_claude_fails_the_run() {
    // An expired sign-in: Claude Code says "success" with is_error and exits 1.
    let (_dir, run, log, log_path) = fake_run(
        r#"echo '{"type":"result","subtype":"success","is_error":true,"num_turns":1,"duration_ms":300,"total_cost_usd":0,"result":"Invalid API key · Please run /login"}'
exit 1"#,
    );
    let error = finish(&log, run.start(&log)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "claude failed (exit 1): Invalid API key · Please run /login, \
         the list was not made and the previous list stays"
    );
    let lines = log_lines(&log_path);
    assert_eq!(lines[lines.len() - 2], "end: error, 1 turns, 0 s, $0.00");
    assert_eq!(
        lines.last().unwrap(),
        &format!("=== curate: failed: {error}")
    );
}

#[cfg(unix)]
#[test]
fn a_list_made_but_claude_failing_still_fails() {
    let (dir, run, log, log_path) = fake_run("");
    let curated = dir.path().join("data/curated.json");
    std::fs::write(
        &run.claude,
        format!(
            "#!/bin/sh\necho '{CURATED}' > '{}'\nexit 2\n",
            curated.display()
        ),
    )
    .unwrap();
    let error = finish(&log, run.start(&log)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "claude failed (exit 2) after the list was made"
    );
    let lines = log_lines(&log_path);
    assert_eq!(
        lines[lines.len() - 2],
        "=== curate: done, 0 albums, round 2026-W51"
    );
}

#[cfg(unix)]
#[test]
fn a_successful_run_logs_success() {
    let (dir, run, log, log_path) = fake_run("");
    let curated = dir.path().join("data/curated.json");
    std::fs::write(
        &run.claude,
        format!(
            "#!/bin/sh\necho '{CURATED}' > '{}'\n\
             echo '{{\"type\":\"result\",\"subtype\":\"success\",\"num_turns\":15,\"duration_ms\":218345,\"total_cost_usd\":1.1}}'\n",
            curated.display()
        ),
    )
    .unwrap();
    finish(&log, run.start(&log)).unwrap();
    let lines = log_lines(&log_path);
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "end: success, 15 turns, 218 s, $1.10",
            "=== curate: done, 0 albums, round 2026-W51",
        ]
    );
}

#[cfg(unix)]
const CURATED: &str = r#"{"round":"2026-W51","created":"2026-12-14T07:00:00+02:00","albums":[]}"#;
