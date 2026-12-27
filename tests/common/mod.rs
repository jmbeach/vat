//! Shared harness for black-box `vat init` tests. Spawns the real binary;
//! prompts are exercised through a pseudo-terminal provided by `script(1)`.
#![allow(dead_code)] // each test crate uses a different subset

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use tempfile::TempDir;

pub const MARKER: &str = "<!-- vat:agent-instructions -->";

pub struct World {
    pub tmp: TempDir,
}

impl World {
    pub fn new() -> World {
        World {
            tmp: TempDir::new().expect("create tempdir"),
        }
    }

    /// A project whose `backlog/` predates the agent-instructions feature.
    pub fn initialized() -> World {
        let w = World::new();
        ok(&w.vat(&["init", "abc", "--no-agent-instructions"]));
        w
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.tmp.path().join(rel)
    }

    pub fn write(&self, rel: &str, text: &str) {
        std::fs::write(self.path(rel), text).expect("write fixture");
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    }

    pub fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(self.tmp.path())
            .env_clear()
            .env("XDG_CONFIG_HOME", self.path("xdg"))
            .env("HOME", self.path("home"));
        if let Some(path) = std::env::var_os("PATH") {
            cmd.env("PATH", path);
        }
        cmd
    }

    pub fn vat(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_vat"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("vat binary runs")
    }

    /// Run `vat <args>` on a pseudo-terminal, typing `input` once the `[y/N]`
    /// prompt appears (never, if it doesn't).
    pub fn vat_tty(&self, args: &[&str], input: &str) -> Output {
        self.vat_tty_steps(args, &[("[y/N] ", input)])
    }

    /// Run `vat <args>` on a pseudo-terminal. For each `(prompt, input)` in
    /// turn, wait for `prompt` to appear after the previous one, then type
    /// `input`. The terminal merges stdout and stderr, so both end up in the
    /// output's stdout.
    pub fn vat_tty_steps(&self, args: &[&str], steps: &[(&str, &str)]) -> Output {
        let bin = env!("CARGO_BIN_EXE_vat");
        let mut cmd = self.command("script");
        if cfg!(target_os = "linux") {
            let line = format!("'{bin}' {}", args.join(" "));
            cmd.args(["-qec", &line, "/dev/null"]);
        } else {
            cmd.args(["-q", "/dev/null", bin]).args(args);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("script(1) runs");
        // Held until vat exits: closing it early would send end-of-input.
        let mut stdin = child.stdin.take().expect("piped stdin");
        let mut pipe = child.stdout.take().expect("piped stdout");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0; 1024];
            while let Ok(n @ 1..) = pipe.read(&mut buf) {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        let mut steps = steps.iter();
        let mut next = steps.next();
        let mut searched = 0;
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(bytes) => seen.extend(bytes),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    child.kill().expect("kill script(1)");
                    child.wait().expect("reap script(1)");
                    panic!("timed out; saw {:?}", String::from_utf8_lossy(&seen));
                }
            }
            while let Some((prompt, input)) = next {
                let rest = String::from_utf8_lossy(&seen[searched..]).into_owned();
                let Some(at) = rest.find(prompt) else { break };
                searched += at + prompt.len();
                stdin.write_all(input.as_bytes()).expect("type input");
                next = steps.next();
            }
        }
        Output {
            status: child.wait().expect("script(1) finishes"),
            stdout: seen,
            stderr: Vec::new(),
        }
    }

    /// Every file under `backlog/`, by path, with its contents.
    pub fn backlog_snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).expect("read dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk(&path, into);
                } else {
                    let bytes = std::fs::read(&path).expect("read file");
                    into.insert(path, bytes);
                }
            }
        }
        let mut files = BTreeMap::new();
        walk(&self.path("backlog"), &mut files);
        files
    }

    pub fn has_section(&self, rel: &str) -> bool {
        self.path(rel).exists() && self.read(rel).contains(MARKER)
    }
}

pub fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

pub fn ok(out: &Output) {
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        stdout(out),
        stderr(out)
    );
}
