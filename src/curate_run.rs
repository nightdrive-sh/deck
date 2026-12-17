//! `deck curate`: the Curated run. Starts Claude Code with the instructions in
//! `curate/prompt.md` (compiled in), lets it call `deck taste` and `deck curate submit`,
//! and writes its progress to the terminal and to `~/.cache/deck/curate.log`. launchd
//! runs this on Mondays (`scripts/install-curate.sh`). On failure the previous list
//! stays.

use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::{config, lists::CuratedFiles};

const PROMPT: &str = include_str!("../curate/prompt.md");
/// Set for Claude's process, so that a `deck curate` started inside the run refuses.
const INSIDE_RUN: &str = "DECK_CURATE_RUN";
/// Added to `PATH` after the inherited one, for runs with a narrow `PATH`.
const FALLBACK_PATH: [&str; 6] = [
    "~/.local/bin",
    "~/.cargo/bin",
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
];

pub fn run() -> Result<()> {
    if std::env::var_os(INSIDE_RUN).is_some() {
        bail!("deck curate cannot start inside a curate run: use deck curate submit");
    }
    let cache = config::private_cache_dir()?;
    let log = Log::open(&cache.join("curate.log"))?;
    let result = Run::prepare(&cache).and_then(|run| run.start(&log));
    finish(&log, result)
}

/// Ends the log with the failure, if the run failed, and passes the result on: an
/// error makes `deck curate` exit non-zero, so launchd and Nightdrive see it.
fn finish(log: &Log, result: Result<()>) -> Result<()> {
    if let Err(e) = &result {
        log.line(&format!("=== curate: failed: {e:#}"));
    }
    result
}

/// What a run needs: the `claude` to start, its `PATH`, its working directory and the
/// Curated files it should write.
struct Run {
    claude: PathBuf,
    path: OsString,
    // Claude's working directory: the candidate files are written here and stay until
    // the next run.
    work: PathBuf,
    files: CuratedFiles,
}

impl Run {
    fn prepare(cache: &Path) -> Result<Self> {
        let home = config::home()?;
        let path = search_path(&home)?;
        let Some(claude) = find_in_path("claude", &path) else {
            bail!("claude not found (PATH={})", path.to_string_lossy());
        };
        Ok(Self {
            claude,
            path,
            work: cache.join("curate"),
            files: CuratedFiles::default_paths()?,
        })
    }

    fn start(&self, log: &Log) -> Result<()> {
        let work = &self.work;
        std::fs::create_dir_all(work)
            .with_context(|| format!("cannot create {}", work.display()))?;
        remove_candidates(work)?;

        let before = created(&self.files);
        log.line(&format!("=== curate: start ({})", self.claude.display()));

        let mut child = Command::new(&self.claude)
            .arg("-p")
            .arg(PROMPT)
            .args(["--permission-mode", "dontAsk", "--allowedTools"])
            .args(allowed_tools(work))
            .args([
                "--strict-mcp-config",
                "--no-session-persistence",
                "--output-format",
                "stream-json",
                "--verbose",
            ])
            .current_dir(work)
            .env("PATH", &self.path)
            .env(INSIDE_RUN, "1")
            // Lets the run start from a terminal where Claude Code is already running.
            .env_remove("CLAUDECODE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("cannot start {}", self.claude.display()))?;

        let stdout = child.stdout.take().context("no stdout from claude")?;
        let stderr = child.stderr.take().context("no stderr from claude")?;
        // The last error of a Deck command Claude ran, or Claude's own (an expired
        // sign-in): why the list was not made, if it wasn't.
        let mut why = None;
        std::thread::scope(|scope| {
            // Claude's own error messages go to the log as they are.
            scope.spawn(|| {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    log.line(&line);
                }
            });
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(error) = deck_error(&line).or_else(|| claude_error(&line)) {
                    why = Some(error);
                }
                for message in describe(&line) {
                    log.line(&message);
                }
            }
        });
        let status = child.wait().context("claude did not finish")?;

        let made = match self.files.load() {
            Ok(Some(curated)) if Some(&curated.created) != before.as_ref() => Some(curated),
            _ => None,
        };
        if let Some(curated) = &made {
            log.line(&format!(
                "=== curate: done, {} albums, round {}",
                curated.albums.len(),
                curated.round
            ));
        }
        // Claude's exit status decides, not its last message: with an expired sign-in
        // Claude Code reports "success" and exits 1.
        let exit = match status.code() {
            Some(code) => format!("exit {code}"),
            None => status.to_string(),
        };
        let why = why.map_or_else(String::new, |why| format!(": {why}"));
        match (made.is_some(), status.success()) {
            (true, true) => Ok(()),
            (true, false) => bail!("claude failed ({exit}) after the list was made"),
            (false, true) => bail!("the list was not made{why}, the previous list stays"),
            (false, false) => {
                bail!(
                    "claude failed ({exit}){why}, the list was not made and the previous list stays"
                )
            }
        }
    }
}

/// The tools Claude may use: the two Deck commands, its candidate files and its own
/// saved tool output, and the web.
fn allowed_tools(work: &Path) -> Vec<String> {
    vec![
        "Bash(deck taste)".to_owned(),
        "Bash(deck curate submit:*)".to_owned(),
        // Claude Code matches Write against Edit rules: a `Write(...)` rule is ignored
        // and every Write is denied in dontAsk mode.
        "Edit(./**)".to_owned(),
        "Read(./**)".to_owned(),
        // Claude Code saves long tool output (deck taste) in the working directory's
        // project folder. Read may read only from there, not other projects'
        // conversations.
        format!("Read(~/.claude/projects/{}/**)", project_slug(work)),
        "WebSearch".to_owned(),
    ]
}

/// Claude Code's project folder name: the path with everything but ASCII letters and
/// digits replaced by hyphens.
fn project_slug(dir: &Path) -> String {
    dir.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// `PATH` for Claude: this `deck` first, so that Claude calls the same version, then the
/// inherited `PATH` and the usual install directories.
fn search_path(home: &Path) -> Result<OsString> {
    let exe = std::env::current_exe().context("cannot find the deck executable")?;
    let mut dirs: Vec<PathBuf> = exe.parent().map(Path::to_path_buf).into_iter().collect();
    if let Some(inherited) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&inherited));
    }
    dirs.extend(
        FALLBACK_PATH
            .iter()
            .map(|dir| match dir.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(dir),
            }),
    );
    let mut unique: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        if !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    std::env::join_paths(unique).context("invalid PATH")
}

fn find_in_path(name: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

/// Removes the previous run's candidate files, so that Write creates them anew.
fn remove_candidates(work: &Path) -> Result<()> {
    let entries =
        std::fs::read_dir(work).with_context(|| format!("cannot read {}", work.display()))?;
    for entry in entries {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("json")) {
            std::fs::remove_file(&path)
                .with_context(|| format!("cannot remove {}", path.display()))?;
        }
    }
    Ok(())
}

/// When the current list was made. A missing or broken list is `None`: the run makes
/// a new one either way.
fn created(files: &CuratedFiles) -> Option<String> {
    files.load().ok().flatten().map(|curated| curated.created)
}

/// The log: every line with a time, both to the terminal and to the file.
struct Log {
    file: Mutex<File>,
}

impl Log {
    fn open(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        Ok(Self {
            file: Mutex::new(file),
        })
    }

    fn line(&self, message: &str) {
        let now = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S").to_string();
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        for line in message.split('\n') {
            let line = format!("{now}  {line}\n");
            print!("{line}");
            if let Err(e) = file.write_all(line.as_bytes()) {
                log::warn!("cannot write the curate log: {e}");
            }
        }
        let _ = std::io::stdout().flush();
    }
}

/// Turns one line of `claude -p --output-format stream-json` into readable log lines.
/// A line that is not JSON (one of Claude's own messages) is kept as it is.
fn describe(line: &str) -> Vec<String> {
    let Ok(event) = serde_json::from_str::<Value>(line) else {
        return vec![line.to_owned()];
    };
    let str_at = |pointer: &str| event.pointer(pointer).and_then(Value::as_str);
    match event["type"].as_str() {
        Some("system") if str_at("/subtype") == Some("init") => {
            vec![format!("start: model {}", str_at("/model").unwrap_or("?"))]
        }
        Some("assistant") => contents(&event).filter_map(describe_assistant).collect(),
        Some("user") => contents(&event)
            .filter(|c| c["type"] == "tool_result")
            .map(describe_result)
            .collect(),
        Some("result") => {
            let seconds = event["duration_ms"].as_u64().unwrap_or(0) / 1000;
            let cost = event["total_cost_usd"].as_f64().unwrap_or(0.0);
            // An error such as an expired sign-in comes with the subtype "success".
            let outcome = match event["is_error"] == true {
                true => "error",
                false => str_at("/subtype").unwrap_or("?"),
            };
            vec![format!(
                "end: {outcome}, {} turns, {seconds} s, ${cost:.2}",
                event["num_turns"].as_u64().unwrap_or(0),
            )]
        }
        _ => Vec::new(),
    }
}

fn contents(event: &Value) -> impl Iterator<Item = &Value> {
    event
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn describe_assistant(content: &Value) -> Option<String> {
    let input = &content["input"];
    let field = |name: &str| input[name].as_str().unwrap_or("?");
    match content["type"].as_str()? {
        "text" => Some(format!("claude: {}", content["text"].as_str()?)),
        "tool_use" => match content["name"].as_str()? {
            "Bash" => Some(format!("$ {}", field("command"))),
            "WebSearch" => Some(format!("search: {}", field("query"))),
            "Read" => Some(format!("read: {}", field("file_path"))),
            "ToolSearch" => None,
            "Write" => {
                let candidates = serde_json::from_str::<Vec<Value>>(field("content"))
                    .map_or_else(|_| "?".to_owned(), |list| list.len().to_string());
                Some(format!(
                    "write: {} ({candidates} candidates)",
                    field("file_path")
                ))
            }
            name => Some(format!("{name}: {}", truncate(&input.to_string(), 200))),
        },
        _ => None,
    }
}

fn describe_result(content: &Value) -> String {
    let output = result_text(content);
    if content["is_error"] == true {
        return format!("  ! {}", truncate(&output, 300));
    }
    match report(&output) {
        Some(report) => describe_report(&report),
        None => format!("  ok ({} chars)", output.chars().count()),
    }
}

fn result_text(content: &Value) -> String {
    match &content["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect(),
        _ => String::new(),
    }
}

/// A Deck command's error in a line of Claude's output: the last `deck: …` line of a
/// failed tool result, without the `deck: `.
fn deck_error(line: &str) -> Option<String> {
    let event = serde_json::from_str::<Value>(line).ok()?;
    if event["type"] != "user" {
        return None;
    }
    contents(&event)
        .filter(|c| c["type"] == "tool_result" && c["is_error"] == true)
        .filter_map(|c| {
            let output = result_text(c);
            let error = output
                .lines()
                .rev()
                .find_map(|l| l.strip_prefix("deck: "))?;
            Some(truncate(error.trim(), 200))
        })
        .last()
}

/// Claude Code's own error in its final `result` line ("Invalid API key · Please run
/// /login"), if it ended in one.
fn claude_error(line: &str) -> Option<String> {
    let event = serde_json::from_str::<Value>(line).ok()?;
    if event["type"] != "result" || event["is_error"] != true {
        return None;
    }
    let text = event["result"].as_str()?.trim();
    (!text.is_empty()).then(|| truncate(text, 200))
}

/// The JSON report of `deck curate submit` in a tool's output, if there is one.
fn report(output: &str) -> Option<Value> {
    let json = &output[output.find('{')?..=output.rfind('}')?];
    let report: Value = serde_json::from_str(json).ok()?;
    report.get("missing").is_some().then_some(report)
}

fn describe_report(report: &Value) -> String {
    let count = |name: &str| report[name].as_array().map_or(0, Vec::len);
    let number = |name: &str| {
        report[name]
            .as_u64()
            .map_or("?".to_owned(), |n| n.to_string())
    };
    let mut text = format!(
        "  accepted {}, unused {}, missing {}, searched {}, searches left {}",
        count("accepted"),
        count("unused"),
        number("missing"),
        number("searched"),
        number("searches_left"),
    );
    for rejected in report["rejected"].as_array().into_iter().flatten() {
        let field = |name: &str| rejected[name].as_str().unwrap_or("?");
        text.push_str(&format!(
            "\n    rejected {}: {} – {}",
            field("reason"),
            field("artist"),
            field("album")
        ));
    }
    text
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests;
