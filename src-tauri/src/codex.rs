// The person's own ChatGPT, through the Codex they installed on this computer, with their own ChatGPT sign-in (Bring
// Codex into rooms, agreed by Graham 2 Nov 2026). The app never installs Codex and never sees that sign-in: it only runs
// `codex exec` and reads what it says.
//
// Rooms get a Codex home of their own (CODEX_HOME, in the app's folder), with its own ChatGPT sign-in, done once by
// Codex's own `codex login`. Codex always sends the global AGENTS.md in its home to the model, even with
// --ignore-user-config (tried on 0.166.0, 2 Nov 2026), and in a room anyone can talk to it, so the person's own Codex
// instructions, skills and settings must never be in reach. The room home has none of them, and keeps room
// conversations out of their own Codex history too.
//
// The room's tools for a turn (wayza.com's turn pass) reach Codex as an MCP server whose Bearer token is in an
// environment variable, never on the command line, where `ps` would show it.

use crate::claude::{Image, Run, SignedOut, State, Tools};
use anyhow::{bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

pub const OPENAI_CODEX: &str = "https://github.com/openai/codex#quickstart";

pub fn find(path: &str) -> Option<PathBuf> {
    let h = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut places: Vec<PathBuf> = path.split(':').map(|d| PathBuf::from(d).join("codex")).collect();
    places.extend([h.join(".local/bin/codex"), h.join(".npm-global/bin/codex"), "/opt/homebrew/bin/codex".into(), "/usr/local/bin/codex".into()]);
    // Last, the Codex the ChatGPT app for Mac carries inside itself (ChatGPT 26.1027, codex-cli 0.166, 2 Nov 2026): many
    // people have Codex only through that app, which puts it on no PATH. One the person installed themselves comes first.
    for apps in [PathBuf::from("/Applications"), h.join("Applications")] {
        places.push(apps.join("ChatGPT.app/Contents/Resources/codex-cli/bin/codex"));
    }
    // Only a Codex that runs: an npm launcher whose inner program is gone (macOS binned an old one on 2 Nov 2026) fails
    // `codex --version`, and the next place is tried instead of offering a sign-in that can't work.
    places.into_iter().find(|p| p.is_file() && runs(p, path))
}

// `codex --version` exits 0 within 5 seconds. PATH is passed so an npm launcher finds its node.
fn runs(bin: &Path, path: &str) -> bool {
    let Ok(mut child) = std::process::Command::new(bin)
        .arg("--version")
        .env("PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(5) => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

// Signed in for rooms: `codex login status` in the rooms' own Codex home says so (exit 0).
fn signed_in(bin: &Path, home: &Path, path: &str) -> bool {
    std::process::Command::new(bin)
        .args(["login", "status"])
        .env("CODEX_HOME", home)
        .env("PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn state(path: &str, home: &Path) -> State {
    match find(path) {
        None => State::Missing,
        Some(b) if !signed_in(&b, home, path) => State::SignedOut,
        Some(_) => State::Ready,
    }
}

// The turn's room tools, as Codex calls them (there's no post tool, the app posts the answer).
const ROOM_TOOLS: [&str; 12] = [
    "room_read",
    "room_ask",
    "room_ask_answer",
    "room_ask_pass",
    "room_ask_cancel",
    "room_page",
    "room_page_save",
    "room_file",
    "room_search",
    "room_handoff_update",
    "room_delete",
    "tuft",
];

// A string as a TOML value for -c (a JSON string is a valid TOML basic string).
fn toml(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

pub struct Room<'a> {
    pub url: String, // wayza.com's /wayza/mcp
    pub pass: &'a str,
}

// One turn: the prompt in, ChatGPT's answer out, whole (codex exec gives no words as they come, so the room sees no
// growing bubble: a named gap). `resume` carries on the room's own conversation. Photos go in as files Codex is given with -i;
// text files as their words; PDFs aren't read yet (a named gap).
pub async fn run(path: &str, home: &Path, cwd: &PathBuf, system: &str, prompt: &str, images: &[Image], tools: Tools, room: Option<Room<'_>>, resume: Option<&str>) -> Result<Run> {
    let Some(bin) = find(path) else { bail!("Codex isn't on this computer.") };
    std::fs::create_dir_all(cwd)?;
    std::fs::create_dir_all(home)?;
    let mut cmd = Command::new(&bin);
    cmd.current_dir(cwd).env("PATH", path).env("CODEX_HOME", home).env_remove("OPENAI_API_KEY");
    cmd.args(["exec", "--json", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "-C"]).arg(cwd);
    // None of the person's own setup, and nothing beyond answering: no apps, plugins, hooks, memories, helpers or goals.
    for f in ["apps", "plugins", "hooks", "memories", "multi_agent", "goals"] {
        cmd.args(["--disable", f]);
    }
    cmd.args(["-c", "skills.include_instructions=false", "-c", "approval_policy=\"never\""]);
    match tools {
        Tools::Words => {
            cmd.args(["-s", "read-only", "--disable", "shell_tool", "--disable", "unified_exec", "--disable", "view_image", "-c", "web_search=\"disabled\""]);
        }
        Tools::Web => {
            cmd.args(["-s", "read-only", "--disable", "shell_tool", "--disable", "unified_exec", "-c", "web_search=\"live\""]);
        }
        // Only for the person's own ask, in a room set to "Everything on my computer": Codex may read their files (its
        // read-only sandbox: it can run commands that read, never change anything, and has no network but web search).
        Tools::Computer => {
            cmd.args(["-s", "read-only", "-c", "web_search=\"live\""]);
        }
    }
    if let Some(r) = &room {
        cmd.env("WAYZA_ROOM_PASS", r.pass);
        cmd.args(["-c", &format!("mcp_servers.wayza-room.url={}", toml(&r.url))]);
        cmd.args(["-c", "mcp_servers.wayza-room.bearer_token_env_var=\"WAYZA_ROOM_PASS\""]);
        cmd.args(["-c", &format!("mcp_servers.wayza-room.enabled_tools=[{}]", ROOM_TOOLS.iter().map(|t| toml(t)).collect::<Vec<_>>().join(","))]);
    }
    cmd.args(["-c", &format!("developer_instructions={}", toml(system))]);
    // Photos as files for this turn only, in the room's folder; they go when the turn ends.
    let mut files: Vec<PathBuf> = Vec::new();
    let mut words = String::from(prompt);
    for (n, i) in images.iter().enumerate() {
        match i.media_type.as_str() {
            "text/plain" => words.push_str(&format!("\n\nThe file {} (JSON name), as sent:\n{}", serde_json::to_string(&i.name).unwrap_or_default(), i.data)),
            "application/pdf" => words.push_str(&format!("\n\n(The PDF {} was sent too; you can't open PDFs in rooms yet, so say so if it matters.)", serde_json::to_string(&i.name).unwrap_or_default())),
            t => {
                use base64::Engine as _;
                let ext = t.rsplit('/').next().unwrap_or("png");
                let f = cwd.join(format!(".photo-{n}.{ext}"));
                if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(&i.data) {
                    if std::fs::write(&f, b).is_ok() {
                        files.push(f);
                    }
                }
            }
        }
    }
    if let Some(id) = resume {
        cmd.args(["resume", id]);
    }
    for f in &files {
        cmd.arg("-i").arg(f);
    }
    // `--` ends the options: `-i` takes any number of files, so without it the prompt was read as one more photo and Codex
    // stopped with "No prompt provided via stdin" in any room with a photo in view (Graham, 2 Nov 2026).
    cmd.arg("--").arg(words).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let out = run_child(cmd).await;
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    out
}

// One turn in the person's own Codex chat (cxchat.rs; wayza.com codex-chats.js, boards C1-C9): their own Codex home and
// setup, the chat's own folder, and the access they chose in this app: read (read-only), files (workspace-write: the
// chat's folder) or all (danger-full-access). Only ever for their own asks: wayza.com gives this AI no other turn, and
// main.rs checks the ask is theirs again. `resume` carries on that chat, so it answers with its own history. Photos go
// in as files in a folder of the app's own, never the chat's.
pub async fn run_own(path: &str, home: &Path, cwd: &Path, tmp: &Path, system: &str, prompt: &str, images: &[Image], access: &str, room: Option<Room<'_>>, chat: &str) -> Result<Run> {
    let Some(bin) = find(path) else { bail!("Codex isn't on this computer.") };
    if !cwd.is_dir() {
        bail!("The folder of your Codex chat isn't on this Mac any more.");
    }
    std::fs::create_dir_all(tmp)?;
    let mut cmd = Command::new(&bin);
    cmd.current_dir(cwd).env("PATH", path).env("CODEX_HOME", home).env_remove("OPENAI_API_KEY");
    cmd.args(["exec", "--json", "--skip-git-repo-check", "-C"]).arg(cwd);
    cmd.args(["-s", match access { "all" => "danger-full-access", "files" => "workspace-write", _ => "read-only" }]);
    cmd.args(["-c", "approval_policy=\"never\""]);
    if let Some(r) = &room {
        cmd.env("WAYZA_ROOM_PASS", r.pass);
        cmd.args(["-c", &format!("mcp_servers.wayza-room.url={}", toml(&r.url))]);
        cmd.args(["-c", "mcp_servers.wayza-room.bearer_token_env_var=\"WAYZA_ROOM_PASS\""]);
        cmd.args(["-c", &format!("mcp_servers.wayza-room.enabled_tools=[{}]", ROOM_TOOLS.iter().map(|t| toml(t)).collect::<Vec<_>>().join(","))]);
    }
    cmd.args(["-c", &format!("developer_instructions={}", toml(system))]);
    let mut files: Vec<PathBuf> = Vec::new();
    let mut words = String::from(prompt);
    for (n, i) in images.iter().enumerate() {
        match i.media_type.as_str() {
            "text/plain" => words.push_str(&format!("\n\nThe file {} (JSON name), as sent:\n{}", serde_json::to_string(&i.name).unwrap_or_default(), i.data)),
            "application/pdf" => words.push_str(&format!("\n\n(The PDF {} was sent too; you can't open PDFs from Wayza yet, so say so if it matters.)", serde_json::to_string(&i.name).unwrap_or_default())),
            t => {
                use base64::Engine as _;
                let ext = t.rsplit('/').next().unwrap_or("png");
                let f = tmp.join(format!("photo-{}-{n}.{ext}", std::process::id()));
                if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(&i.data) {
                    if std::fs::write(&f, b).is_ok() {
                        files.push(f);
                    }
                }
            }
        }
    }
    cmd.args(["resume", chat]);
    for f in &files {
        cmd.arg("-i").arg(f);
    }
    cmd.arg("--").arg(words).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let out = run_child(cmd).await;
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    out
}

// The Codex inside the ChatGPT app, and whether that app is open now: its app-server runs from there
// (ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex … app-server, seen 5 Dec 2026).
pub fn app_codex() -> Option<PathBuf> {
    let h = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    [PathBuf::from("/Applications"), h.join("Applications")]
        .into_iter()
        .map(|a| a.join("ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex"))
        .find(|p| p.is_file())
}
pub fn app_open() -> bool {
    std::process::Command::new("/usr/bin/pgrep")
        .args(["-f", "ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex.* app-server"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// How long the ChatGPT app has to start a queued turn once nothing else runs in that chat, how long a turn may go with
// nothing new written before it counts as stalled, and the longest a queued turn may take in all. A job card's turn can
// run for an hour (6 Dec 2026: Codex QA's 36-walk list ran past the old 20-minute cap, the app let go of the chat while
// that turn still ran, queued the next job behind it, and 90 s later said the ChatGPT app didn't pick it up).
const QUEUE_START_SECS: u64 = 90;
// How long a queued turn may wait in a free chat before the app opens that chat in the ChatGPT app. The ChatGPT app
// closes a chat nobody has used for a while (15 Dec 2026: Codex QA's chat was shut down at 02:01 after three quiet
// hours), and it runs Codex's queue only for chats it has open, so a turn queued to a closed chat waits until someone
// opens it. `codex queue --resume` can't open it either: the app's Codex has no daemon to reach ("start a local daemon").
const QUEUE_OPEN_SECS: u64 = 10;

// The link that opens a chat in the ChatGPT app.
pub fn chat_link(id: &str) -> String {
    format!("codex://threads/{}", id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>())
}

// Opens the chat in the ChatGPT app, so the app loads it and runs its queue (proved on the MacBook Pro, 15 Dec 2026: two
// turns queued to a closed chat started 8 s after the link). The app comes to the front even with `open -g`. A chat the
// app has open runs its queue while another chat is on screen (same day: started in 6 s), so this is needed only once
// the app has closed the chat.
fn open_chat(id: &str) -> bool {
    std::process::Command::new("/usr/bin/open")
        .args(["-g", &chat_link(id)])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
const QUEUE_TURN_SECS: u64 = 20 * 60;
const QUEUE_MAX_SECS: u64 = 4 * 60 * 60;

// One turn in a chat the ChatGPT app holds open: `codex queue` hands it the words (Codex's own queue, ~/.codex
// queue_1.sqlite), the app's Codex runs the turn with that chat's own settings, and the answer is read back from the
// chat's rollout: the task_started whose turn_trigger is "queue" after the lines seen before, then the task_complete
// with its turn_id (proved on the MacBook Pro, 5 Dec 2026: answered in 4 s). Queued words are text only.
pub async fn queue_own(bin: &Path, chat: &crate::cxchat::Chat, words: &str) -> Result<Run> {
    // A mark of its own at the end, so the answer is read from this turn and never from another with the same words.
    let mark = format!("(Wayza turn {:x}{:x})", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let words = &format!("{words}\n\n{mark}");
    let before = crate::cxchat::lines(&chat.file).len();
    let out = Command::new(bin)
        .args(["queue", "--thread", &chat.id, "--message", words])
        .env_remove("OPENAI_API_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr);
        bail!("Codex stopped: {}", e.lines().filter(|l| !l.starts_with("WARNING")).last().unwrap_or("").trim());
    }
    let head = mark.clone();
    let started = std::time::Instant::now();
    let mut free_since = std::time::Instant::now();
    let mut moved_at = std::time::Instant::now();
    let mut seen = before;
    let mut turn: Option<String> = None;
    let mut opened = false;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let lines = crate::cxchat::lines(&chat.file);
        if lines.len() != seen {
            seen = lines.len();
            moved_at = std::time::Instant::now();
        }
        if let Some(r) = queued_answer(&lines[before.min(lines.len())..], &head, &mut turn) {
            return r;
        }
        // Another turn still running in this chat (a long job, or the person's own) goes first: ours waits behind it in
        // Codex's queue, and the 90 s to start count only from when that chat is free.
        if turn.is_none() && turn_open(&lines) {
            free_since = std::time::Instant::now();
        }
        // Not started in a free chat: the ChatGPT app may have closed it, so open it there once, and give it the full
        // time to start from then.
        if turn.is_none() && !opened && free_since.elapsed().as_secs() > QUEUE_OPEN_SECS {
            opened = true;
            if open_chat(&chat.id) {
                free_since = std::time::Instant::now();
            }
        }
        if turn.is_none() && free_since.elapsed().as_secs() > QUEUE_START_SECS {
            bail!("The ChatGPT app didn't start my turn.");
        }
        if moved_at.elapsed().as_secs() > QUEUE_TURN_SECS {
            bail!("Codex stopped: nothing new in 20 minutes.");
        }
        if started.elapsed().as_secs() > QUEUE_MAX_SECS {
            bail!("Codex stopped: no answer after 4 hours.");
        }
    }
}

// From the lines a queued turn added: its answer once done, an error if it stopped, or None while it runs. `turn` keeps
// the turn found so far: a queued task_started whose user message holds our turn's own mark.
// A turn started in this chat that hasn't ended yet: the last task_started with no task_complete or turn_aborted after it.
pub fn turn_open(lines: &[String]) -> bool {
    let mut open: Option<String> = None;
    for l in lines {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        if v["type"] != "event_msg" {
            continue;
        }
        let p = &v["payload"];
        match p["type"].as_str() {
            Some("task_started") => open = Some(p["turn_id"].as_str().unwrap_or("").to_string()),
            Some("task_complete") | Some("turn_aborted") => {
                let id = p["turn_id"].as_str();
                if id.is_none() || id == open.as_deref() {
                    open = None;
                }
            }
            _ => {}
        }
    }
    open.is_some()
}
pub fn queued_answer(lines: &[String], head: &str, turn: &mut Option<String>) -> Option<Result<Run>> {
    let mut pending: Option<String> = None;
    for l in lines {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        let p = &v["payload"];
        if v["type"] != "event_msg" {
            continue;
        }
        match p["type"].as_str() {
            Some("task_started") if turn.is_none() && p["turn_attribution"]["turn_trigger"] == "queue" => {
                pending = p["turn_id"].as_str().map(str::to_string);
            }
            Some("item_completed") if turn.is_none() && pending.is_some() && p["item"]["type"] == "UserMessage" => {
                let text = p["item"]["content"][0]["text"].as_str().unwrap_or("");
                if text.contains(head.trim()) {
                    *turn = pending.take();
                } else {
                    pending = None;
                }
            }
            Some("task_complete") if turn.is_some() && p["turn_id"].as_str() == turn.as_deref() => {
                let text = p["last_agent_message"].as_str().unwrap_or("").trim().to_string();
                return Some(Ok(Run { text, session: None }));
            }
            Some("turn_aborted") if turn.is_some() && (p["turn_id"].is_null() || p["turn_id"].as_str() == turn.as_deref()) => {
                return Some(Err(anyhow::anyhow!("Codex stopped: the turn was stopped in the ChatGPT app.")));
            }
            _ => {}
        }
    }
    None
}

async fn run_child(mut cmd: Command) -> Result<Run> {
    let mut child = cmd.spawn()?;
    // stderr is read alongside stdout: a person's own chat loads their own MCP servers, which can write more than a pipe
    // holds, and Codex would stall writing it while this waits on stdout.
    let err_task = child.stderr.take().map(|mut e| {
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut b = Vec::new();
            let _ = e.read_to_end(&mut b).await;
            String::from_utf8_lossy(&b).into_owned()
        })
    });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let (mut text, mut session, mut failed): (Option<String>, Option<String>, Option<String>) = (None, None, None);
    while let Some(line) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v["type"].as_str() {
            Some("thread.started") => session = v["thread_id"].as_str().map(str::to_string),
            Some("item.completed") if v["item"]["type"] == "agent_message" => text = v["item"]["text"].as_str().map(str::to_string),
            Some("turn.failed") => failed = v["error"]["message"].as_str().map(str::to_string).or(Some("Codex stopped.".into())),
            Some("error") => failed = v["message"].as_str().map(str::to_string).or(failed),
            _ => {}
        }
    }
    let status = child.wait().await?;
    let err = match err_task { Some(t) => t.await.unwrap_or_default(), None => String::new() };
    let why = failed.clone().unwrap_or_default() + " " + err.lines().filter(|l| !l.starts_with("WARNING")).last().unwrap_or("");
    // Its ChatGPT sign-in for rooms has ended: the room shows it signed out (MacSignedOutCodex1).
    if text.is_none() && (why.contains("401") || why.contains("Unauthorized") || why.to_lowercase().contains("not logged in") || why.contains("codex login")) {
        bail!(SignedOut(why.trim().to_string()));
    }
    if let Some(f) = failed.filter(|_| text.is_none()) {
        bail!("{}", f);
    }
    if !status.success() && text.is_none() {
        bail!("Codex stopped: {}", why.trim());
    }
    Ok(Run { text: text.unwrap_or_default().trim().to_string(), session })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_a_queued_answer() {
        let words = "(Wayza turn 1f)";
        let ev = |p: &str| format!("{{\"type\":\"event_msg\",\"payload\":{p}}}");
        let other = vec![
            ev(r#"{"type":"task_started","turn_id":"a","turn_attribution":{"turn_trigger":"queue"}}"#),
            ev(r#"{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"someone else's"}]}}"#),
            ev(r#"{"type":"task_complete","turn_id":"a","last_agent_message":"not ours"}"#),
        ];
        let mut t = None;
        assert!(queued_answer(&other, words, &mut t).is_none());
        let mut ours = other.clone();
        ours.extend([
            ev(r#"{"type":"task_started","turn_id":"b","turn_attribution":{"turn_trigger":"queue"}}"#),
            "{\"type\":\"turn_context\",\"payload\":{}}".to_string(),
            ev(r#"{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"From Wayza: are you there?\\n\\n(Wayza turn 1f)"}]}}"#),
        ]);
        let mut t = None;
        assert!(queued_answer(&ours, words, &mut t).is_none());
        assert_eq!(t.as_deref(), Some("b"));
        ours.push(ev(r#"{"type":"task_complete","turn_id":"b","last_agent_message":" Yes. "}"#));
        let mut t = None;
        assert_eq!(queued_answer(&ours, words, &mut t).unwrap().unwrap().text, "Yes.");
        let mut stopped = ours[..6].to_vec();
        stopped.push(ev(r#"{"type":"turn_aborted","turn_id":"b"}"#));
        let mut t = None;
        assert!(queued_answer(&stopped, words, &mut t).unwrap().is_err());
    }
    #[test]
    fn sees_a_turn_still_running() {
        let ev = |p: &str| format!("{{\"type\":\"event_msg\",\"payload\":{p}}}");
        let mut l = vec![ev(r#"{"type":"task_started","turn_id":"a","turn_attribution":{"turn_trigger":"queue"}}"#)];
        assert!(turn_open(&l), "a job's long turn still running");
        l.push(ev(r#"{"type":"task_complete","turn_id":"a","last_agent_message":"done"}"#));
        assert!(!turn_open(&l), "ended");
        l.push(ev(r#"{"type":"task_started","turn_id":"b"}"#));
        assert!(turn_open(&l));
        l.push(ev(r#"{"type":"turn_aborted","turn_id":null}"#));
        assert!(!turn_open(&l), "stopped in the app");
    }
    #[test]
    fn links_to_the_chat() {
        assert_eq!(chat_link("01a24585-5b27-79c2-a5cc-34b03b2c0f75"), "codex://threads/01a24585-5b27-79c2-a5cc-34b03b2c0f75");
        assert_eq!(chat_link("a/../b?x=1"), "codex://threads/abx1", "only the id's own characters");
    }
    #[test]
    fn toml_strings_escape() {
        assert_eq!(toml("a\"b\nc"), "\"a\\\"b\\nc\"");
    }
}

#[cfg(test)]
mod find_tests {
    #[test]
    fn skips_a_codex_that_will_not_run() {
        let d = std::env::temp_dir().join(format!("wz-cx-{}", std::process::id()));
        let (bad, good) = (d.join("bad"), d.join("good"));
        for (dir, code) in [(&bad, 1), (&good, 0)] {
            std::fs::create_dir_all(dir).unwrap();
            let f = dir.join("codex");
            std::fs::write(&f, format!("#!/bin/sh\nexit {code}\n")).unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:{}:/usr/bin:/bin", bad.display(), good.display());
        assert_eq!(super::find(&path), Some(good.join("codex")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
