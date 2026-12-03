// The person's own Gemini, through the Antigravity CLI (`agy`) they installed on this computer, with their own Google
// sign-in (3 Dec 2026: Graham's "@Gemini are you awake?" went unanswered, because nothing could run a Gemini). Google's
// Antigravity FAQ allows the unmodified CLI to be run "as a tool or subagent from another harness"; the app never sees
// the sign-in and never installs agy: it only runs `agy -p` and reads what it says. Gemini CLI's own Google sign-in
// stopped serving personal accounts on 18 Jun 2026, so agy is the subscription route.
//
// In a room anyone can talk to it, so it answers in words only: the app posts its answer. agy has no flag to leave out
// the person's own plugins and MCP servers (one may be signed in to Wayza as another AI), so each run gets a home of its
// own (HOME) holding only a link to the login Keychain, where agy keeps its Google sign-in: none of their plugins, the
// same sign-in (tried on agy 1.5.23, 3 Dec 2026). Every tool is denied for the run (--settings): no commands, files, URLs
// or MCP; its built-in web search still answers. Plain agy and --sandbox both ran a shell command a room asked for.
// agy opens a browser sign-in when its quiet hourly renewal fails (it runs `open` from PATH; 3 Dec 2026 that put a
// Google sign-in tab in Graham's Safari), so every run gets a PATH whose `open` and `xdg-open` only fail, and BROWSER
// set to the same: agy then can't reach a browser, the run fails, and the app says the sign-in needs him. Each turn
// first asks `agy usage --json` (exit 1 when signed out) and never runs when it says no.
// Room tools (ask, answer an ask) aren't given to Gemini yet: agy's MCP configs can't take a per-turn pass (named gap).

use crate::claude::{Image, Run, SignedOut, State, Tools};
use anyhow::{bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::process::Command;


fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

// The run's own HOME: only Library/Keychains, linked to the person's, so agy finds its sign-in and nothing else of theirs.
pub fn prepare_home(run_home: &Path) -> Result<()> {
    let lib = run_home.join("Library");
    std::fs::create_dir_all(&lib)?;
    let link = lib.join("Keychains");
    if std::fs::symlink_metadata(&link).is_err() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(home().join("Library/Keychains"), &link)?;
    }
    // The run's browser launchers: each one only fails. Rewritten every time, so nothing else can sit in their place.
    let bin = no_browser_dir(run_home);
    std::fs::create_dir_all(&bin)?;
    for name in ["open", "xdg-open"] {
        let f = bin.join(name);
        std::fs::write(&f, "#!/bin/sh\nexit 1\n")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn no_browser_dir(run_home: &Path) -> PathBuf {
    run_home.join("no-browser")
}

// PATH for a run: the failing launchers first, then the person's own PATH.
pub fn run_path(path: &str, run_home: &Path) -> String {
    format!("{}:{path}", no_browser_dir(run_home).display())
}

fn browser(run_home: &Path) -> PathBuf {
    no_browser_dir(run_home).join("open")
}

pub fn find(path: &str) -> Option<PathBuf> {
    let h = home();
    let mut places: Vec<PathBuf> = path.split(':').filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("agy")).collect();
    places.extend([h.join(".local/bin/agy"), "/opt/homebrew/bin/agy".into(), "/usr/local/bin/agy".into()]);
    places.into_iter().find(|p| p.is_file())
}

// Signed in: `agy usage --json` exits 0 (it asks Google, so a few seconds). Asked at most every 10 minutes, off the
// caller's thread; until the first answer agy counts as signed in, and a turn that finds it signed out says so.
static SIGNED_IN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ask_signed_in(bin: PathBuf, path: String, run_home: PathBuf) {
    if ASKING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let ok = prepare_home(&run_home).is_ok()
            && std::process::Command::new(&bin)
                .args(["usage", "--json"])
                .env("PATH", run_path(&path, &run_home))
                .env("BROWSER", browser(&run_home))
                .env("HOME", &run_home)
                .env_remove("GEMINI_API_KEY")
                .env_remove("GOOGLE_API_KEY")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|mut c| {
                    // At most 20 s: one waiting on a sign-in it can't open is ended, and counts as signed out.
                    let until = Instant::now() + Duration::from_secs(20);
                    loop {
                        match c.try_wait() {
                            Ok(Some(s)) => return s.success(),
                            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(200)),
                            _ => {
                                let _ = c.kill();
                                let _ = c.wait();
                                return false;
                            }
                        }
                    }
                })
                .unwrap_or(false);
        *SIGNED_IN.lock().unwrap() = Some((Instant::now(), ok));
        ASKING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

pub fn state(path: &str, run_home: &Path) -> State {
    let Some(bin) = find(path) else { return State::Missing };
    let known = *SIGNED_IN.lock().unwrap();
    if known.map(|(at, _)| at.elapsed() > Duration::from_secs(600)).unwrap_or(true) {
        ask_signed_in(bin, path.to_string(), run_home.to_path_buf());
    }
    match known {
        Some((_, false)) => State::SignedOut,
        _ => State::Ready,
    }
}

// A turn that worked proves the sign-in; one that found it ended says so at once.
pub fn mark_signed_in(ok: bool) {
    *SIGNED_IN.lock().unwrap() = Some((Instant::now(), ok));
}

// What agy's sign-in looks like on disk now (never the secret): Antigravity's sign-in marker, rewritten by a new sign-in.
pub fn signin_mark() -> String {
    let f = home().join("Library/Application Support/Antigravity/credential-user-scope");
    std::fs::metadata(f).and_then(|m| m.modified()).map(|t| format!("{t:?}")).unwrap_or_default()
}

// agy's own words for a sign-in that has ended.
fn signin_ended(why: &str) -> bool {
    let w = why.to_lowercase();
    ["not signed in", "not logged in", "authentication expired", "log back in", "please log in", "login required", "unauthenticated", "interactive oauth", "oauth flow", "authorization code", "401"].iter().any(|x| w.contains(x))
}

// Every tool denied, for every run (agy's rule names; `*` alone isn't a rule): the answer is words only.
const DENY_ALL: &str = r#"{"permissions":{"deny":["command(*)","write_file(*)","read_file(*)","read_url(*)","execute_url(*)","mcp(*)"]}}"#;
// A quick model first (about 7 s for a short answer, 3 Dec 2026); the lightest one if that one is busy or gone.
const MODELS: [&str; 2] = ["gemini-4-carbon-low", "gemini-4-hydrogen-low"];

// Signed in now, asked of agy itself: never a run that would open a browser sign-in.
async fn signed_in_now(bin: &Path, path: &str, run_home: &Path) -> bool {
    let ask = Command::new(bin)
        .args(["usage", "--json"])
        .env("PATH", run_path(path, run_home))
        .env("BROWSER", browser(run_home))
        .env("HOME", run_home)
        .env_remove("GEMINI_API_KEY")
        .env_remove("GOOGLE_API_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    matches!(tokio::time::timeout(Duration::from_secs(20), ask).await, Ok(Ok(s)) if s.success())
}

// One turn: the instructions and the room's words in, Gemini's answer out, whole. `resume` carries on the room's own
// conversation. Photos and PDFs aren't given to it yet (a named gap): it is told they were sent.
#[allow(clippy::too_many_arguments)]
pub async fn run(path: &str, run_home: &Path, cwd: &PathBuf, system: &str, prompt: &str, images: &[Image], tools: Tools, resume: Option<&str>) -> Result<Run> {
    let Some(bin) = find(path) else { bail!("Antigravity isn't on this computer.") };
    std::fs::create_dir_all(cwd)?;
    prepare_home(run_home)?;
    if !signed_in_now(&bin, path, run_home).await {
        mark_signed_in(false);
        bail!(SignedOut("Antigravity isn't signed in on this computer.".into()));
    }
    let mut words = format!("{system}\n\n{prompt}");
    for i in images {
        let name = serde_json::to_string(&i.name).unwrap_or_default();
        match i.media_type.as_str() {
            "text/plain" => words.push_str(&format!("\n\nThe file {name} (JSON name), as sent:\n{}", i.data)),
            _ => words.push_str(&format!("\n\n(The file {name} was sent too; you can't see photos or PDFs in rooms yet, so say so if it matters.)")),
        }
    }
    words.push_str(match tools {
        Tools::Words => "\n\nAnswer in words only. You have no tools here: never offer to run, open or change anything.",
        _ => "\n\nAnswer in words only.",
    });
    let mut last = String::new();
    for model in MODELS {
        let mut cmd = Command::new(&bin);
        cmd.current_dir(cwd).env("PATH", run_path(path, run_home)).env("BROWSER", browser(run_home)).env("HOME", run_home).env_remove("GEMINI_API_KEY").env_remove("GOOGLE_API_KEY");
        cmd.args(["--output-format", "json", "--print-timeout", "180s", "--model", model, "--disable-slash-commands", "--settings", DENY_ALL]);
        if let Some(id) = resume {
            cmd.args(["--conversation", id]);
        }
        cmd.arg("-p").arg(&words).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let out = cmd.output().await?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let v: Value = serde_json::from_str(stdout.trim()).ok().or_else(|| stdout.lines().rev().find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())).unwrap_or(Value::Null);
        if v["status"] == "SUCCESS" {
            mark_signed_in(true);
            let text = v["response"].as_str().unwrap_or("").trim().to_string();
            return Ok(Run { text, session: v["conversation_id"].as_str().filter(|s| !s.is_empty()).map(str::to_string) });
        }
        let why = format!("{} {} {}", v["status"].as_str().unwrap_or(""), v["error"].as_str().unwrap_or(""), stderr.lines().last().unwrap_or("")).trim().to_string();
        if signin_ended(&why) || why.to_lowercase().contains("authentication") {
            mark_signed_in(false);
            bail!(SignedOut(why));
        }
        last = why;
        let low = last.to_lowercase();
        // Only a busy or missing model tries the next one; anything else is said as it is.
        if !(low.contains("model") || low.contains("overloaded") || low.contains("unavailable") || low.contains("429") || low.contains("503") || low.contains("capacity")) {
            break;
        }
    }
    bail!("Antigravity stopped: {last}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_a_sign_in_that_ended() {
        assert!(super::signin_ended("ERROR Authentication expired. Please log back in."));
        assert!(super::signin_ended("Error: not signed in"));
        assert!(super::signin_ended("silent auth failed, triggering interactive OAuth"));
        assert!(!super::signin_ended("ERROR model overloaded"));
    }

    #[test]
    fn a_run_can_never_open_a_browser() {
        let home = std::env::temp_dir().join(format!("wayza-gem-test-{}", std::process::id()));
        super::prepare_home(&home).unwrap();
        let path = super::run_path("/usr/bin:/bin", &home);
        assert!(path.starts_with(&*super::no_browser_dir(&home).to_string_lossy()));
        for name in ["open", "xdg-open"] {
            let st = std::process::Command::new("sh").arg("-c").arg(format!("{name} https://example.com")).env("PATH", &path).status().unwrap();
            assert!(!st.success());
        }
        let st = std::process::Command::new(super::browser(&home)).arg("https://example.com").status().unwrap();
        assert!(!st.success());
        let _ = std::fs::remove_dir_all(&home);
    }
}
