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
    let temp_dir = std::env::temp_dir().join(format!("termonet_test_pgid_{}", std::process::id()));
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

#[cfg(unix)]
#[test]
fn test_run_command_with_timeout_handles_pipe_inheriting_grandchild() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_pipe_leak_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let pid_file = temp_dir.join("grandchild.pid");

    let mut cmd = std::process::Command::new("sh");
    cmd.args([
        "-c",
        &format!(
            "sleep 30 & echo $! > \"{}\"; echo partial",
            pid_file.display()
        ),
    ]);
    let start = Instant::now();
    let res = run_command_with_timeout(&mut cmd, Duration::from_millis(250));
    let elapsed = start.elapsed();

    assert!(res.is_err(), "Pipe-leaking grandchild must time out");
    assert_eq!(res.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    assert!(
        elapsed < Duration::from_millis(1500),
        "Pipe-leaking timeout took too long ({elapsed:?})"
    );

    let pid_str = std::fs::read_to_string(&pid_file).unwrap();
    let pid: u32 = pid_str.trim().parse().unwrap();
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
        "Pipe-inheriting grandchild {pid} survived group kill"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_drain_pipe_after_exit_allows_late_delivery_after_eof() {
    let (tx, rx) = mpsc::channel();
    let pipe_open = Arc::new(AtomicBool::new(true));
    let pipe_open_sender = Arc::clone(&pipe_open);
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        pipe_open_sender.store(false, Ordering::Release);
        let _ = tx.send(b"late-output".to_vec());
    });

    let expired_deadline = Instant::now() - Duration::from_millis(1);
    let res = drain_pipe_after_exit(&rx, &pipe_open, expired_deadline);
    handle.join().unwrap();

    assert_eq!(res, Ok(b"late-output".to_vec()));
}

#[test]
fn test_drain_pipe_after_exit_signals_open_pipe_on_timeout() {
    let (_tx, rx) = mpsc::channel::<Vec<u8>>();
    let pipe_open = AtomicBool::new(true);
    let expired_deadline = Instant::now() - Duration::from_millis(1);

    let res = drain_pipe_after_exit(&rx, &pipe_open, expired_deadline);
    assert_eq!(res, Err(true));
}

#[cfg(unix)]
#[test]
fn test_run_command_with_timeout_handles_stderr_inheriting_grandchild() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_stderr_leak_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let pid_file = temp_dir.join("grandchild.pid");

    let mut cmd = std::process::Command::new("sh");
    cmd.args([
        "-c",
        &format!(
            "sleep 30 1>/dev/null & echo $! > \"{}\"; echo err >&2",
            pid_file.display()
        ),
    ]);
    let start = Instant::now();
    let res = run_command_with_timeout(&mut cmd, Duration::from_millis(250));
    let elapsed = start.elapsed();

    assert!(res.is_err(), "Stderr-leaking grandchild must time out");
    assert_eq!(res.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    assert!(
        elapsed < Duration::from_millis(1500),
        "Stderr-leaking timeout took too long ({elapsed:?})"
    );

    let pid_str = std::fs::read_to_string(&pid_file).unwrap();
    let pid: u32 = pid_str.trim().parse().unwrap();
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
        "Stderr-inheriting grandchild {pid} survived group kill"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_spawn_shell_detached_bounded_basic() {
    assert!(!spawn_shell_detached_bounded(
        "",
        Duration::from_millis(200)
    ));
    assert!(!spawn_shell_detached_bounded(
        "   ",
        Duration::from_millis(200)
    ));
    assert!(spawn_shell_detached_bounded(
        "true",
        Duration::from_millis(500)
    ));
}
