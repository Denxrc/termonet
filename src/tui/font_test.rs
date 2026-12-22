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
