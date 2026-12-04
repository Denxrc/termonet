use super::*;

#[test]
fn test_parse_gnome_uri() {
    let raw = "'file:///usr/share/backgrounds/gnome/adwaita-d.jxl'";
    assert_eq!(
        parse_gnome_uri(raw),
        Some(PathBuf::from("/usr/share/backgrounds/gnome/adwaita-d.jxl"))
    );

    let with_spaces = "'file:///home/user/My%20Photos/wall.jpg'";
    assert_eq!(
        parse_gnome_uri(with_spaces),
        Some(PathBuf::from("/home/user/My Photos/wall.jpg"))
    );

    let plain_path = "\"/home/user/wall.png\"";
    assert_eq!(
        parse_gnome_uri(plain_path),
        Some(PathBuf::from("/home/user/wall.png"))
    );
}

#[test]
fn test_gnome_none_picture_options_rejected() {
    assert_eq!(parse_gnome_uri("none"), None);
    assert_eq!(parse_gnome_uri("'none'"), None);
    assert_eq!(parse_gnome_uri("\"none\""), None);
}

#[test]
fn test_parse_kde_containments_filters_panels_and_disabled_screens() {
    let content = "\
[Containments][1]
lastScreen=-1
plugin=org.kde.desktopcontainment
wallpaperplugin=org.kde.image

[Containments][1][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Disabled.png

[Containments][2]
lastScreen=0
plugin=org.kde.panel

[Containments][3]
lastScreen=0
plugin=org.kde.desktopcontainment
wallpaperplugin=org.kde.image

[Containments][3][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Primary.png
";
    let parsed = parse_kde_containments(content);
    assert_eq!(
        parsed.get("0"),
        Some(&PathBuf::from("/usr/share/wallpapers/Primary.png"))
    );
    assert_eq!(
        parsed.get("default"),
        Some(&PathBuf::from("/usr/share/wallpapers/Primary.png"))
    );
    assert!(!parsed.contains_key("-1"));
}

#[test]
fn test_resolve_kde_theme_package() {
    let temp_theme = std::env::temp_dir().join("termonet_test_kde_theme");
    let dark_dir = temp_theme.join("contents/images_dark");
    let light_dir = temp_theme.join("contents/images");
    let _ = std::fs::create_dir_all(&dark_dir);
    let _ = std::fs::create_dir_all(&light_dir);

    let dark_img = dark_dir.join("3840x2160.png");
    let light_img = light_dir.join("1920x1080.png");
    std::fs::write(&dark_img, b"fake dark").unwrap();
    std::fs::write(&light_img, b"fake light").unwrap();

    let resolved_dark = resolve_kde_theme_package(&temp_theme, true);
    assert_eq!(resolved_dark, Some(dark_img));

    let resolved_light = resolve_kde_theme_package(&temp_theme, false);
    assert_eq!(resolved_light, Some(light_img));

    let _ = std::fs::remove_dir_all(&temp_theme);
}

#[test]
fn test_parse_kde_containments_plasma_folder_view() {
    let content = "\
[Containments][1]
lastScreen=0
plugin=org.kde.plasma.folder
wallpaperplugin=org.kde.image

[Containments][1][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/FolderView.png
";
    let parsed = parse_kde_containments(content);
    assert_eq!(
        parsed.get("0"),
        Some(&PathBuf::from("/usr/share/wallpapers/FolderView.png"))
    );
    assert_eq!(
        parsed.get("default"),
        Some(&PathBuf::from("/usr/share/wallpapers/FolderView.png"))
    );
}

#[test]
fn test_resolve_kde_theme_package_resolution_priority() {
    let temp_theme = std::env::temp_dir().join("termonet_test_kde_theme_res");
    let img_dir = temp_theme.join("contents/images");
    let _ = std::fs::create_dir_all(&img_dir);

    let low_res = img_dir.join("800x600.png");
    let high_res = img_dir.join("3840x2160.png");
    std::fs::write(&low_res, b"low").unwrap();
    std::fs::write(&high_res, b"high").unwrap();

    let resolved = resolve_kde_theme_package(&temp_theme, false);
    assert_eq!(resolved, Some(high_res));

    let _ = std::fs::remove_dir_all(&temp_theme);
}

#[test]
fn test_parse_kde_containments_ignores_users_wallpapers_and_applets() {
    let content = "\
[Containments][1]
lastScreen=1
plugin=org.kde.desktopcontainment

[Containments][1][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Active.png
usersWallpapers=/usr/share/wallpapers/Old1.png,/usr/share/wallpapers/Old2.png

[Containments][1][Applets][9][Configuration][General]
Image=file:///usr/share/wallpapers/WidgetIcon.png

[Containments][2]
lastScreen=2
plugin=org.kde.desktopcontainment

[Containments][2][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Second.png
";
    let parsed = parse_kde_containments(content);
    assert_eq!(
        parsed.get("1"),
        Some(&PathBuf::from("/usr/share/wallpapers/Active.png"))
    );
    assert_eq!(
        parsed.get("2"),
        Some(&PathBuf::from("/usr/share/wallpapers/Second.png"))
    );
    // Deterministic fallback picks lowest screen key ("1") when screen 0 is absent
    assert_eq!(
        parsed.get("default"),
        Some(&PathBuf::from("/usr/share/wallpapers/Active.png"))
    );
}

#[test]
fn test_kde_parse_resolution_saturates_overflow() {
    let res = parse_resolution(Path::new("18446744073709551615x2.png"));
    assert_eq!(res, u64::MAX);
}

#[test]
fn test_kde_numeric_screen_fallback_order() {
    let content = "\
[Containments][10]
lastScreen=10
plugin=org.kde.desktopcontainment

[Containments][10][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Ten.png

[Containments][2]
lastScreen=2
plugin=org.kde.desktopcontainment

[Containments][2][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Two.png
";
    let parsed = parse_kde_containments(content);
    assert_eq!(
        parsed.get("default"),
        Some(&PathBuf::from("/usr/share/wallpapers/Two.png"))
    );
}

#[test]
fn test_parse_gsettings_background_list() {
    let raw = "\
org.gnome.desktop.background picture-options 'zoom'
org.gnome.desktop.background picture-uri 'file:///home/user/light.png'
org.gnome.desktop.background picture-uri-dark 'file:///home/user/dark.png'
malformed line without prefix
";
    let map = parse_gsettings_background_list(raw);
    assert_eq!(map.get("picture-options"), Some(&"'zoom'"));
    assert_eq!(
        map.get("picture-uri"),
        Some(&"'file:///home/user/light.png'")
    );
    assert_eq!(
        map.get("picture-uri-dark"),
        Some(&"'file:///home/user/dark.png'")
    );
    assert_eq!(map.len(), 3);
}
