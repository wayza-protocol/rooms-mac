// Your own Codex chats on this Mac, for an AI that answers from one (Graham approved boards C1-C9, 4 Dec 2026 22:57Z;
// wayza.com codex-chats.js). Unlike the rooms' own Codex home (codex.rs), this reads your own: CODEX_HOME, or ~/.codex.
// Only what the setup page needs leaves this file: each chat's id, title, folder and when it was last used. wayza.com
// gets only the title of the one you pick; the id and folder stay in the app's own state on this Mac.
//
// What Codex keeps (openai/codex codex-rs/rollout, checked 4 Dec 2026): each chat is a rollout file under
// sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl (or .jsonl.zst, compressed) whose first line is its session_meta (id, cwd, originator); names you
// gave chats are appended to session_index.jsonl ({id, thread_name, updated_at}, newest wins); history.jsonl has your
// messages ({session_id, ts, text}).

use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

// How many chats the setup page lists, newest first.
const LIST_MAX: usize = 30;
// A chat written to this recently, by anything but this app, is taken to be open and in use in Codex (C9).
pub const BUSY_SECS: u64 = 120;

pub fn user_home() -> PathBuf {
    match std::env::var("CODEX_HOME") {
        Ok(h) if !h.trim().is_empty() => PathBuf::from(h),
        _ => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".codex"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub file: PathBuf,
    pub used: SystemTime,
    // Which program made it: "Codex Desktop" for a chat made in the ChatGPT app's Codex.
    pub origin: String,
}

fn rollouts(dir: &Path, out: &mut Vec<(SystemTime, PathBuf)>, depth: u8) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 3 {
            rollouts(&p, out, depth + 1);
        } else if p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("rollout-") && (n.ends_with(".jsonl") || n.ends_with(".jsonl.zst"))).unwrap_or(false) {
            if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                out.push((m, p));
            }
        }
    }
}

// The first line of a rollout: its id, folder and which program started it. A session_meta line carries the base
// instructions, so it can be long: up to 4 MB of it is read.
// Codex can keep a chat compressed (rollout-….jsonl.zst, its local_thread_store_compression setting): most of Graham's
// were, 5 Dec 2026, so the page listed hardly any. Those are read through a zstd decoder.
fn meta(file: &Path) -> Option<(String, String, String)> {
    use std::io::Read as _;
    let f = std::fs::File::open(file).ok()?;
    let r: Box<dyn std::io::Read> = if file.extension().map(|e| e == "zst").unwrap_or(false) {
        Box::new(ruzstd::decoding::StreamingDecoder::new(f).ok()?)
    } else {
        Box::new(f)
    };
    let mut b = Vec::new();
    BufReader::new(r.take(4 << 20)).read_until(b'\n', &mut b).ok()?;
    let v: Value = serde_json::from_slice(&b).ok()?;
    let p = if v["type"] == "session_meta" { &v["payload"] } else { &v };
    let id = p["id"].as_str()?.to_string();
    Some((id, p["cwd"].as_str().unwrap_or("").to_string(), p["originator"].as_str().unwrap_or("").to_string()))
}

// Names you gave your chats: the newest non-empty one for each id.
fn names(home: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Ok(t) = std::fs::read_to_string(home.join("session_index.jsonl")) {
        for l in t.lines() {
            let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
            if let (Some(id), Some(n)) = (v["id"].as_str(), v["thread_name"].as_str()) {
                if !n.trim().is_empty() {
                    out.insert(id.to_string(), n.trim().to_string());
                }
            }
        }
    }
    out
}
// For a chat you never named: your first message in it.
fn firsts(home: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Ok(f) = std::fs::File::open(home.join("history.jsonl")) {
        for l in BufReader::new(f).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
            if let (Some(id), Some(t)) = (v["session_id"].as_str(), v["text"].as_str()) {
                out.entry(id.to_string()).or_insert_with(|| t.to_string());
            }
        }
    }
    out
}
pub fn short(t: &str, n: usize) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n - 1).collect::<String>().trim_end()) }
}

// Your chats, newest first. Runs of `codex exec` (no person typing in them) are left out.
pub fn list(home: &Path) -> Vec<Chat> {
    let mut files = Vec::new();
    rollouts(&home.join("sessions"), &mut files, 0);
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let (named, first) = (names(home), firsts(home));
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (used, file) in files {
        if out.len() >= LIST_MAX {
            break;
        }
        let Some((id, cwd, origin)) = meta(&file) else { continue };
        if origin == "codex_exec" || !seen.insert(id.clone()) {
            continue;
        }
        let title = named.get(&id).cloned().or_else(|| first.get(&id).map(|t| short(t, 60))).unwrap_or_else(|| "Untitled chat".into());
        out.push(Chat { id, title, cwd, file, used, origin });
    }
    out
}
pub fn find(home: &Path, id: &str) -> Option<Chat> {
    // The newest files first: a chat in use is near the top.
    let mut files = Vec::new();
    rollouts(&home.join("sessions"), &mut files, 0);
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let named = names(home);
    for (used, file) in files {
        if !file.file_name().and_then(|n| n.to_str()).map(|n| n.contains(id)).unwrap_or(false) {
            continue;
        }
        let Some((fid, cwd, origin)) = meta(&file) else { continue };
        if fid == id {
            let title = named.get(id).cloned().unwrap_or_default();
            return Some(Chat { id: fid, title, cwd, file, used, origin });
        }
    }
    None
}
// Written to in the last BUSY_SECS, and not by this app's own last run: you're using it in Codex (C9).
pub fn busy(chat: &Chat, ours_until: Option<SystemTime>) -> bool {
    let Ok(m) = std::fs::metadata(&chat.file).and_then(|m| m.modified()) else { return false };
    if ours_until.map(|t| m <= t + Duration::from_secs(5)).unwrap_or(false) {
        return false;
    }
    SystemTime::now().duration_since(m).map(|d| d.as_secs() < BUSY_SECS).unwrap_or(true)
}
// A chat made in the ChatGPT app's Codex. While that app is open it holds the chat as its one writer, so `codex exec
// resume` is refused ("already has an active writer", 5 Dec 2026) and a turn goes in through Codex's queue instead.
pub fn in_app(chat: &Chat) -> bool {
    chat.origin.to_lowercase().contains("desktop")
}

// Every line of a rollout, compressed or not.
pub fn lines(file: &Path) -> Vec<String> {
    let Ok(f) = std::fs::File::open(file) else { return Vec::new() };
    let r: Box<dyn std::io::Read> = if file.extension().map(|e| e == "zst").unwrap_or(false) {
        match ruzstd::decoding::StreamingDecoder::new(f) {
            Ok(d) => Box::new(d),
            Err(_) => return Vec::new(),
        }
    } else {
        Box::new(f)
    };
    BufReader::new(r).lines().map_while(Result::ok).collect()
}

// What the chat itself may do on this Mac, from its newest turn_context: "read", "files" or "all", as on the setup page.
// A turn sent through the queue runs with the chat's own settings in the ChatGPT app, never Wayza's, so this is checked
// before each one.
pub fn access_of(lines: &[String]) -> Option<&'static str> {
    lines.iter().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|v| v["type"] == "turn_context").map(|v| {
        match v["payload"]["sandbox_policy"]["type"].as_str() {
            Some("read-only") => "read",
            Some("workspace-write") => "files",
            _ => "all",
        }
    })
}
pub fn access_rank(a: &str) -> u8 {
    match a {
        "read" => 0,
        "files" => 1,
        _ => 2,
    }
}

// "~/code/wayza" for the page.
pub fn tilde(p: &str) -> String {
    let h = std::env::var("HOME").unwrap_or_default();
    if !h.is_empty() && (p == h || p.starts_with(&format!("{h}/"))) { format!("~{}", &p[h.len()..]) } else { p.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_named_and_unnamed_chats_newest_first_without_exec_runs() {
        let d = std::env::temp_dir().join(format!("wz-cxl-{}", std::process::id()));
        let day = d.join("sessions/2026/12/04");
        std::fs::create_dir_all(&day).unwrap();
        let write = |id: &str, origin: &str| {
            let f = day.join(format!("rollout-2026-12-04T21-40-00-{id}.jsonl"));
            std::fs::write(&f, format!("{{\"timestamp\":\"x\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/Users/g/code/wayza\",\"originator\":\"{origin}\"}}}}\n{{\"type\":\"event_msg\"}}\n")).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        };
        write("aaa", "codex_desktop");
        write("bbb", "codex_cli_rs");
        write("ccc", "codex_exec");
        let z = format!("{{\"timestamp\":\"x\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"zzz\",\"cwd\":\"/Users/g/zipped\",\"originator\":\"codex_desktop\"}}}}\n{{\"type\":\"event_msg\"}}\n");
        std::fs::write(day.join("rollout-2026-12-03T10-00-00-zzz.jsonl.zst"), ruzstd::encoding::compress_to_vec(z.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest)).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(86_400);
        std::fs::File::options().write(true).open(day.join("rollout-2026-12-03T10-00-00-zzz.jsonl.zst")).unwrap().set_modified(old).unwrap();
        std::fs::write(d.join("session_index.jsonl"), "{\"id\":\"aaa\",\"thread_name\":\"Old name\",\"updated_at\":\"x\"}\n{\"id\":\"aaa\",\"thread_name\":\"Wayza release walks\",\"updated_at\":\"y\"}\n").unwrap();
        std::fs::write(d.join("history.jsonl"), "{\"session_id\":\"bbb\",\"ts\":1,\"text\":\"Fix the   sign-in page please\"}\n").unwrap();
        let l = list(&d);
        assert_eq!(l.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["bbb", "aaa", "zzz"]);
        assert_eq!(l[2].cwd, "/Users/g/zipped", "a compressed chat is read too");
        assert_eq!(find(&d, "zzz").map(|c| c.cwd), Some("/Users/g/zipped".to_string()));
        assert_eq!(l[0].title, "Fix the sign-in page please");
        assert_eq!(l[1].title, "Wayza release walks");
        assert_eq!(l[1].cwd, "/Users/g/code/wayza");
        let c = find(&d, "aaa").unwrap();
        assert!(busy(&c, None), "just written: in use");
        assert!(!busy(&c, Some(SystemTime::now())), "written by our own run: not in use");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn access_from_the_newest_turn_context() {
        let l = |t: &str| format!("{{\"type\":\"turn_context\",\"payload\":{{\"sandbox_policy\":{{\"type\":\"{t}\"}}}}}}");
        assert_eq!(access_of(&[]), None);
        assert_eq!(access_of(&[l("read-only")]), Some("read"));
        assert_eq!(access_of(&[l("read-only"), "{}".into(), l("danger-full-access")]), Some("all"));
        assert_eq!(access_of(&[l("workspace-write")]), Some("files"));
        assert_eq!(access_of(&[l("external-sandbox")]), Some("all"));
        assert!(access_rank("all") > access_rank("read"));
    }
    #[test]
    fn short_titles() {
        assert_eq!(short("a  b\nc", 10), "a b c");
        assert_eq!(short("abcdefghijkl", 6), "abcde…");
    }
}
