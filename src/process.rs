//! Bounded subprocess execution with timeout, pipe-deadlock prevention, and process-group reaping.

use std::io::{self, ErrorKind, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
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

fn kill_process_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id();
        if let Ok(pgid) = libc::pid_t::try_from(pid)
            && pgid > 0
        {
            // SAFETY: The child was spawned with `.process_group(0)`, so `pgid == child.id()`
            // is a dedicated process group owned by this process; signaling `-pgid` kills the
            // process and any grandchildren before `child.wait()` reaps the leader.
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn wait_child_in_group_with_timeout(mut child: Child, timeout: Duration) -> bool {
    let start = Instant::now();
    let mut sleep_ms = 2u64;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    kill_process_tree(&mut child);
                    return false;
                }
                thread::sleep(Duration::from_millis(sleep_ms));
                sleep_ms = (sleep_ms * 2).min(10);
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
pub fn run_command_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> io::Result<BoundedOutput> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_process_group(cmd);

    let mut child = cmd.spawn()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = thread::spawn(move || {
        stdout_pipe
            .map(|p| read_pipe_bounded(p, MAX_PIPE_BYTES))
            .unwrap_or_default()
    });
    let stderr_handle = thread::spawn(move || {
        stderr_pipe
            .map(|p| read_pipe_bounded(p, MAX_PIPE_BYTES))
            .unwrap_or_default()
    });

    let start = Instant::now();
    let mut sleep_ms = 2u64;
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
                thread::sleep(Duration::from_millis(sleep_ms));
                sleep_ms = (sleep_ms * 2).min(10);
            }
            Err(e) => {
                kill_process_tree(&mut child);
                break Err(e);
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    status.map(|st| BoundedOutput {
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
mod tests {
    use super::*;

    #[test]
    fn test_command_timeout_kills_slow_process_and_drains_large_output() {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", "head -c 131072 /dev/zero; sleep 5"]);
        let start = Instant::now();
        let res = run_command_with_timeout(&mut cmd, Duration::from_millis(200));
        let elapsed = start.elapsed();

        assert!(
            res.is_err(),
            "Timed out command must return Err: {:?}",
            res.as_ref().map(|o| o.stdout.len())
        );
        assert_eq!(res.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(
            elapsed < Duration::from_millis(1200),
            "Timeout took too long ({elapsed:?}), possible pipe deadlock"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_process_group_kills_grandchildren_on_timeout() {
        let temp_dir =
            std::env::temp_dir().join(format!("termonet_test_pgid_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        let pid_file = temp_dir.join("grandchild.pid");

        let script = format!("sleep 30 & echo $! > \"{}\"; wait", pid_file.display());
        let ok = run_shell_in_process_group(&script, Duration::from_millis(200));
        assert!(!ok);

        let pid_str = std::fs::read_to_string(&pid_file).unwrap();
        let pid: u32 = pid_str.trim().parse().unwrap();

        // Give kernel a brief moment to clean up /proc/<pid> after SIGKILL
        let proc_stat = std::path::PathBuf::from(format!("/proc/{pid}/stat"));
        let mut alive = true;
        for _ in 0..20 {
            match std::fs::read_to_string(&proc_stat) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    alive = false;
                    break;
                }
                Ok(stat) if stat.contains(") Z ") || stat.contains(") X ") => {
                    alive = false;
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        assert!(
            !alive,
            "Grandchild process {pid} survived process-group timeout kill"
        );

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
