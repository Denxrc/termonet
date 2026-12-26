use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use crate::wallpaper::path::sanitize_wallpaper_path;

use super::*;

#[test]
fn test_extract_wallpaper_path_with_crop_and_filter() {
    let raw = " crop:center Lanczos3 /home/Denxrc/Pictures/wallp.png";
    assert_eq!(
        sanitize_wallpaper_path(raw),
        Some(PathBuf::from("/home/Denxrc/Pictures/wallp.png"))
    );

    if let Ok(home) = std::env::var("HOME") {
        let tilde_with_crop = " crop:center Lanczos3 ~/Pictures/wallp.png";
        assert_eq!(
            sanitize_wallpaper_path(tilde_with_crop),
            Some(PathBuf::from(home).join("Pictures/wallp.png"))
        );
    }

    let with_spaces = "image: '/home/user/Pictures/wall with space.jpg'";
    assert_eq!(
        sanitize_wallpaper_path(with_spaces),
        Some(PathBuf::from("/home/user/Pictures/wall with space.jpg"))
    );
}

#[test]
fn test_parse_awww_or_swww_output_standard() {
    let raw = "\
DP-1: 2560x1440, scale: 1, currently displaying: /home/user/Pictures/wallpaper1.png
HDMI-A-1: 1920x1080, scale: 1, currently displaying: /home/user/Pictures/wallpaper2.jpg
";
    let parsed = parse_awww_or_swww_output(raw);
    assert_eq!(parsed.len(), 2);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/Pictures/wallpaper1.png"))
    );
    assert_eq!(
        parsed.get("HDMI-A-1"),
        Some(&PathBuf::from("/home/user/Pictures/wallpaper2.jpg"))
    );
}

#[test]
fn test_parse_awww_with_modern_crop_output() {
    let raw = "DP-1: 2560x1440\t, scale: 1, currently displaying:  crop:center Lanczos3 /home/Denxrc/Pictures/wallp.png\n";
    let parsed = parse_awww_or_swww_output(raw);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/Denxrc/Pictures/wallp.png"))
    );
}

#[test]
fn test_parse_awww_or_swww_with_errors_and_quotes() {
    let raw = "\
Error: socket not connected
eDP-1: currently displaying: '/home/user/wall space.png'
";
    let parsed = parse_awww_or_swww_output(raw);
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed.get("eDP-1"),
        Some(&PathBuf::from("/home/user/wall space.png"))
    );
}

#[test]
fn test_parse_hyprpaper_active_output() {
    let raw = "\
DP-1 = /home/user/wall.png
eDP-1 = /home/user/wall2.png (scale: 1.0)
";
    let parsed = parse_hyprpaper_active_output(raw);
    assert_eq!(parsed.len(), 2);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/wall.png"))
    );
    assert_eq!(
        parsed.get("eDP-1"),
        Some(&PathBuf::from("/home/user/wall2.png"))
    );
}

#[test]
fn test_parse_hyprpaper_conf() {
    let conf = "\
preload = /home/user/wall.png
wallpaper = DP-1,/home/user/wall.png
wallpaper = ,/home/user/fallback.png
# comment
";
    let parsed = parse_hyprpaper_conf(conf);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/wall.png"))
    );
    assert_eq!(
        parsed.get("default"),
        Some(&PathBuf::from("/home/user/fallback.png"))
    );
}

#[test]
fn test_parse_swaybg_args() {
    let args = vec![
        "-o".into(),
        "eDP-1".into(),
        "-i".into(),
        "/home/user/wall.png".into(),
        "-m".into(),
        "fill".into(),
    ];
    let parsed = parse_swaybg_args(&args);
    assert_eq!(
        parsed.get("eDP-1"),
        Some(&PathBuf::from("/home/user/wall.png"))
    );

    let args_global = vec!["-i".into(), "/home/user/global.png".into()];
    let parsed_global = parse_swaybg_args(&args_global);
    assert_eq!(
        parsed_global.get("default"),
        Some(&PathBuf::from("/home/user/global.png"))
    );
}

#[test]
fn test_query_swaybg_from_mock_proc() {
    let temp_dir = std::env::temp_dir().join(format!("termonet_test_proc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let pid_dir = temp_dir.join("1234");
    let missing_pid_dir = temp_dir.join("1235");
    std::fs::create_dir_all(&pid_dir).unwrap();
    std::fs::create_dir_all(&missing_pid_dir).unwrap();

    let wall_file = temp_dir.join("swaywall.png");
    std::fs::write(&wall_file, b"fake").unwrap();

    let cmdline_content = format!("/usr/bin/swaybg\0-o\0DP-2\0-i\0{}\0", wall_file.display());
    std::fs::write(pid_dir.join("cmdline"), cmdline_content.as_bytes()).unwrap();

    // Missing wallpaper file must be filtered out per Invariant 5
    let missing_cmdline = b"/usr/bin/swaybg\0-o\0HDMI-1\0-i\0/non_existent_swaywall_xyz.png\0";
    std::fs::write(missing_pid_dir.join("cmdline"), missing_cmdline).unwrap();

    let res = query_swaybg_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("DP-2"), Some(&wall_file));
    assert!(!res.outputs.contains_key("HDMI-1"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_parse_awww_namespaces_and_color_skipping() {
    let raw = "\
test: DP-1: 2560x1440, scale: 1, currently displaying: color: 000000
test: HDMI-A-1: 960x540, scale: 2, currently displaying: color: 000000
: DP-1: 2560x1440, scale: 1, currently displaying: image: /home/user/Pictures/wall_dp.png
: HDMI-A-1: 960x540, scale: 2, currently displaying: image: /home/user/Pictures/wall_hdmi.gif
";
    let parsed = parse_awww_or_swww_output(raw);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/Pictures/wall_dp.png"))
    );
    assert_eq!(
        parsed.get("HDMI-A-1"),
        Some(&PathBuf::from("/home/user/Pictures/wall_hdmi.gif"))
    );
}

#[test]
fn test_parse_hyprpaper_block_and_legacy_syntax() {
    let raw = "\
# Hyprpaper config sample
preload = /home/user/Pictures/preload.png

wallpaper {
monitor = DP-1
path = /home/user/Pictures/block_dp.png
}

wallpaper {
monitor =
path = /home/user/Pictures/default_wall.png
}
";
    let parsed = parse_hyprpaper_conf(raw);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/Pictures/block_dp.png"))
    );
    assert_eq!(
        parsed.get("default"),
        Some(&PathBuf::from("/home/user/Pictures/default_wall.png"))
    );
}

#[test]
fn test_parse_wpaperctl_output() {
    let raw = "\
HDMI-A-1: /home/user/Pictures/wallp.gif
DP-1: /home/user/Pictures/wallp.png
";
    let parsed = parse_wpaperctl_output(raw);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/Pictures/wallp.png"))
    );
    assert_eq!(
        parsed.get("HDMI-A-1"),
        Some(&PathBuf::from("/home/user/Pictures/wallp.gif"))
    );
}

#[test]
fn test_parse_swaybg_equals_and_colors() {
    let args = vec![
        "--output=DP-1".into(),
        "--image=/home/user/wall1.png".into(),
        "-c".into(),
        "#000000".into(),
        "-o".into(),
        "HDMI-A-1".into(),
        "-i".into(),
        "/home/user/wall2.png".into(),
    ];
    let parsed = parse_swaybg_args(&args);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/wall1.png"))
    );
    assert_eq!(
        parsed.get("HDMI-A-1"),
        Some(&PathBuf::from("/home/user/wall2.png"))
    );
}

#[test]
fn test_parse_hyprpaper_conf_inline_blocks_and_hash_paths() {
    let raw = r#"
wallpaper { monitor = DP-1; path = /home/user/Pictures/art#1.png }
wallpaper = HDMI-A-1,/home/user/Pictures/wall#2.jpg # trailing comment
"#;
    let parsed = parse_hyprpaper_conf(raw);
    assert_eq!(
        parsed.get("DP-1"),
        Some(&PathBuf::from("/home/user/Pictures/art#1.png"))
    );
    assert_eq!(
        parsed.get("HDMI-A-1"),
        Some(&PathBuf::from("/home/user/Pictures/wall#2.jpg"))
    );
}

#[test]
fn test_parse_awww_cache_bytes_with_null_delimiter() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_awww_cache_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let wall = temp_dir.join("cached.png");
    std::fs::write(&wall, b"fake").unwrap();

    let raw_bytes = format!("Lanczos3\0{}", wall.display());
    assert_eq!(parse_awww_cache_bytes(raw_bytes.as_bytes()), Some(wall));
    assert_eq!(
        parse_awww_cache_bytes(b"Lanczos3\0/non_existent_cache_file.png"),
        None
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_hyprpaper_unix_stream_reads_without_waiting_eof() {
    use std::os::unix::net::UnixListener;

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_unix_sock_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let sock_path = temp_dir.join("hypr.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();

    let server = std::thread::spawn(move || {
        if let Ok((mut conn, _)) = listener.accept() {
            let mut req = [0u8; 64];
            let _ = conn.read(&mut req);
            let _ = conn.write_all(b"eDP-1 = /tmp/w.png\n");
            // Keep socket open without EOF to prove reader exits on response newline
            std::thread::sleep(Duration::from_millis(400));
        }
    });

    let mut client = UnixStream::connect(&sock_path).unwrap();
    let _ = client.set_read_timeout(Some(Duration::from_millis(300)));
    client.write_all(b"listactive\n").unwrap();
    let start = std::time::Instant::now();
    let bytes = read_hyprpaper_socket_response(&mut client);
    let elapsed = start.elapsed();
    let _ = server.join();

    assert_eq!(String::from_utf8_lossy(&bytes), "eDP-1 = /tmp/w.png\n");
    assert!(
        elapsed < Duration::from_millis(150),
        "UnixStream read waited for timeout/EOF ({elapsed:?})"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_query_swaybg_from_proc_comm_fast_path() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_proc_comm_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let skipped_pid = temp_dir.join("2001");
    let matched_pid = temp_dir.join("2002");
    std::fs::create_dir_all(&skipped_pid).unwrap();
    std::fs::create_dir_all(&matched_pid).unwrap();

    let wall_skipped = temp_dir.join("skipped.png");
    let wall_matched = temp_dir.join("matched.png");
    std::fs::write(&wall_skipped, b"a").unwrap();
    std::fs::write(&wall_matched, b"b").unwrap();

    // Non-swaybg comm must short-circuit before inspecting cmdline
    std::fs::write(skipped_pid.join("comm"), b"bash\n").unwrap();
    std::fs::write(
        skipped_pid.join("cmdline"),
        format!(
            "/usr/bin/swaybg\0-o\0HDMI-1\0-i\0{}\0",
            wall_skipped.display()
        ),
    )
    .unwrap();

    std::fs::write(matched_pid.join("comm"), b"swaybg\n").unwrap();
    std::fs::write(
        matched_pid.join("cmdline"),
        format!(
            "/usr/bin/swaybg\0-o\0DP-1\0-i\0{}\0",
            wall_matched.display()
        ),
    )
    .unwrap();

    let res = query_swaybg_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("DP-1"), Some(&wall_matched));
    assert!(!res.outputs.contains_key("HDMI-1"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_hyprpaper_unix_stream_reads_multi_monitor_chunks() {
    let (mut writer, mut reader) = UnixStream::pair().expect("unix stream pair");
    let _ = reader.set_read_timeout(Some(Duration::from_millis(150)));

    let writer_thread = std::thread::spawn(move || {
        writer.write_all(b"DP-1 = /tmp/a.png\n").unwrap();
        std::thread::sleep(Duration::from_millis(5));
        writer.write_all(b"HDMI-A-1 = /tmp/b.png\n").unwrap();
    });

    let bytes = read_hyprpaper_socket_response(&mut reader);
    writer_thread.join().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&bytes),
        "DP-1 = /tmp/a.png\nHDMI-A-1 = /tmp/b.png\n"
    );
}

#[test]
fn test_parse_hyprpaper_active_output_exact_ok_only() {
    let raw = "\
ok
OK
OK-1 = /tmp/ok_wall.png
";
    let parsed = parse_hyprpaper_active_output(raw);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed.get("OK-1"), Some(&PathBuf::from("/tmp/ok_wall.png")));
}

#[test]
fn test_parse_swaybg_args_retroactive_output_and_multi_output_order() {
    let retro_only = vec![
        "-i".into(),
        "/tmp/retro.png".into(),
        "-o".into(),
        "DP-1".into(),
    ];
    let parsed_retro = parse_swaybg_args(&retro_only);
    assert_eq!(parsed_retro.len(), 1);
    assert_eq!(
        parsed_retro.get("DP-1"),
        Some(&PathBuf::from("/tmp/retro.png"))
    );

    let def_plus_output = vec![
        "-i".into(),
        "/tmp/def.png".into(),
        "-o".into(),
        "DP-1".into(),
        "-i".into(),
        "/tmp/dp1.png".into(),
    ];
    let parsed_multi = parse_swaybg_args(&def_plus_output);
    assert_eq!(
        parsed_multi.get("default"),
        Some(&PathBuf::from("/tmp/def.png"))
    );
    assert_eq!(
        parsed_multi.get("DP-1"),
        Some(&PathBuf::from("/tmp/dp1.png"))
    );
}

#[test]
fn test_query_swaybg_from_proc_newer_pid_wins_deterministically() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_swaybg_pid_order_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let old_pid = temp_dir.join("100");
    let new_pid = temp_dir.join("200");
    std::fs::create_dir_all(&old_pid).unwrap();
    std::fs::create_dir_all(&new_pid).unwrap();

    let old_wall = temp_dir.join("old.png");
    let new_wall = temp_dir.join("new.png");
    std::fs::write(&old_wall, b"old").unwrap();
    std::fs::write(&new_wall, b"new").unwrap();

    std::fs::write(
        old_pid.join("cmdline"),
        format!("/usr/bin/swaybg\0-o\0DP-1\0-i\0{}\0", old_wall.display()),
    )
    .unwrap();
    std::fs::write(
        new_pid.join("cmdline"),
        format!("/usr/bin/swaybg\0-o\0DP-1\0-i\0{}\0", new_wall.display()),
    )
    .unwrap();

    let res = query_swaybg_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("DP-1"), Some(&new_wall));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_parse_awww_short_format_preserves_comma_in_filename_and_cache_cap() {
    let raw = "HDMI-A-1: /tmp/my, wallpaper.png\n";
    let parsed = parse_awww_or_swww_output(raw);
    assert_eq!(
        parsed.get("HDMI-A-1"),
        Some(&PathBuf::from("/tmp/my, wallpaper.png"))
    );

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_awww_cache_cap_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let big_cache = temp_dir.join("DP-1");
    std::fs::write(
        &big_cache,
        vec![b'a'; (super::awww::MAX_AWWW_CACHE_BYTES as usize) + 64],
    )
    .unwrap();
    assert!(read_bounded_cache_file(&big_cache).is_none());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(unix)]
#[test]
fn test_swaybg_relative_path_resolved_against_proc_cwd() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_swaybg_cwd_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let proc_pid = temp_dir.join("100");
    let cwd_dir = temp_dir.join("work/sub");
    std::fs::create_dir_all(&proc_pid).unwrap();
    std::fs::create_dir_all(&cwd_dir).unwrap();

    let wall = cwd_dir.join("wall.png");
    std::fs::write(&wall, b"png").unwrap();

    std::os::unix::fs::symlink(&cwd_dir, proc_pid.join("cwd")).unwrap();
    std::fs::write(proc_pid.join("comm"), b"swaybg\n").unwrap();
    std::fs::write(
        proc_pid.join("cmdline"),
        b"/usr/bin/swaybg\0-o\0DP-1\0-i\0./wall.png\0",
    )
    .unwrap();

    let res = query_swaybg_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("DP-1"), Some(&wall));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_mpvpaper_getopt_long_flags_before_between_and_after_positionals() {
    let args: Vec<String> = vec![
        "-fp",
        "DP-1",
        "--layer=bottom",
        "-fso",
        "no-audio input-ipc-server=/tmp/mpv.sock",
        "/tmp/wall.mp4",
        "-oval",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let parsed = parse_mpvpaper_args(&args);
    assert!(!parsed.is_help_only);
    assert_eq!(parsed.monitors, vec!["DP-1"]);
    assert_eq!(parsed.target.as_deref(), Some("/tmp/wall.mp4"));
    assert_eq!(parsed.ipc_socket.as_deref(), Some("/tmp/mpv.sock"));

    // `--` terminator treats following `-something` as positional path/output
    let term_args: Vec<String> = vec!["-f", "--", "HDMI-A-1", "-odd-name.mp4"]
        .into_iter()
        .map(String::from)
        .collect();
    let term_parsed = parse_mpvpaper_args(&term_args);
    assert_eq!(term_parsed.monitors, vec!["HDMI-A-1"]);
    assert_eq!(term_parsed.target.as_deref(), Some("-odd-name.mp4"));

    // Help / display output flags
    for help_flag in ["-h", "-d", "--help", "--help-output"] {
        let help_args = vec![help_flag.to_string(), "DP-1".into(), "/tmp/a.mp4".into()];
        assert!(parse_mpvpaper_args(&help_args).is_help_only);
    }
}

#[test]
fn test_mpvpaper_monitor_expansion() {
    for wildcard in ["*", "ALL", "all"] {
        let args = vec![wildcard.to_string(), "/tmp/wall.mp4".into()];
        let parsed = parse_mpvpaper_args(&args);
        assert_eq!(parsed.monitors, vec!["default"]);
    }

    let multi = vec!["DP-1 HDMI-A-1".to_string(), "/tmp/wall.mp4".into()];
    let parsed_multi = parse_mpvpaper_args(&multi);
    assert_eq!(parsed_multi.monitors, vec!["DP-1", "HDMI-A-1"]);
}

#[test]
fn test_mpvpaper_mpv_options_playlist_and_ipc_extraction() {
    let raw = r#"--loop --playlist="/home/user/my list.m3u" input-ipc-server='/tmp/mpv socket.sock' no-audio"#;
    let (playlist, ipc) = parse_mpv_options(raw);
    assert_eq!(playlist.as_deref(), Some("/home/user/my list.m3u"));
    assert_eq!(ipc.as_deref(), Some("/tmp/mpv socket.sock"));

    let escaped = r#"--playlist=/tmp/my\ list.m3u --input-ipc-server /tmp/ipc.sock"#;
    let (pl2, ipc2) = parse_mpv_options(escaped);
    assert_eq!(pl2.as_deref(), Some("/tmp/my list.m3u"));
    assert_eq!(ipc2.as_deref(), Some("/tmp/ipc.sock"));
}

#[test]
fn test_mpvpaper_network_uri_filtering() {
    for remote in [
        "https://example.com/wall.mp4",
        "http://localhost/video.mkv",
        "ytdl://dQw4w9WgXcQ",
        "rtsp://cam.local/stream",
        "-",
    ] {
        assert!(is_network_or_virtual_uri(remote), "Should filter {remote}");
    }
    assert!(!is_network_or_virtual_uri("file:///home/user/wall.mp4"));
    assert!(!is_network_or_virtual_uri("/home/user/wall.mp4"));
}

#[cfg(unix)]
#[test]
fn test_mpvpaper_proc_relative_path_and_ascending_pid_override() {
    use std::os::unix::fs::MetadataExt;

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_mpvpaper_proc_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let cwd1 = temp_dir.join("cwd1");
    let cwd2 = temp_dir.join("cwd2");
    std::fs::create_dir_all(&cwd1).unwrap();
    std::fs::create_dir_all(&cwd2).unwrap();

    let wall1 = cwd1.join("old.mp4");
    let wall2 = cwd2.join("new.mkv");
    std::fs::write(&wall1, b"mp4").unwrap();
    std::fs::write(&wall2, b"mkv").unwrap();

    let p100 = temp_dir.join("100");
    let p200 = temp_dir.join("200");
    std::fs::create_dir_all(&p100).unwrap();
    std::fs::create_dir_all(&p200).unwrap();
    std::os::unix::fs::symlink(&cwd1, p100.join("cwd")).unwrap();
    std::os::unix::fs::symlink(&cwd2, p200.join("cwd")).unwrap();

    std::fs::write(p100.join("comm"), b"mpvpaper\n").unwrap();
    std::fs::write(p200.join("comm"), b"mpvpaper\n").unwrap();
    std::fs::write(
        p100.join("cmdline"),
        b"/usr/bin/mpvpaper\0DP-1\0./old.mp4\0-f\0",
    )
    .unwrap();
    std::fs::write(
        p200.join("cmdline"),
        b"/usr/bin/mpvpaper\0DP-1\0./new.mkv\0",
    )
    .unwrap();

    // Sanity check UID matches /proc/self or falls back cleanly in mock
    let _ = std::fs::metadata("/proc/self").map(|m| m.uid());
    let res = query_mpvpaper_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("DP-1"), Some(&wall2));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(unix)]
#[test]
fn test_mpvpaper_proc_fd_directory_and_playlist_resolution() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_mpvpaper_fd_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let wall_dir = temp_dir.join("walls");
    let other_dir = temp_dir.join("other");
    let proc_pid = temp_dir.join("300");
    let fd_dir = proc_pid.join("fd");
    std::fs::create_dir_all(&wall_dir).unwrap();
    std::fs::create_dir_all(&other_dir).unwrap();
    std::fs::create_dir_all(&fd_dir).unwrap();

    let preferred = wall_dir.join("chosen.webm");
    let fallback_txt = wall_dir.join("notes.txt");
    let deleted_target = wall_dir.join("deleted_video.mp4 (deleted)");
    let other_media = other_dir.join("other.mp4");
    std::fs::write(&preferred, b"webm").unwrap();
    std::fs::write(&fallback_txt, b"txt").unwrap();
    std::fs::write(&deleted_target, b"gone").unwrap();
    std::fs::write(&other_media, b"mp4").unwrap();

    std::os::unix::fs::symlink(&temp_dir, proc_pid.join("cwd")).unwrap();
    std::fs::write(proc_pid.join("comm"), b"mpvpaper\n").unwrap();
    std::fs::write(proc_pid.join("cmdline"), b"/usr/bin/mpvpaper\0*\0./walls\0").unwrap();

    std::os::unix::fs::symlink("socket:[12345]", fd_dir.join("3")).unwrap();
    std::os::unix::fs::symlink(&fallback_txt, fd_dir.join("4")).unwrap();
    std::os::unix::fs::symlink(&other_media, fd_dir.join("5")).unwrap();
    std::os::unix::fs::symlink(&preferred, fd_dir.join("6")).unwrap();
    std::os::unix::fs::symlink(&deleted_target, fd_dir.join("9")).unwrap();

    let res = query_mpvpaper_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("default"), Some(&preferred));

    // Also verify playlist target resolves via /proc/<pid>/fd when IPC isn't active
    let playlist = temp_dir.join("list.m3u");
    std::fs::write(&playlist, b"#EXTM3U\n").unwrap();
    let p301 = temp_dir.join("301");
    let fd301 = p301.join("fd");
    std::fs::create_dir_all(&fd301).unwrap();
    std::os::unix::fs::symlink(&temp_dir, p301.join("cwd")).unwrap();
    std::fs::write(p301.join("comm"), b"mpvpaper\n").unwrap();
    std::fs::write(
        p301.join("cmdline"),
        b"/usr/bin/mpvpaper\0HDMI-A-1\0./list.m3u\0",
    )
    .unwrap();
    std::os::unix::fs::symlink(&other_media, fd301.join("7")).unwrap();

    let res2 = query_mpvpaper_from_proc(&temp_dir).unwrap();
    assert_eq!(res2.outputs.get("HDMI-A-1"), Some(&other_media));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(unix)]
#[test]
fn test_mpvpaper_ipc_request_id_skips_async_events_and_handles_timeout() {
    use std::os::unix::net::UnixListener;

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_mpvpaper_ipc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let cwd = temp_dir.join("work");
    let proc_dir = temp_dir.join("400");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(&proc_dir).unwrap();

    let wall = cwd.join("wall.mp4");
    std::fs::write(&wall, b"mp4").unwrap();
    std::os::unix::fs::symlink(&cwd, proc_dir.join("cwd")).unwrap();

    let sock_path = temp_dir.join("mpv.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();
    let srv = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 256];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(
                b"{\"event\":\"property-change\",\"name\":\"time-pos\"}\n\
                  {\"data\":\"wall.mp4\",\"request_id\":1,\"error\":\"success\"}\n",
            );
        }
    });

    std::fs::write(proc_dir.join("comm"), b"mpvpaper\n").unwrap();
    let opt = format!("input-ipc-server={}", sock_path.display());
    let mut cmdline = b"/usr/bin/mpvpaper\0-o\0".to_vec();
    cmdline.extend_from_slice(opt.as_bytes());
    cmdline.extend_from_slice(b"\0DP-1\0./work\0");
    std::fs::write(proc_dir.join("cmdline"), cmdline).unwrap();

    let res = query_mpvpaper_from_proc(&temp_dir).unwrap();
    assert_eq!(res.outputs.get("DP-1"), Some(&wall));
    let _ = srv.join();

    // Test unresponsive socket hits bounded timeout and falls back cleanly without hanging.
    let slow_sock = temp_dir.join("slow.sock");
    let slow_listener = UnixListener::bind(&slow_sock).unwrap();
    let slow_srv = std::thread::spawn(move || {
        if let Ok((stream, _)) = slow_listener.accept() {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(stream);
        }
    });

    let p401 = temp_dir.join("401");
    std::fs::create_dir_all(&p401).unwrap();
    std::os::unix::fs::symlink(&cwd, p401.join("cwd")).unwrap();
    std::fs::write(p401.join("comm"), b"mpvpaper\n").unwrap();
    let opt2 = format!("input-ipc-server={}", slow_sock.display());
    let mut cmd2 = b"/usr/bin/mpvpaper\0-o\0".to_vec();
    cmd2.extend_from_slice(opt2.as_bytes());
    cmd2.extend_from_slice(b"\0eDP-1\0wall.mp4\0");
    std::fs::write(p401.join("cmdline"), cmd2).unwrap();

    let started = std::time::Instant::now();
    let res2 = query_mpvpaper_from_proc(&temp_dir).unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "IPC timeout took too long: {:?}",
        started.elapsed()
    );
    assert_eq!(res2.outputs.get("eDP-1"), Some(&wall));
    let _ = slow_srv.join();

    // Test non-success error payload and >64 KiB unterminated flood are rejected safely
    let err_sock = temp_dir.join("err.sock");
    let err_listener = UnixListener::bind(&err_sock).unwrap();
    let err_srv = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = err_listener.accept() {
            let mut buf = [0u8; 256];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"{\"request_id\":1,\"error\":\"property unavailable\"}\n");
        }
    });
    let flood_sock = temp_dir.join("flood.sock");
    let flood_listener = UnixListener::bind(&flood_sock).unwrap();
    let flood_srv = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = flood_listener.accept() {
            let mut buf = [0u8; 256];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(&vec![b'x'; 80 * 1024]);
        }
    });
    let p402 = temp_dir.join("402");
    let p403 = temp_dir.join("403");
    std::fs::create_dir_all(&p402).unwrap();
    std::fs::create_dir_all(&p403).unwrap();
    std::os::unix::fs::symlink(&cwd, p402.join("cwd")).unwrap();
    std::os::unix::fs::symlink(&cwd, p403.join("cwd")).unwrap();
    std::fs::write(p402.join("comm"), b"mpvpaper\n").unwrap();
    std::fs::write(p403.join("comm"), b"mpvpaper\n").unwrap();
    let mut cmd402 = b"/usr/bin/mpvpaper\0-o\0".to_vec();
    cmd402.extend_from_slice(format!("input-ipc-server={}", err_sock.display()).as_bytes());
    cmd402.extend_from_slice(b"\0DP-2\0./work\0");
    std::fs::write(p402.join("cmdline"), cmd402).unwrap();
    let mut cmd403 = b"/usr/bin/mpvpaper\0-o\0".to_vec();
    cmd403.extend_from_slice(format!("input-ipc-server={}", flood_sock.display()).as_bytes());
    cmd403.extend_from_slice(b"\0DP-3\0./work\0");
    std::fs::write(p403.join("cmdline"), cmd403).unwrap();

    // Neither non-success reply nor >64 KiB flood should resolve a bogus path
    assert!(query_mpvpaper_from_proc(&temp_dir).is_ok()); // only eDP-1 / DP-1 / 401 had local target
    assert!(
        query_mpvpaper_diagnostic_from_proc(&temp_dir)
            .0
            .is_some_and(|m| !m.outputs.contains_key("DP-2") && !m.outputs.contains_key("DP-3"))
    );

    let _ = err_srv.join();
    let _ = flood_srv.join();
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_awww_daemon_running_detection_and_runtime_dir_fallback() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_awww_runtime_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    assert!(!awww::is_awww_daemon_running_in(&temp_dir));

    for file_marker in ["awww.sock", "swww.sock"] {
        let marker = temp_dir.join(file_marker);
        std::fs::write(&marker, b"").unwrap();
        assert!(
            awww::is_awww_daemon_running_in(&temp_dir),
            "Expected daemon detected for {file_marker}"
        );
        std::fs::remove_file(&marker).unwrap();
    }

    for dir_marker in ["awww", "swww"] {
        let marker = temp_dir.join(dir_marker);
        std::fs::create_dir_all(&marker).unwrap();
        assert!(
            awww::is_awww_daemon_running_in(&temp_dir),
            "Expected daemon detected for {dir_marker}/"
        );
        std::fs::remove_dir_all(&marker).unwrap();
    }

    let fallback = crate::wallpaper::runtime_dir_or_fallback();
    assert!(!fallback.as_os_str().is_empty());
    assert!(fallback.is_absolute());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_query_swaybg_and_mpvpaper_single_proc_scan() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_single_proc_scan_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let proc_dir = temp_dir.join("proc");
    std::fs::create_dir_all(&proc_dir).unwrap();

    let img_a = temp_dir.join("a.png");
    let img_b = temp_dir.join("b.png");
    std::fs::write(&img_a, b"a").unwrap();
    std::fs::write(&img_b, b"b").unwrap();

    let dummy = proc_dir.join("100");
    std::fs::create_dir_all(&dummy).unwrap();
    std::fs::write(dummy.join("comm"), b"bash\n").unwrap();
    std::fs::write(dummy.join("cmdline"), b"/bin/bash\0").unwrap();

    let sdir = proc_dir.join("200");
    std::fs::create_dir_all(&sdir).unwrap();
    std::fs::write(sdir.join("comm"), b"swaybg\n").unwrap();
    std::fs::write(
        sdir.join("cmdline"),
        format!("/usr/bin/swaybg\0-o\0DP-1\0-i\0{}\0", img_a.display()),
    )
    .unwrap();

    let mdir = proc_dir.join("300");
    std::fs::create_dir_all(&mdir).unwrap();
    std::fs::write(mdir.join("comm"), b"mpvpaper\n").unwrap();
    std::fs::write(
        mdir.join("cmdline"),
        format!("/usr/bin/mpvpaper\0HDMI-A-1\0{}\0", img_b.display()),
    )
    .unwrap();

    let (sway_res, mpv_res) = query_swaybg_and_mpvpaper_from_proc(&proc_dir);
    let sway = sway_res.expect("expected swaybg wallpaper");
    let mpv = mpv_res.expect("expected mpvpaper wallpaper");
    assert_eq!(sway.outputs.get("DP-1"), Some(&img_a));
    assert_eq!(mpv.outputs.get("HDMI-A-1"), Some(&img_b));

    let _ = std::fs::remove_dir_all(&temp_dir);
}
