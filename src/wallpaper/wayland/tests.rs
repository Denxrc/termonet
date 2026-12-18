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
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_swaybg_cwd_{}",
        std::process::id()
    ));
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
