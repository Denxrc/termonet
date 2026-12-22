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
