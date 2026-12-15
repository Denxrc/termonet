//! Bounded subprocess execution with timeout, pipe-deadlock prevention, and process-group reaping.

use std::io::{self, ErrorKind, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum captured stdout/stderr bytes per bounded command invocation (1 MiB).
const MAX_PIPE_BYTES: usize = 1024 * 1024;
/// Maximum concurrent background threads allowed for detached reload hooks.
const MAX_DETACHED_HOOKS: usize = 16;

static ACTIVE_DETACHED_HOOKS: AtomicUsize = AtomicUsize::new(0);

/// Captured exit status and bounded stdout/stderr from `run_command_with_timeout`.
#[derive(Debug, Clone)]
pub struct BoundedOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

struct DetachedHookSlot;

impl DetachedHookSlot {
    fn try_acquire() -> Option<Self> {
        let mut current = ACTIVE_DETACHED_HOOKS.load(Ordering::Acquire);
        loop {
            if current >= MAX_DETACHED_HOOKS {
                return None;
            }
            match ACTIVE_DETACHED_HOOKS.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for DetachedHookSlot {
    fn drop(&mut self) {
        ACTIVE_DETACHED_HOOKS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn read_pipe_bounded<R: Read>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < max_bytes {
                    let remaining = max_bytes - out.len();
                    out.extend_from_slice(&buf[..n.min(remaining)]);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    out
}

fn configure_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}

fn kill_pgid(pid: u32) {
    #[cfg(unix)]
    {
        if let Ok(pgid) = libc::pid_t::try_from(pid)
            && pgid > 0
        {
            // SAFETY: `pid` is the dedicated process group ID created via `.process_group(0)`
            // on our spawned child. When invoked either before `child.wait()` or while a pipe
            // remains held open by a grandchild after leader exit, at least one member of the
            // group is still alive so the kernel has not recycled `pgid`. Signaling `-pgid`
            // terminates the process group.
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn kill_process_tree(child: &mut Child) {
    kill_pgid(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

fn wait_child_in_group_with_timeout(mut child: Child, timeout: Duration) -> bool {
    let start = Instant::now();
    let mut sleep_us = 500u64;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    kill_process_tree(&mut child);
                    return false;
                }
                thread::sleep(Duration::from_micros(sleep_us));
                sleep_us = (sleep_us * 2).min(10_000);
            }
            Err(_) => {
                kill_process_tree(&mut child);
                return false;
            }
        }
    }
}

/// Runs `cmd` with piped stdio drained on concurrent reader threads and enforces `timeout`.
/// Kills the spawned process group and reaps the child if the deadline expires.
pub fn run_command_with_timeout(cmd: &mut Command, timeout: Duration) -> io::Result<BoundedOutput> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_process_group(cmd);

    let mut child = cmd.spawn()?;
    let pgid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (tx_out, rx_out) = mpsc::channel();
    thread::spawn(move || {
        let data = stdout_pipe
            .map(|p| read_pipe_bounded(p, MAX_PIPE_BYTES))
            .unwrap_or_default();
        let _ = tx_out.send(data);
    });
    let (tx_err, rx_err) = mpsc::channel();
    thread::spawn(move || {
        let data = stderr_pipe
            .map(|p| read_pipe_bounded(p, MAX_PIPE_BYTES))
            .unwrap_or_default();
        let _ = tx_err.send(data);
    });

    let start = Instant::now();
    let mut sleep_us = 500u64;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    kill_process_tree(&mut child);
                    break Err(io::Error::new(
                        ErrorKind::TimedOut,
                        format!("Command timed out after {:?}", timeout),
                    ));
                }
                thread::sleep(Duration::from_micros(sleep_us));
                sleep_us = (sleep_us * 2).min(10_000);
            }
            Err(e) => {
                kill_process_tree(&mut child);
                break Err(e);
            }
        }
    };

    let st = match status {
        Ok(st) => st,
        Err(e) => {
            let drain_wait = Duration::from_millis(250);
            let _ = rx_out.recv_timeout(drain_wait);
            let _ = rx_err.recv_timeout(drain_wait);
            return Err(e);
        }
    };

    let deadline = start + timeout;
    let wait_pipe = |rx: &mpsc::Receiver<Vec<u8>>| -> std::result::Result<Vec<u8>, ()> {
        let rem = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(rem) {
            Ok(buf) => Ok(buf),
            Err(RecvTimeoutError::Disconnected) => Ok(Vec::new()),
            Err(RecvTimeoutError::Timeout) => Err(()),
        }
    };

    let stdout = match wait_pipe(&rx_out) {
        Ok(buf) => buf,
        Err(()) => {
            kill_pgid(pgid);
            let _ = rx_out.recv_timeout(Duration::from_millis(250));
            let _ = rx_err.recv_timeout(Duration::from_millis(250));
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                format!("Command timed out draining output after {:?}", timeout),
            ));
        }
    };
    let stderr = match wait_pipe(&rx_err) {
        Ok(buf) => buf,
        Err(()) => {
            kill_pgid(pgid);
            let _ = rx_err.recv_timeout(Duration::from_millis(250));
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                format!("Command timed out draining output after {:?}", timeout),
            ));
        }
    };

    Ok(BoundedOutput {
        status: st,
        stdout,
        stderr,
    })
}

/// Executes a shell command synchronously in its own process group with a strict timeout.
pub fn run_shell_in_process_group(cmd: &str, timeout: Duration) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }

    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(trimmed)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    configure_process_group(&mut command);

    match command.spawn() {
        Ok(child) => wait_child_in_group_with_timeout(child, timeout),
        Err(_) => false,
    }
}

/// Spawns a shell command in its own process group and reaps it on a bounded background thread.
/// Returns `false` if the command is empty, fails to spawn, or the active thread cap is reached.
pub fn spawn_shell_detached_bounded(cmd: &str, timeout: Duration) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }

    let Some(slot) = DetachedHookSlot::try_acquire() else {
        return false;
    };

    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(trimmed)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    configure_process_group(&mut command);

    let child = match command.spawn() {
        Ok(c) => c,
        Err(_) => return false,
    };

    thread::spawn(move || {
        let _slot = slot;
        let _ = wait_child_in_group_with_timeout(child, timeout);
    });
    true
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
