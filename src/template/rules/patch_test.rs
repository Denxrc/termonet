use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::GeneratedPalette;
use crate::error::TermonetError;
use crate::template::TemplateEngine;

use super::patch_ini::patch_ini_content;
use super::patch_marker::inject_marker_block_cow;
use super::{CommentStyle, ImportPosition, PatchFormat, ProgramRule, RulePatch, ThemeCondition};

fn apply_ini_patch(
    patch: &RulePatch,
    dest: &std::path::Path,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    create_backups: bool,
) -> crate::error::Result<()> {
    let mut patched = patch.clone();
    patched.path = dest.to_path_buf();
    let rule = ProgramRule {
        id: "test-ini-rule".to_string(),
        version: 2,
        name: "TestIniRule".to_string(),
        template: String::new(),
        output_path: PathBuf::new(),
        target_config: None,
        import_line: None,
        import_position: ImportPosition::Bottom,
        comment_style: None,
        reload_cmd: None,
        files: Vec::new(),
        patches: vec![patched],
    };
    rule.apply_from_templates_dir_in_batch(engine, ctx, create_backups, None, None)
}

#[allow(clippy::too_many_arguments)]
fn apply_marker_block_patch(
    rule_id: &str,
    patch: &RulePatch,
    dest: &std::path::Path,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    templates_dir: Option<&std::path::Path>,
    _canon_tpl_dir: Option<&std::path::Path>,
    create_backups: bool,
) -> crate::error::Result<()> {
    let mut patched = patch.clone();
    patched.path = dest.to_path_buf();
    let rule = ProgramRule {
        id: rule_id.to_string(),
        version: 2,
        name: "TestMarkerRule".to_string(),
        template: String::new(),
        output_path: PathBuf::new(),
        target_config: None,
        import_line: None,
        import_position: ImportPosition::Bottom,
        comment_style: None,
        reload_cmd: None,
        files: Vec::new(),
        patches: vec![patched],
    };
    rule.apply_from_templates_dir_in_batch(engine, ctx, create_backups, templates_dir, None)
}

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "termonet_patch_test_{prefix}_{}_{}",
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn test_engine_and_ctx(is_dark: bool) -> (TemplateEngine, minijinja::Value) {
    let palette = GeneratedPalette::from_seed_color_with_options(
        material_colors::color::Rgb::new(0x33, 0x66, 0x99),
        crate::core::PaletteOptions::default(),
    );
    let engine = TemplateEngine::new();
    let ctx = engine.build_context(&palette, is_dark);
    (engine, ctx)
}

fn make_ini_patch(
    path: PathBuf,
    create_if_missing: bool,
    section: Option<&str>,
    set: BTreeMap<String, toml::Value>,
) -> RulePatch {
    RulePatch {
        format: PatchFormat::Ini,
        path,
        create_if_missing,
        when: ThemeCondition::Always,
        section: section.map(str::to_string),
        set,
        template: None,
        content: None,
        position: ImportPosition::default(),
        comment_style: None,
        marker_id: None,
    }
}

fn make_marker_patch(
    path: PathBuf,
    create_if_missing: bool,
    template: Option<&str>,
    content: Option<&str>,
    position: ImportPosition,
    comment_style: Option<CommentStyle>,
    marker_id: Option<&str>,
) -> RulePatch {
    RulePatch {
        format: PatchFormat::MarkerBlock,
        path,
        create_if_missing,
        when: ThemeCondition::Always,
        section: None,
        set: BTreeMap::new(),
        template: template.map(str::to_string),
        content: content.map(str::to_string),
        position,
        comment_style,
        marker_id: marker_id.map(str::to_string),
    }
}

#[test]
fn test_ini_patch_preserves_comments_fonts_spacing_and_crlf() {
    let dir = TempTestDir::new("ini_preserve");
    let ini_path = dir.path.join("settings.ini");
    let original = concat!(
        "; GTK settings comment\r\n",
        "# Secondary hash comment\r\n",
        "[Settings]\r\n",
        "gtk-theme-name = Adwaita\r\n",
        "gtk-font-name = Inter 10\r\n",
        "gtk-icon-theme-name=Papirus\r\n",
        "\r\n",
        "[Other]\r\n",
        "keep-me=yes\r\n",
    );
    fs::write(&ini_path, original).unwrap();

    let (engine, ctx) = test_engine_and_ctx(true);
    let mut set = BTreeMap::new();
    set.insert(
        "gtk-theme-name".to_string(),
        toml::Value::String("{% if is_dark %}adw-gtk3-dark{% else %}adw-gtk3{% endif %}".into()),
    );
    set.insert(
        "gtk-application-prefer-dark-theme".to_string(),
        toml::Value::Boolean(true),
    );
    let patch = make_ini_patch(ini_path.clone(), true, Some("Settings"), set);

    apply_ini_patch(&patch, &ini_path, &engine, &ctx, true).unwrap();

    let updated = fs::read_to_string(&ini_path).unwrap();
    let expected = concat!(
        "; GTK settings comment\r\n",
        "# Secondary hash comment\r\n",
        "[Settings]\r\n",
        "gtk-theme-name = adw-gtk3-dark\r\n",
        "gtk-font-name = Inter 10\r\n",
        "gtk-icon-theme-name=Papirus\r\n",
        "gtk-application-prefer-dark-theme=true\r\n",
        "\r\n",
        "[Other]\r\n",
        "keep-me=yes\r\n",
    );
    assert_eq!(updated, expected);

    // Master backup created once with original contents
    let backup_path = dir.path.join("settings.ini.original");
    assert_eq!(fs::read_to_string(&backup_path).unwrap(), original);

    // Pure content check returns Cow::Borrowed on identical updates
    let mut direct_updates = BTreeMap::new();
    direct_updates.insert("gtk-theme-name".to_string(), "adw-gtk3-dark".to_string());
    direct_updates.insert(
        "gtk-application-prefer-dark-theme".to_string(),
        "true".to_string(),
    );
    let second_cow = patch_ini_content(&updated, Some("Settings"), &direct_updates).unwrap();
    assert!(matches!(second_cow, Cow::Borrowed(_)));

    // Second apply leaves file mtime and content untouched
    let mtime_before = fs::metadata(&ini_path).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    apply_ini_patch(&patch, &ini_path, &engine, &ctx, true).unwrap();
    let mtime_after = fs::metadata(&ini_path).unwrap().modified().unwrap();
    assert_eq!(mtime_before, mtime_after);
    assert_eq!(fs::read_to_string(&ini_path).unwrap(), expected);
    assert_eq!(fs::read_to_string(&backup_path).unwrap(), original);
}

#[test]
fn test_ini_patch_create_if_missing_true_vs_false_and_missing_section() {
    let dir = TempTestDir::new("ini_missing");
    let (engine, ctx) = test_engine_and_ctx(false);

    // 1. Missing file skipped when create_if_missing = false
    let skipped_path = dir.path.join("missing_skip.ini");
    let mut set_skip = BTreeMap::new();
    set_skip.insert("foo".to_string(), toml::Value::String("bar".into()));
    let patch_skip = make_ini_patch(skipped_path.clone(), false, Some("General"), set_skip);
    apply_ini_patch(&patch_skip, &skipped_path, &engine, &ctx, true).unwrap();
    assert!(!skipped_path.exists());

    // 2. Missing file created when create_if_missing = true
    let created_path = dir.path.join("missing_create.ini");
    let mut set_create = BTreeMap::new();
    set_create.insert("alpha".to_string(), toml::Value::Integer(42));
    set_create.insert("mode".to_string(), toml::Value::String("{{ mode }}".into()));
    let patch_create = make_ini_patch(created_path.clone(), true, Some("General"), set_create);
    apply_ini_patch(&patch_create, &created_path, &engine, &ctx, true).unwrap();
    assert_eq!(
        fs::read_to_string(&created_path).unwrap(),
        "[General]\nalpha=42\nmode=light\n"
    );

    // 3. Appends missing [Section] at EOF when existing file lacks it
    let existing = "[First]\na=1\n";
    let mut append_sec = BTreeMap::new();
    append_sec.insert("b".to_string(), "2".to_string());
    let appended = patch_ini_content(existing, Some("Second"), &append_sec).unwrap();
    assert_eq!(appended.as_ref(), "[First]\na=1\n\n[Second]\nb=2\n");

    // 4. Supports section = None pre-section keys (updates existing & inserts before [First])
    let pre_existing = "top_a = old\n\n[First]\ntop_a=ignored_in_section\n";
    let mut pre_updates = BTreeMap::new();
    pre_updates.insert("top_a".to_string(), "new".to_string());
    pre_updates.insert("top_b".to_string(), "added".to_string());
    let patched_pre = patch_ini_content(pre_existing, None, &pre_updates).unwrap();
    assert_eq!(
        patched_pre.as_ref(),
        "top_a = new\ntop_b=added\n\n[First]\ntop_a=ignored_in_section\n"
    );

    // 5. Directory destination returns Config error
    let subdir = dir.path.join("ini_subdir");
    fs::create_dir_all(&subdir).unwrap();
    let mut set_dir = BTreeMap::new();
    set_dir.insert("k".to_string(), toml::Value::String("v".into()));
    let patch_dir = make_ini_patch(subdir.clone(), true, None, set_dir);
    let err = apply_ini_patch(&patch_dir, &subdir, &engine, &ctx, false).unwrap_err();
    assert!(matches!(err, TermonetError::Config(_)));
}

#[test]
fn test_ini_patch_rejects_rendered_newline_injection() {
    let dir = TempTestDir::new("ini_injection");
    let ini_path = dir.path.join("settings.ini");
    let original = "[Settings]\ngtk-theme-name=Adwaita\n";
    fs::write(&ini_path, original).unwrap();

    let (engine, ctx) = test_engine_and_ctx(true);

    for bad_template in [
        "{{ 'Adwaita\\n[Injected]\\nk=v' }}",
        "{{ 'Adwaita\\r[Injected]' }}",
    ] {
        let mut set = BTreeMap::new();
        set.insert(
            "gtk-theme-name".to_string(),
            toml::Value::String(bad_template.to_string()),
        );
        let patch = make_ini_patch(ini_path.clone(), true, Some("Settings"), set);
        let err = apply_ini_patch(&patch, &ini_path, &engine, &ctx, true).unwrap_err();
        assert!(
            matches!(err, TermonetError::Config(_)),
            "expected Config error for {bad_template}, got {err:?}"
        );
        assert_eq!(fs::read_to_string(&ini_path).unwrap(), original);
        assert!(!dir.path.join("settings.ini.original").exists());
    }

    // Direct call to patch_ini_content also rejects '=' or newlines in keys and newlines in values
    let mut bad_key = BTreeMap::new();
    bad_key.insert("bad=key".to_string(), "val".to_string());
    assert!(matches!(
        patch_ini_content(original, Some("Settings"), &bad_key),
        Err(TermonetError::Config(_))
    ));

    let mut bad_val = BTreeMap::new();
    bad_val.insert("k".to_string(), "v\n[Evil]".to_string());
    assert!(matches!(
        patch_ini_content(original, Some("Settings"), &bad_val),
        Err(TermonetError::Config(_))
    ));
}

#[test]
fn test_marker_block_patch_top_bottom_update_custom_id_and_preserves_shebang() {
    let dir = TempTestDir::new("marker_block");
    let (engine, ctx) = test_engine_and_ctx(true);

    // 1. Fresh Top keeps #!/bin/sh at line 0 and does NOT alter legacy pywal lines
    let sh_path = dir.path.join("hook.sh");
    let sh_original = "#!/bin/sh\ninclude ~/.cache/wal/colors.conf\necho done\n";
    fs::write(&sh_path, sh_original).unwrap();

    let patch_top = make_marker_patch(
        sh_path.clone(),
        true,
        None,
        Some("MODE={{ mode }}\nACCENT=1\n"),
        ImportPosition::Top,
        Some(CommentStyle::Hash),
        Some("custom-id"),
    );
    apply_marker_block_patch(
        "test-rule",
        &patch_top,
        &sh_path,
        &engine,
        &ctx,
        None,
        None,
        true,
    )
    .unwrap();

    let sh_after = fs::read_to_string(&sh_path).unwrap();
    assert_eq!(
        sh_after,
        "#!/bin/sh\n# >>> custom-id >>>\nMODE=dark\nACCENT=1\n# <<< custom-id <<<\ninclude ~/.cache/wal/colors.conf\necho done\n"
    );
    assert!(sh_after.contains("include ~/.cache/wal/colors.conf"));
    assert_eq!(
        fs::read_to_string(dir.path.join("hook.sh.original")).unwrap(),
        sh_original
    );

    // 2. Idempotent re-run returns Cow::Borrowed and leaves mtime untouched
    let cow_same = inject_marker_block_cow(
        &sh_after,
        "MODE=dark\nACCENT=1\n",
        ImportPosition::Top,
        CommentStyle::Hash,
        "custom-id",
    )
    .unwrap();
    assert!(matches!(cow_same, Cow::Borrowed(_)));

    let mtime_before = fs::metadata(&sh_path).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    apply_marker_block_patch(
        "test-rule",
        &patch_top,
        &sh_path,
        &engine,
        &ctx,
        None,
        None,
        true,
    )
    .unwrap();
    let mtime_after = fs::metadata(&sh_path).unwrap().modified().unwrap();
    assert_eq!(mtime_before, mtime_after);
    assert_eq!(fs::read_to_string(&sh_path).unwrap(), sh_after);

    // 3. In-place replacement with custom marker_id updates block without duplicating
    let patch_update = make_marker_patch(
        sh_path.clone(),
        true,
        None,
        Some("MODE=updated"),
        ImportPosition::Bottom,
        Some(CommentStyle::Hash),
        Some("custom-id"),
    );
    apply_marker_block_patch(
        "test-rule",
        &patch_update,
        &sh_path,
        &engine,
        &ctx,
        None,
        None,
        true,
    )
    .unwrap();
    let sh_updated = fs::read_to_string(&sh_path).unwrap();
    assert_eq!(
        sh_updated,
        "#!/bin/sh\n# >>> custom-id >>>\nMODE=updated\n# <<< custom-id <<<\ninclude ~/.cache/wal/colors.conf\necho done\n"
    );
    assert_eq!(sh_updated.matches("# >>> custom-id >>>").count(), 1);

    // 4. Fresh Bottom insertion + CommentStyle::from_path fallback (.css -> BlockCss) + external template
    let css_path = dir.path.join("style.css");
    fs::write(&css_path, "window { color: white; }\n").unwrap();
    let tpl_dir = dir.path.join("templates");
    fs::create_dir_all(&tpl_dir).unwrap();
    fs::write(
        tpl_dir.join("block.tmpl"),
        "@define-color bg {{ terminal.background.hex }};\n",
    )
    .unwrap();

    let patch_css = make_marker_patch(
        css_path.clone(),
        true,
        Some("block.tmpl"),
        None,
        ImportPosition::Bottom,
        None,
        None,
    );
    apply_marker_block_patch(
        "test-rule",
        &patch_css,
        &css_path,
        &engine,
        &ctx,
        Some(&tpl_dir),
        None,
        false,
    )
    .unwrap();
    let css_after = fs::read_to_string(&css_path).unwrap();
    assert!(css_after.contains("/* >>> termonet colors >>> */"));
    assert!(css_after.contains("/* <<< termonet colors <<< */"));
    assert!(css_after.starts_with("window { color: white; }\n"));

    // 5. create_if_missing = false skips missing file
    let missing_path = dir.path.join("absent.conf");
    let patch_absent = make_marker_patch(
        missing_path.clone(),
        false,
        None,
        Some("x=1"),
        ImportPosition::Bottom,
        None,
        None,
    );
    apply_marker_block_patch(
        "test-rule",
        &patch_absent,
        &missing_path,
        &engine,
        &ctx,
        None,
        None,
        true,
    )
    .unwrap();
    assert!(!missing_path.exists());

    // 6. Unclosed opening marker returns Err(TermonetError::Template(_))
    let unclosed = "# >>> termonet colors >>>\nx=1\n";
    let err = inject_marker_block_cow(
        unclosed,
        "x=2",
        ImportPosition::Bottom,
        CommentStyle::Hash,
        "termonet colors",
    )
    .unwrap_err();
    assert!(matches!(err, TermonetError::Template(_)));

    // 7. CRLF target normalizes LF template body to CRLF
    let crlf_target = "base=1\r\n";
    let crlf_out = inject_marker_block_cow(
        crlf_target,
        "line1\nline2\n",
        ImportPosition::Bottom,
        CommentStyle::Hash,
        "termonet colors",
    )
    .unwrap();
    assert_eq!(
        crlf_out.as_ref(),
        "base=1\r\n# >>> termonet colors >>>\r\nline1\r\nline2\r\n# <<< termonet colors <<<\r\n"
    );

    // 8. create_if_missing = true creates new file, and directory destination fails cleanly
    let created_marker = dir.path.join("new_marker.lua");
    let patch_create_marker = make_marker_patch(
        created_marker.clone(),
        true,
        None,
        Some("local bg = '{{ terminal.background.hex }}'"),
        ImportPosition::Bottom,
        None,
        None,
    );
    apply_marker_block_patch(
        "test-rule",
        &patch_create_marker,
        &created_marker,
        &engine,
        &ctx,
        None,
        None,
        true,
    )
    .unwrap();
    let created_text = fs::read_to_string(&created_marker).unwrap();
    assert!(created_text.starts_with("-- >>> termonet colors >>>\nlocal bg = '#"));
    assert!(created_text.ends_with("-- <<< termonet colors <<<\n"));

    let marker_subdir = dir.path.join("marker_subdir");
    fs::create_dir_all(&marker_subdir).unwrap();
    let patch_marker_dir = make_marker_patch(
        marker_subdir.clone(),
        true,
        None,
        Some("x=1"),
        ImportPosition::Bottom,
        None,
        None,
    );
    let dir_err = apply_marker_block_patch(
        "test-rule",
        &patch_marker_dir,
        &marker_subdir,
        &engine,
        &ctx,
        None,
        None,
        false,
    )
    .unwrap_err();
    assert!(matches!(dir_err, TermonetError::Config(_)));
}

#[test]
fn test_ini_patch_value_with_outer_spaces_is_idempotent() {
    let mut updates = BTreeMap::new();
    updates.insert("key".to_string(), "  trimmed_val  ".to_string());

    let first = patch_ini_content("[Sec]\nkey = old\n", Some("Sec"), &updates).unwrap();
    assert_eq!(first.as_ref(), "[Sec]\nkey = trimmed_val\n");

    let second = patch_ini_content(&first, Some("Sec"), &updates).unwrap();
    assert!(
        matches!(second, Cow::Borrowed(_)),
        "Repeated apply with outer spaces in value must return Cow::Borrowed"
    );
}
