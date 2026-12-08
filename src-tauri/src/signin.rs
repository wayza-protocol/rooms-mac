// Signing Claude Code or Codex in from the Sign in button, inside this app (8 Dec 2026). It used to type the command into
// a Terminal window, and on Graham's Mac Studio that window opened empty: the command never ran and nothing said why.
// Now the app runs the sign-in itself, in a terminal of its own that nobody sees (a pseudo-terminal, which Claude Code's
// sign-in screen needs), and the maker's own sign-in page opens in the person's browser. The app reads what the sign-in
// prints, and never shows a terminal.

use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

// One sign-in running per maker: pressing Sign in again starts over, so an older page left open can't finish it twice.
static RUNNING: Mutex<Vec<(&'static str, Child)>> = Mutex::new(Vec::new());

// A sign-in running out of sight: what it has printed so far, and whether it has ended.
pub struct Running {
    pub screen: Arc<Mutex<String>>,
    pub ended: Arc<std::sync::atomic::AtomicBool>,
    who: &'static str,
}

impl Running {
    pub fn text(&self) -> String {
        self.screen.lock().unwrap().clone()
    }
    pub fn has_ended(&self) -> bool {
        self.ended.load(std::sync::atomic::Ordering::SeqCst)
    }
    // Ends the sign-in (once its token is kept, or it ran too long).
    pub fn stop(&self) {
        stop(self.who);
    }
}

fn stop(who: &'static str) {
    let mut r = RUNNING.lock().unwrap();
    r.retain_mut(|(w, c)| {
        if *w == who {
            let _ = c.kill();
            let _ = c.wait();
            false
        } else {
            true
        }
    });
}

// The script Claude Code and Codex are told to open their page with (BROWSER): it keeps the page's address for the app
// (to open again, and for the log) and opens it in the person's own browser.
pub fn opener(dir: &Path) -> std::io::Result<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("open-page.sh");
    let url = dir.join("page-url.txt");
    let q = format!("'{}'", url.display().to_string().replace('\'', "'\\''"));
    std::fs::write(&p, format!("#!/bin/sh\nprintf '%s' \"$1\" > {q}\nexec /usr/bin/open \"$1\"\n"))?;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700))?;
    Ok(p)
}

// Starts `bin args` in a pseudo-terminal 500 columns wide (so a token is never wrapped), in `dir`, with `env`.
pub fn start(who: &'static str, bin: &Path, args: &[&str], dir: &Path, env: &[(&str, &str)]) -> std::io::Result<Running> {
    stop(who);
    let (mut master, mut slave): (libc::c_int, libc::c_int) = (-1, -1);
    let ws = libc::winsize { ws_row: 50, ws_col: 500, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: openpty fills in two new descriptors, owned below.
    if unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &ws as *const _ as *mut _) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: both descriptors are new and owned only here.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    let mut cmd = Command::new(bin);
    cmd.args(args).current_dir(dir).stdin(Stdio::from(slave.try_clone()?)).stdout(Stdio::from(slave.try_clone()?)).stderr(Stdio::from(slave));
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.env("TERM", "xterm-256color");
    // SAFETY: only async-signal-safe calls between fork and exec. Its own session, with the pseudo-terminal as its
    // terminal, as a terminal window would give it.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    drop(cmd); // the app's copies of the terminal's other end close, so reading ends when the sign-in does
    let screen = Arc::new(Mutex::new(String::new()));
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (s2, e2) = (screen.clone(), ended.clone());
    let mut f = std::fs::File::from(master);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match f.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut s = s2.lock().unwrap();
                    s.push_str(&String::from_utf8_lossy(&buf[..n]));
                    // Only the last part matters (the page's address, the token, the last words): never grows unbounded.
                    if s.len() > 200_000 {
                        let cut = s.len() - 100_000;
                        let cut = (cut..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len());
                        s.drain(..cut);
                    }
                }
            }
        }
        e2.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    RUNNING.lock().unwrap().push((who, child));
    Ok(Running { screen, ended, who })
}

// What the sign-in printed, without its colours and cursor moves, for the log when it ends without signing in.
pub fn plain(screen: &str) -> String {
    let re = regex::Regex::new(r"\x1b\[[0-9;?<>=]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[78=>]").unwrap();
    let t = re.replace_all(screen, "");
    let lines: Vec<&str> = t.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(4)..].join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_out_of_sight_and_reads_what_it_prints() {
        let dir = std::env::temp_dir();
        let r = start("test", Path::new("/bin/sh"), &["-c", "[ -t 0 ] && [ -t 1 ] && echo tty-yes; stty size; echo $FOO"], &dir, &[("FOO", "bar")]).unwrap();
        for _ in 0..100 {
            if r.has_ended() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let t = r.text();
        assert!(r.has_ended());
        assert!(t.contains("tty-yes"), "{t}");
        assert!(t.contains("50 500"), "{t}");
        assert!(t.contains("bar"), "{t}");
        r.stop();
    }

    #[test]
    fn pressing_again_ends_the_first() {
        let dir = std::env::temp_dir();
        let a = start("again", Path::new("/bin/sh"), &["-c", "sleep 30"], &dir, &[]).unwrap();
        let _b = start("again", Path::new("/bin/sh"), &["-c", "sleep 30"], &dir, &[]).unwrap();
        for _ in 0..100 {
            if a.has_ended() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(a.has_ended());
        stop("again");
    }

    #[test]
    fn plain_drops_colours() {
        assert_eq!(plain("\x1b[31mOAuth error\x1b[0m\r\n\x1b]8;;x\x07\r\nPress Enter\r\n"), "OAuth error / Press Enter");
    }
}
