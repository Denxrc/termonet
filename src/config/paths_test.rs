use super::*;

#[test]
fn test_expand_tilde() {
    let regular = AppPaths::expand_tilde("/usr/share/backgrounds/default.png");
    assert_eq!(regular, PathBuf::from("/usr/share/backgrounds/default.png"));

    if let Ok(home) = std::env::var("HOME") {
        let tilde = AppPaths::expand_tilde("~/wallpapers/nature.jpg");
        assert_eq!(tilde, PathBuf::from(&home).join("wallpapers/nature.jpg"));

        let bare_tilde = AppPaths::expand_tilde("~");
        assert_eq!(bare_tilde, PathBuf::from(&home));
    }
}

#[test]
fn test_expand_tilde_rejects_double_slash_and_traversal() {
    let home = std::env::var("HOME").unwrap();
    let double_slash = AppPaths::expand_tilde("~//etc/passwd");
    assert_eq!(double_slash, PathBuf::from(&home).join("etc/passwd"));
    assert!(double_slash.starts_with(&home));

    let bare_slash = AppPaths::expand_tilde("~/");
    assert_eq!(bare_slash, PathBuf::from(&home));

    // Leading/trailing spaces on raw path strings are preserved by expand_tilde
    let spaced = AppPaths::expand_tilde(" /tmp/wall .png ");
    assert_eq!(spaced, PathBuf::from(" /tmp/wall .png "));
}

#[test]
fn test_normalize_lexical_and_resolve_from_base() {
    assert_eq!(
        AppPaths::normalize_lexical(Path::new("/home/user/pics/./videos/../wall.mp4")),
        PathBuf::from("/home/user/pics/wall.mp4")
    );
    assert_eq!(
        AppPaths::normalize_lexical(Path::new("a/b/../c/./wall.png")),
        PathBuf::from("a/c/wall.png")
    );

    let base = Path::new("/home/user/pics");
    assert_eq!(
        AppPaths::resolve_from_base("videos/../wall.mp4", Some(base)),
        PathBuf::from("/home/user/pics/wall.mp4")
    );
    assert_eq!(
        AppPaths::resolve_from_base("/abs/dir/../wall.mkv", Some(base)),
        PathBuf::from("/abs/wall.mkv")
    );

    if let Ok(home) = std::env::var("HOME") {
        assert_eq!(
            AppPaths::resolve_from_base("~/sub/../wall.mp4", Some(base)),
            PathBuf::from(home).join("wall.mp4")
        );
    }

    if let Ok(cwd) = std::env::current_dir() {
        assert_eq!(
            AppPaths::resolve_user_path("./sub/../wall.png"),
            AppPaths::normalize_lexical(&cwd.join("wall.png"))
        );
    }
}

#[test]
fn test_parse_absolute_dir() {
    assert_eq!(parse_absolute_dir(None), None);
    assert_eq!(parse_absolute_dir(Some(OsString::from(""))), None);
    assert_eq!(parse_absolute_dir(Some(OsString::from("rel/path"))), None);
    assert_eq!(parse_absolute_dir(Some(OsString::from("./rel"))), None);
    assert_eq!(
        parse_absolute_dir(Some(OsString::from("/tmp/xdg"))),
        Some(PathBuf::from("/tmp/xdg"))
    );
}

#[test]
fn test_resolve_xdg_dirs_defaults_and_overrides() {
    let home = PathBuf::from("/home/tester");

    let defaults = resolve_xdg_dirs(Some(home.clone()), None, None).unwrap();
    assert_eq!(defaults.config_dir, home.join(".config/termonet"));
    assert_eq!(defaults.state_dir, home.join(".local/state/termonet"));

    let overridden = resolve_xdg_dirs(
        Some(home.clone()),
        Some(OsString::from("/custom/config")),
        Some(OsString::from("/custom/state")),
    )
    .unwrap();
    assert_eq!(
        overridden.config_dir,
        PathBuf::from("/custom/config/termonet")
    );
    assert_eq!(
        overridden.state_dir,
        PathBuf::from("/custom/state/termonet")
    );

    let relative_ignored = resolve_xdg_dirs(
        Some(home.clone()),
        Some(OsString::from("relative/config")),
        Some(OsString::from("")),
    )
    .unwrap();
    assert_eq!(relative_ignored.config_dir, home.join(".config/termonet"));
    assert_eq!(
        relative_ignored.state_dir,
        home.join(".local/state/termonet")
    );

    assert!(resolve_xdg_dirs(None, None, None).is_none());
    assert!(resolve_xdg_dirs(None, Some(OsString::from("/custom/config")), None).is_none());
    assert!(resolve_xdg_dirs(None, None, Some(OsString::from("/custom/state"))).is_none());

    let no_home_both_set = resolve_xdg_dirs(
        None,
        Some(OsString::from("/etc/xdg")),
        Some(OsString::from("/var/state")),
    )
    .unwrap();
    assert_eq!(
        no_home_both_set.config_dir,
        PathBuf::from("/etc/xdg/termonet")
    );
    assert_eq!(
        no_home_both_set.state_dir,
        PathBuf::from("/var/state/termonet")
    );
}

#[cfg(unix)]
#[test]
fn test_passwd_home_dir_returns_absolute_path() {
    let home = passwd_home_dir().expect("unix passwd entry should exist for current uid");
    assert!(home.is_absolute());
}
