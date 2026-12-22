use super::*;

#[test]
fn test_render_termonet() {
    let lines = PixelFont::render("TERMONET");
    assert_eq!(lines.len(), 3);
    assert!(!lines[0].is_empty());
    assert!(!lines[1].is_empty());
    assert!(!lines[2].is_empty());
}

#[test]
fn test_render_cyrillic() {
    let lines = PixelFont::render("ПАЛИТРА");
    assert_eq!(lines.len(), 3);
    assert!(!lines[0].is_empty());
}

#[test]
fn test_render_empty_digits_punctuation_and_fallback() {
    assert_eq!(PixelFont::render(""), ["", "", ""]);

    let punct = PixelFont::render("09-:.! ");
    assert_eq!(punct.len(), 3);
    assert!(punct.iter().all(|l| !l.is_empty()));

    let fallback = PixelFont::render("★");
    assert_eq!(fallback.len(), 3);
    assert!(fallback.iter().all(|l| !l.is_empty()));
    assert_ne!(fallback, ["", "", ""]);

    let rendered = PixelFont::render("TERMONET");
    assert!(PixelFont::termonet_banner_width() > 0);
    assert_eq!(
        usize::from(PixelFont::termonet_banner_width()),
        rendered[0].chars().count()
    );
}
