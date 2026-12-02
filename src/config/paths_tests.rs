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

    // Manual/CLI input helper trims outer whitespace
    let trimmed = AppPaths::expand_tilde_trimmed("  ~/wall.png  ");
    assert_eq!(trimmed, PathBuf::from(&home).join("wall.png"));
}
