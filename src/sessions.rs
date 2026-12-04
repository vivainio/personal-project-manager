//! Old Claude Code and Codex sessions, read from their transcript files.
//!
//! Transcripts grow to tens of megabytes, so browsing reads only a bounded
//! piece of the start and end of a file. Only [`transcript`] reads all of one.
//! ppm runs these as subcommands of itself, to stay off the UI thread.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use std::{collections::HashMap, env};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::view::slashed;

/// How far into a file to look for the directory and first prompt.
const HEAD: u64 = 256 * 1024;
/// How much of the end to read for the latest title.
const TAIL: u64 = 64 * 1024;
/// How much of the end to read for the prompts of one session.
const DETAIL: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tool {
    Claude,
    Codex,
}

impl Tool {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            _ => bail!("unknown tool {name}"),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Session {
    pub tool: &'static str,
    pub id: String,
    pub path: String,
    pub dir: String,
    pub branch: Option<String>,
    pub title: String,
    /// Seconds since 1970.
    pub updated: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct Detail {
    /// The first prompt, when what follows it was too far back to read.
    pub first: Option<String>,
    pub prompts: Vec<String>,
    pub reply: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Message {
    Prompt(String),
    Reply(String),
}

fn string<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer)?.as_str().filter(|s| !s.is_empty())
}

/// The text blocks of a message's content, which may also be a plain string.
fn text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| string(b, "/type").is_some_and(|t| t.eq_ignore_ascii_case("text")))
            .filter_map(|b| string(b, "/text"))
            // Context added beside what was typed.
            .filter(|t| !t.starts_with("<system-reminder>"))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What the user typed, or `None` for text that a program put in their place.
fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    let between = |tag: &str| {
        let rest = text.split_once(&format!("<{tag}>"))?.1;
        Some(rest.split_once(&format!("</{tag}>"))?.0.trim())
    };
    if text.starts_with("<command-") {
        // A slash command; without arguments it says nothing about the session.
        let args = between("command-args").filter(|a| !a.is_empty())?;
        return Some(format!("{} {args}", between("command-name")?));
    }
    if text.starts_with("<bash-input>") {
        return Some(format!("! {}", between("bash-input")?));
    }
    let injected = [
        "<bash-stdout>",
        "<bash-stderr>",
        "<local-command-",
        "<task-notification>",
        "<system-reminder>",
        "<send_user_message_question_reply",
        "[Request interrupted",
    ];
    let wanted = !text.is_empty() && !injected.iter().any(|p| text.starts_with(p));
    wanted.then(|| text.to_string())
}

fn claude_message(record: &Value) -> Option<Message> {
    let flag = |name: &str| record.get(name).and_then(Value::as_bool) == Some(true);
    if flag("isMeta") || flag("isSidechain") || flag("isCompactSummary") {
        return None;
    }
    let content = record.pointer("/message/content")?;
    match string(record, "/type")? {
        "user" => {
            // Tool results and notifications are also sent as the user.
            let human = string(record, "/origin/kind").is_none_or(|kind| kind == "human");
            if !human || record.get("toolUseResult").is_some() {
                return None;
            }
            typed(&text(content)).map(Message::Prompt)
        }
        "assistant" => Some(text(content))
            .filter(|t| !t.trim().is_empty())
            .map(Message::Reply),
        _ => None,
    }
}

fn codex_message(record: &Value) -> Option<Message> {
    if string(record, "/type")? != "event_msg" {
        return None;
    }
    let payload = record.get("payload")?;
    let item = || Some(text(payload.pointer("/item/content")?));
    match string(payload, "/type")? {
        "item_completed" => match string(payload, "/item/type")? {
            "UserMessage" => typed(&item()?).map(Message::Prompt),
            "AgentMessage" => item().filter(|t| !t.is_empty()).map(Message::Reply),
            _ => None,
        },
        // As older versions wrote them.
        "user_message" => typed(string(payload, "/message")?).map(Message::Prompt),
        "agent_message" => string(payload, "/message").map(|t| Message::Reply(t.into())),
        _ => None,
    }
}

fn message(tool: Tool, record: &Value) -> Option<Message> {
    match tool {
        Tool::Claude => claude_message(record),
        Tool::Codex => codex_message(record),
    }
}

/// The records of a stretch of a transcript. Lines cut short by the limits of
/// the stretch don't parse, and are left out.
fn records(reader: impl BufRead) -> impl Iterator<Item = Value> {
    reader
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_slice(&line).ok())
}

fn head(file: &File, limit: u64) -> impl Iterator<Item = Value> {
    records(BufReader::new(file).take(limit))
}

fn tail(mut file: &File, limit: u64) -> io::Result<impl Iterator<Item = Value>> {
    let start = file.metadata()?.len().saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    Ok(records(BufReader::new(file)))
}

/// The first line of `text`, no longer than `length` characters.
fn clip(text: &str, length: usize) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    match line.char_indices().nth(length) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_string(),
    }
}

/// What the list shows of one transcript; `None` for one not worth listing.
fn summary(tool: Tool, path: &Path, titles: &HashMap<String, String>) -> Option<Session> {
    let file = File::open(path).ok()?;
    let updated = file.metadata().ok()?.modified().ok()?;
    let updated = updated.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let mut id = path.file_stem()?.to_str()?.to_string();
    let (mut dir, mut branch, mut prompt) = (None, None, None);
    for record in head(&file, HEAD) {
        match tool {
            Tool::Claude => {
                dir = dir.or_else(|| string(&record, "/cwd").map(String::from));
                branch = branch.or_else(|| string(&record, "/gitBranch").map(String::from));
            }
            Tool::Codex if string(&record, "/type") == Some("session_meta") => {
                // Subagents, such as automatic reviews, aren't sessions of ours.
                let source = record.pointer("/payload/source");
                if string(&record, "/payload/thread_source").is_some_and(|s| s != "user")
                    || source.is_some_and(Value::is_object)
                {
                    return None;
                }
                id = string(&record, "/payload/id")?.into();
                dir = string(&record, "/payload/cwd").map(String::from);
                branch = string(&record, "/payload/git/branch").map(String::from);
            }
            Tool::Codex => {}
        }
        if let Some(Message::Prompt(text)) = message(tool, &record) {
            prompt = Some(text);
        }
        if prompt.is_some() && dir.is_some() {
            break;
        }
    }
    let title = match tool {
        Tool::Claude => {
            // Titles are written again as the session goes on.
            let (mut custom, mut generated) = (None, None);
            for record in tail(&file, TAIL).ok()? {
                if let Some(title) = string(&record, "/customTitle") {
                    custom = Some(title.to_string());
                }
                if let Some(title) = string(&record, "/aiTitle") {
                    generated = Some(title.to_string());
                }
            }
            custom.or(generated)
        }
        Tool::Codex => titles.get(&id).cloned(),
    };
    Some(Session {
        tool: match tool {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
        },
        title: clip(&title.or(prompt)?, 120),
        dir: slashed(Path::new(&dir?)),
        path: slashed(path),
        id,
        branch,
        updated,
    })
}

/// Files ending in `.jsonl` at between `least` and `most` directories below
/// `dir`.
fn transcripts(dir: &Path, least: usize, most: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && most > 0 {
            transcripts(&path, least.saturating_sub(1), most - 1, found);
        } else if kind.is_file() && least == 0 && path.extension().is_some_and(|e| e == "jsonl") {
            found.push(path);
        }
    }
}

/// Codex keeps the names of its threads apart from their transcripts.
fn codex_titles(codex: &Path) -> HashMap<String, String> {
    let Ok(file) = File::open(codex.join("session_index.jsonl")) else {
        return HashMap::new();
    };
    records(BufReader::new(file))
        .filter_map(|r| {
            Some((
                string(&r, "/id")?.into(),
                string(&r, "/thread_name")?.into(),
            ))
        })
        .collect()
}

fn list_in(claude: &Path, codex: &Path) -> Vec<Session> {
    let titles = codex_titles(codex);
    let (mut claude_files, mut codex_files) = (Vec::new(), Vec::new());
    // Deeper files belong to subagents.
    transcripts(&claude.join("projects"), 1, 1, &mut claude_files);
    transcripts(&codex.join("sessions"), 0, 3, &mut codex_files);
    let claude_files = claude_files.iter().map(|p| (Tool::Claude, p));
    let codex_files = codex_files.iter().map(|p| (Tool::Codex, p));
    let mut sessions: Vec<_> = claude_files
        .chain(codex_files)
        .filter_map(|(tool, path)| summary(tool, path, &titles))
        .collect();
    sessions.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
    sessions
}

/// Every session, the latest first.
pub fn list() -> Result<Vec<Session>> {
    let home = env::home_dir().context("no home directory")?;
    let root = |variable: &str, default: &str| {
        env::var_os(variable).map_or_else(|| home.join(default), PathBuf::from)
    };
    Ok(list_in(
        &root("CLAUDE_CONFIG_DIR", ".claude"),
        &root("CODEX_HOME", ".codex"),
    ))
}

fn open(path: &Path) -> Result<File> {
    File::open(path).with_context(|| format!("cannot read {}", path.display()))
}

/// The recent prompts and last reply of one session.
pub fn detail(tool: Tool, path: &Path) -> Result<Detail> {
    const PROMPTS: usize = 30;
    let file = open(path)?;
    let mut detail = Detail::default();
    let whole = file.metadata()?.len() <= DETAIL;
    if !whole {
        detail.first = head(&file, HEAD).find_map(|r| match message(tool, &r)? {
            Message::Prompt(text) => Some(clip(&text, 200)),
            Message::Reply(_) => None,
        });
    }
    for record in tail(&file, DETAIL)? {
        match message(tool, &record) {
            Some(Message::Prompt(text)) => detail.prompts.push(clip(&text, 200)),
            Some(Message::Reply(text)) => detail.reply = Some(text.chars().take(4000).collect()),
            None => {}
        }
    }
    if detail.prompts.len() > PROMPTS {
        let skip = detail.prompts.len() - PROMPTS;
        let dropped: Vec<_> = detail.prompts.drain(..skip).collect();
        detail.first = detail.first.or_else(|| dropped.into_iter().next());
    }
    // The two stretches read can overlap.
    if detail.first.is_some() && detail.first.as_ref() == detail.prompts.first() {
        detail.first = None;
    }
    Ok(detail)
}

/// Everything said in a session, prompts marked with `>`.
pub fn transcript(tool: Tool, path: &Path) -> Result<String> {
    let mut out = String::new();
    for record in records(BufReader::new(open(path)?)) {
        match message(tool, &record) {
            Some(Message::Prompt(text)) => {
                for line in text.lines() {
                    out.push_str("> ");
                    out.push_str(line);
                    out.push('\n');
                }
                out.push('\n');
            }
            Some(Message::Reply(text)) => {
                out.push_str(text.trim());
                out.push_str("\n\n");
            }
            None => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: &Path, records: &[Value]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let lines: String = records.iter().map(|r| format!("{r}\n")).collect();
        fs::write(path, lines).unwrap();
    }

    fn user(content: Value) -> Value {
        json!({ "type": "user", "cwd": "/work", "gitBranch": "main",
                "message": { "content": content } })
    }

    fn reply(text: &str) -> Value {
        json!({ "type": "assistant",
                "message": { "content": [{ "type": "text", "text": text }] } })
    }

    fn meta(id: &str, thread_source: &str) -> Value {
        json!({ "type": "session_meta",
                "payload": { "id": id, "cwd": "/code", "thread_source": thread_source } })
    }

    fn said(kind: &str, text: &str) -> Value {
        json!({ "type": "event_msg", "payload": { "type": "item_completed",
                "item": { "type": kind, "content": [{ "type": "text", "text": text }] } } })
    }

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = env::temp_dir().join(format!("ppm-sessions-{name}-{}", std::process::id()));
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn keeps_only_what_the_user_typed() {
        assert_eq!(typed(" fix it "), Some("fix it".into()));
        let command = "<command-name>/review</command-name><command-args>42</command-args>";
        assert_eq!(typed(command), Some("/review 42".into()));
        let clear = "<command-name>/clear</command-name><command-args></command-args>";
        assert_eq!(typed(clear), None);
        assert_eq!(typed("<local-command-stdout></local-command-stdout>"), None);
        assert_eq!(typed("[Request interrupted by user]"), None);
        let mut result = user(json!("output"));
        result["toolUseResult"] = json!({});
        assert_eq!(claude_message(&result), None);
    }

    #[test]
    fn lists_both_tools_without_subagents() {
        let temp = Temp::new("list");
        let (claude, codex) = (temp.0.join("claude"), temp.0.join("codex"));
        write(
            &claude.join("projects/-work/aaa.jsonl"),
            &[
                user(json!("first prompt")),
                json!({ "type": "ai-title", "aiTitle": "Old title" }),
                json!({ "type": "ai-title", "aiTitle": "New title" }),
            ],
        );
        write(
            &claude.join("projects/-work/aaa/subagents/x.jsonl"),
            &[user(json!("delegated"))],
        );
        // Nothing was said in it.
        write(&claude.join("projects/-work/empty.jsonl"), &[]);
        write(
            &codex.join("sessions/2026/01/02/rollout-1.jsonl"),
            &[meta("bbb", "user"), said("UserMessage", "hello\nworld")],
        );
        write(
            &codex.join("sessions/2026/01/02/rollout-2.jsonl"),
            &[meta("ccc", "guardian_review"), said("UserMessage", "judge")],
        );
        let mut found: Vec<_> = list_in(&claude, &codex)
            .into_iter()
            .map(|s| (s.tool, s.id, s.dir, s.title))
            .collect();
        found.sort();
        let row =
            |tool, id: &str, dir: &str, title: &str| (tool, id.into(), dir.into(), title.into());
        assert_eq!(
            found,
            [
                row("claude", "aaa", "/work", "New title"),
                row("codex", "bbb", "/code", "hello"),
            ]
        );
    }

    #[test]
    fn a_large_session_is_read_from_its_ends() {
        let temp = Temp::new("large");
        let path = temp.0.join("big.jsonl");
        let filler = reply(&"x".repeat(DETAIL as usize));
        write(
            &path,
            &[
                user(json!("start")),
                user(json!("buried in the middle")),
                filler,
                user(json!("latest")),
                reply("done"),
            ],
        );
        let detail = detail(Tool::Claude, &path).unwrap();
        assert_eq!(detail.first.as_deref(), Some("start"));
        assert_eq!(detail.prompts, ["latest"]);
        assert_eq!(detail.reply.as_deref(), Some("done"));
        // The transcript has all of it.
        let all = transcript(Tool::Claude, &path).unwrap();
        assert!(all.contains("> buried in the middle\n"));
    }
}
