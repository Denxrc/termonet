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
