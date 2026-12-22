use super::*;

#[test]
fn test_sanitize_quotes_and_file_scheme() {
    assert_eq!(
        sanitize_wallpaper_path("'file:///usr/share/wallpapers/image.png'"),
        Some(PathBuf::from("/usr/share/wallpapers/image.png"))
    );
    assert_eq!(
        sanitize_wallpaper_path("\"/usr/share/wallpapers/image.png\""),
        Some(PathBuf::from("/usr/share/wallpapers/image.png"))
    );
}

#[test]
fn test_sanitize_percent_decoding_and_spaces() {
    assert_eq!(
        sanitize_wallpaper_path("file:///home/user/My%20Wallpapers/nature%20view.png"),
        Some(PathBuf::from("/home/user/My Wallpapers/nature view.png"))
    );
}

#[test]
fn test_sanitize_color_rejection() {
    assert_eq!(sanitize_wallpaper_path("color: 000000"), None);
    assert_eq!(sanitize_wallpaper_path("#1a2b3c"), None);
    assert_eq!(sanitize_wallpaper_path("0x000000"), None);
}

#[test]
fn test_sanitize_trailing_tags_and_whitespace() {
    assert_eq!(
        sanitize_wallpaper_path("  /path/to/wall.png (scale: 1.0)  "),
        Some(PathBuf::from("/path/to/wall.png"))
    );
}

#[test]
fn test_validate_wallpaper_path() {
    let temp_file = std::env::temp_dir().join("termonet_test_validate.png");
    std::fs::write(&temp_file, b"test").unwrap();
    assert!(validate_wallpaper_path(&temp_file));

    let non_existent = std::env::temp_dir().join("termonet_test_does_not_exist.png");
    assert!(!validate_wallpaper_path(&non_existent));

    let _ = std::fs::remove_file(&temp_file);
}

#[test]
fn test_percent_decode_multibyte_and_ascii() {
    assert_eq!(percent_decode("hello%20world"), "hello world");
    assert_eq!(percent_decode("/path/with%2Fslash"), "/path/with/slash");
    assert_eq!(percent_decode("simple_text.png"), "simple_text.png");
    assert_eq!(percent_decode("invalid%2"), "invalid%2");
    // %D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82 -> привет
    assert_eq!(
        percent_decode("%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82"),
        "привет"
    );
}

#[test]
fn test_sanitize_parens_in_filename() {
    assert_eq!(
        sanitize_wallpaper_path("/home/user/Pictures/wallpaper (1).png"),
        Some(PathBuf::from("/home/user/Pictures/wallpaper (1).png"))
    );
    assert_eq!(
        sanitize_wallpaper_path("/home/user/Pictures/wall (copy).jpg"),
        Some(PathBuf::from("/home/user/Pictures/wall (copy).jpg"))
    );
    assert_eq!(
        sanitize_wallpaper_path("/home/user/Pictures/wall.png (scale: 1.0)"),
        Some(PathBuf::from("/home/user/Pictures/wall.png"))
    );
}

#[test]
fn test_sanitize_braced_home_variable() {
    if let Ok(home) = std::env::var("HOME") {
        assert_eq!(
            sanitize_wallpaper_path("${HOME}/Pictures/wall.png"),
            Some(PathBuf::from(home).join("Pictures/wall.png"))
        );
    }
}

#[test]
fn test_stress_malformed_and_injection_paths() {
    let definitely_rejected = [
        "",
        "   ",
        "\t\n\r",
        "/path/with/\0/null_byte.png",
        "/path/with/%00/null_byte.png",
        "file://",
        "file:////",
        "color: #000000",
        "color: 123456",
        "0x112233",
    ];
    for input in definitely_rejected {
        assert_eq!(
            sanitize_wallpaper_path(input),
            None,
            "expected sanitize_wallpaper_path({input:?}) to return None"
        );
        assert!(
            !validate_wallpaper_path(Path::new(input)),
            "expected validate_wallpaper_path({input:?}) to return false"
        );
    }

    let fuzz_inputs = [
        "file:///tmp/../../../../../../etc/shadow",
        "\"\"\"\"\"",
        "''''''",
        "%ZZ%YY%XX",
        "%FF%FE%FD",
        "%D0%BF%D1",
        "~/$(rm -rf /)/wallpaper.png",
        "~/${NON_EXISTENT_ENV_VARIABLE_99999}/wall.png",
        "crop:unknown_filter_xyz 999999 /valid/path.png",
    ];
    for input in fuzz_inputs {
        let _ = sanitize_wallpaper_path(input);
        let _ = clean_wallpaper_path(input);
        let _ = percent_decode(input);
        let _ = validate_wallpaper_path(Path::new(input));
    }
}

#[test]
fn test_sanitize_file_localhost_and_home_boundary() {
    assert_eq!(
        sanitize_wallpaper_path("file://localhost/home/user/wall.png"),
        Some(PathBuf::from("/home/user/wall.png"))
    );

    let expanded = expand_env_and_tilde("$HOME_OLD/Pictures/wall.png");
    assert_eq!(expanded, PathBuf::from("$HOME_OLD/Pictures/wall.png"));

    if let Ok(home) = std::env::var("HOME") {
        assert_eq!(
            expand_env_and_tilde("$HOME/Pictures/wall.png"),
            PathBuf::from(home).join("Pictures/wall.png")
        );
    }
}

#[cfg(unix)]
#[test]
fn test_percent_decode_preserves_non_utf8_unix_bytes() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let expected = PathBuf::from(OsString::from_vec(b"/tmp/wall_\xff_\xfe.png".to_vec()));
    assert_eq!(
        sanitize_wallpaper_path("file:///tmp/wall_%ff_%fe.png"),
        Some(expected)
    );
}

#[test]
fn test_sanitize_wallpaper_path_with_base_relative() {
    let base = Path::new("/home/user/wallpapers");
    assert_eq!(
        sanitize_wallpaper_path_with_base("clip.mp4", Some(base)),
        Some(PathBuf::from("/home/user/wallpapers/clip.mp4"))
    );
    assert_eq!(
        sanitize_wallpaper_path_with_base("./sub/../sub/wall.mkv", Some(base)),
        Some(PathBuf::from("/home/user/wallpapers/sub/wall.mkv"))
    );
    assert_eq!(
        sanitize_wallpaper_path_with_base("file://relative/a.png", Some(base)),
        Some(PathBuf::from("/home/user/wallpapers/relative/a.png"))
    );
    assert_eq!(
        sanitize_wallpaper_path_with_base("color:#112233", Some(base)),
        None
    );
}

#[test]
fn test_supported_wallpaper_and_playlist_extensions() {
    assert!(is_supported_wallpaper_extension(Path::new("wall.png")));
    assert!(is_supported_wallpaper_extension(Path::new("wall.JPG")));
    assert!(is_supported_wallpaper_extension(Path::new("loop.mp4")));
    assert!(is_supported_wallpaper_extension(Path::new("loop.WEBM")));
    assert!(is_supported_wallpaper_extension(Path::new("loop.mkv")));
    assert!(is_supported_wallpaper_extension(Path::new("loop.mov")));
    assert!(!is_supported_wallpaper_extension(Path::new("notes.txt")));

    assert!(is_playlist_extension(Path::new("list.m3u")));
    assert!(is_playlist_extension(Path::new("list.M3U8")));
    assert!(is_playlist_extension(Path::new("list.pls")));
    assert!(is_playlist_extension(Path::new("list.txt")));
    assert!(!is_playlist_extension(Path::new("loop.mp4")));
}
