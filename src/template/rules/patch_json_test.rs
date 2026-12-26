use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::GeneratedPalette;
use crate::error::TermonetError;
use crate::template::TemplateEngine;

use super::patch_json::{patch_jsonc_content, render_toml_value_to_json, strip_jsonc_to_json};
use super::{ImportPosition, PatchFormat, ProgramRule, RulePatch, ThemeCondition};

fn apply_json_patch(
    patch: &RulePatch,
    dest: &std::path::Path,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    create_backups: bool,
) -> crate::error::Result<()> {
    let mut patched = patch.clone();
    patched.path = dest.to_path_buf();
    let rule = ProgramRule {
        id: "test-json-rule".to_string(),
        version: 2,
        name: "TestJsonRule".to_string(),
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

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "termonet_patch_json_test_{prefix}_{}_{}",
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

fn make_json_patch(
    path: PathBuf,
    create_if_missing: bool,
    set: BTreeMap<String, toml::Value>,
) -> RulePatch {
    RulePatch {
        format: PatchFormat::Json,
        path,
        create_if_missing,
        when: ThemeCondition::Always,
        section: None,
        set,
        template: None,
        content: None,
        position: ImportPosition::default(),
        comment_style: None,
        marker_id: None,
    }
}

#[test]
fn test_jsonc_preserves_comments_strings_and_trailing_commas() {
    let original = concat!(
        "// Leading file comment\n",
        "{\n",
        "    /* Block comment explaining URL */\n",
        "    \"homepage\": \"https://example.com\",\n",
        "    \"note\": \"/* keep */ and \\\" // keep\",\n",
        "    \"editor.fontSize\": 14, // inline comment on fontSize\n",
        "    \"workbench.colorTheme\": \"Default Dark+\", // inline comment on last\n",
        "}\n",
    );

    let mut updates = serde_json::Map::new();
    updates.insert(
        "workbench.colorTheme".to_string(),
        serde_json::Value::String("Termonet".to_string()),
    );
    updates.insert(
        "editor.tabSize".to_string(),
        serde_json::Value::Number(serde_json::Number::from(2)),
    );

    let updated = patch_jsonc_content(original, &updates).unwrap();
    let updated_str = updated.as_ref();

    assert!(updated_str.contains("// Leading file comment"));
    assert!(updated_str.contains("/* Block comment explaining URL */"));
    assert!(updated_str.contains("\"homepage\": \"https://example.com\""));
    assert!(updated_str.contains("\"note\": \"/* keep */ and \\\" // keep\""));
    assert!(updated_str.contains("// inline comment on fontSize"));
    assert!(updated_str.contains("// inline comment on last"));
    assert!(updated_str.contains("\"workbench.colorTheme\": \"Termonet\","));
    assert!(updated_str.contains("    \"editor.tabSize\": 2,"));

    let stripped = strip_jsonc_to_json(updated_str).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&stripped).unwrap();
    assert_eq!(parsed["homepage"], "https://example.com");
    assert_eq!(parsed["note"], "/* keep */ and \" // keep");
    assert_eq!(parsed["editor.fontSize"], 14);
    assert_eq!(parsed["workbench.colorTheme"], "Termonet");
    assert_eq!(parsed["editor.tabSize"], 2);
}

#[test]
fn test_jsonc_literal_dotted_keys_and_recursive_deep_merge() {
    let original = concat!(
        "{\n",
        "  // Theme selection\n",
        "  \"workbench.colorTheme\": \"Old Theme\",\n",
        "  \"workbench.colorCustomizations\": {\n",
        "    // User's custom cursor\n",
        "    \"editorCursor.foreground\": \"#ffffff\",\n",
        "    \"terminal.background\": \"#000000\",\n",
        "    \"nested\": {\n",
        "      \"keepMe\": true,\n",
        "      \"replaceMe\": \"old\"\n",
        "    }\n",
        "  }\n",
        "}\n",
    );

    let (engine, ctx) = test_engine_and_ctx(true);
    let dir = TempTestDir::new("deep_merge");
    let json_path = dir.path.join("settings.json");
    fs::write(&json_path, original).unwrap();

    let mut nested_table = toml::map::Map::new();
    nested_table.insert(
        "replaceMe".to_string(),
        toml::Value::String("{{ mode }}".into()),
    );
    nested_table.insert("addedNested".to_string(), toml::Value::Integer(7));

    let mut color_custom = toml::map::Map::new();
    color_custom.insert(
        "terminal.background".to_string(),
        toml::Value::String("{{ active.surface.hex }}".into()),
    );
    color_custom.insert(
        "terminal.foreground".to_string(),
        toml::Value::String("{{ active.on_surface.hex }}".into()),
    );
    color_custom.insert("nested".to_string(), toml::Value::Table(nested_table));

    let mut set = BTreeMap::new();
    set.insert(
        "workbench.colorTheme".to_string(),
        toml::Value::String("Termonet Dynamic".into()),
    );
    set.insert(
        "workbench.colorCustomizations".to_string(),
        toml::Value::Table(color_custom),
    );

    let patch = make_json_patch(json_path.clone(), true, set);
    apply_json_patch(&patch, &json_path, &engine, &ctx, true).unwrap();

    let result_text = fs::read_to_string(&json_path).unwrap();
    assert!(result_text.contains("// Theme selection"));
    assert!(result_text.contains("// User's custom cursor"));

    let stripped = strip_jsonc_to_json(&result_text).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&stripped).unwrap();
    let root = parsed.as_object().unwrap();

    // Literal dotted key must NOT be split into {"workbench": {"colorTheme": ...}}
    assert!(root.get("workbench").is_none());
    assert_eq!(root["workbench.colorTheme"], "Termonet Dynamic");

    let cc = root["workbench.colorCustomizations"].as_object().unwrap();
    assert_eq!(cc["editorCursor.foreground"], "#ffffff");
    assert_eq!(
        cc["terminal.background"],
        engine
            .render_string_with_context("{{ active.surface.hex }}", &ctx)
            .unwrap()
    );
    assert_eq!(
        cc["terminal.foreground"],
        engine
            .render_string_with_context("{{ active.on_surface.hex }}", &ctx)
            .unwrap()
    );
    assert_eq!(cc["nested"]["keepMe"], true);
    assert_eq!(cc["nested"]["replaceMe"], "dark");
    assert_eq!(cc["nested"]["addedNested"], 7);
}

#[test]
fn test_jsonc_renders_minijinja_and_handles_empty_and_single_line_objects() {
    let (engine, ctx) = test_engine_and_ctx(false);

    // 1. Recursive render_toml_value_to_json with leaves, arrays, numbers, booleans, datetime, and nested table keys
    let mut nested_table = toml::map::Map::new();
    nested_table.insert(
        "key_{{ mode }}".to_string(),
        toml::Value::String("val={{ mode }}".into()),
    );
    let dt: toml::value::Datetime = "2026-12-05T12:34:56Z".parse().unwrap();

    let mut inner = toml::map::Map::new();
    inner.insert(
        "greeting".to_string(),
        toml::Value::String("mode={{ mode }}".into()),
    );
    inner.insert("enabled".to_string(), toml::Value::Boolean(true));
    inner.insert("count".to_string(), toml::Value::Integer(42));
    inner.insert("ratio".to_string(), toml::Value::Float(1.5));
    inner.insert("timestamp".to_string(), toml::Value::Datetime(dt));
    inner.insert("nested".to_string(), toml::Value::Table(nested_table));
    inner.insert(
        "items".to_string(),
        toml::Value::Array(vec![
            toml::Value::String("{{ mode }}".into()),
            toml::Value::Integer(9),
        ]),
    );
    let rendered_obj =
        render_toml_value_to_json(&toml::Value::Table(inner), &engine, &ctx).unwrap();
    assert_eq!(rendered_obj["greeting"], "mode=light");
    assert_eq!(rendered_obj["enabled"], true);
    assert_eq!(rendered_obj["count"], 42);
    assert_eq!(rendered_obj["ratio"], 1.5);
    assert_eq!(rendered_obj["timestamp"], "2026-12-05T12:34:56Z");
    assert_eq!(rendered_obj["nested"]["key_light"], "val=light");
    assert_eq!(rendered_obj["items"][0], "light");
    assert_eq!(rendered_obj["items"][1], 9);

    // Non-finite float rejected cleanly
    let nan_err = render_toml_value_to_json(&toml::Value::Float(f64::NAN), &engine, &ctx);
    assert!(matches!(nan_err, Err(TermonetError::Config(_))));

    // 2. Empty object `{}`
    let mut updates = serde_json::Map::new();
    updates.insert("alpha".to_string(), serde_json::json!("one"));
    updates.insert("beta".to_string(), serde_json::json!(true));
    let from_empty = patch_jsonc_content("{}", &updates).unwrap();
    let parsed_empty: serde_json::Value =
        serde_json::from_str(&strip_jsonc_to_json(&from_empty).unwrap()).unwrap();
    assert_eq!(parsed_empty["alpha"], "one");
    assert_eq!(parsed_empty["beta"], true);

    // 3. Single-line object `{"a": 1}`
    let mut single_updates = serde_json::Map::new();
    single_updates.insert("b".to_string(), serde_json::json!(2));
    let from_single = patch_jsonc_content(r#"{"a": 1}"#, &single_updates).unwrap();
    let parsed_single: serde_json::Value =
        serde_json::from_str(&strip_jsonc_to_json(&from_single).unwrap()).unwrap();
    assert_eq!(parsed_single["a"], 1);
    assert_eq!(parsed_single["b"], 2);
}

#[test]
fn test_jsonc_create_if_missing_true_vs_false_and_idempotency() {
    let dir = TempTestDir::new("missing_and_idem");
    let (engine, ctx) = test_engine_and_ctx(true);

    // 1. Missing file skipped when create_if_missing = false
    let skip_path = dir.path.join("skip.json");
    let mut skip_set = BTreeMap::new();
    skip_set.insert("a".to_string(), toml::Value::Integer(1));
    let skip_patch = make_json_patch(skip_path.clone(), false, skip_set);
    apply_json_patch(&skip_patch, &skip_path, &engine, &ctx, true).unwrap();
    assert!(!skip_path.exists());

    // 2. Missing file created when create_if_missing = true
    let create_path = dir.path.join("created.json");
    let mut create_set = BTreeMap::new();
    create_set.insert("mode".to_string(), toml::Value::String("{{ mode }}".into()));
    create_set.insert("size".to_string(), toml::Value::Integer(12));
    let create_patch = make_json_patch(create_path.clone(), true, create_set);
    apply_json_patch(&create_patch, &create_path, &engine, &ctx, true).unwrap();
    let created_text = fs::read_to_string(&create_path).unwrap();
    let created_val: serde_json::Value = serde_json::from_str(&created_text).unwrap();
    assert_eq!(created_val["mode"], "dark");
    assert_eq!(created_val["size"], 12);

    // 3. Existing file gets .original backup on first mutation and Cow::Borrowed on repeat
    let existing_path = dir.path.join("existing.jsonc");
    let original_existing = "{\n  // keep\n  \"existing\": true\n}\n";
    fs::write(&existing_path, original_existing).unwrap();
    apply_json_patch(&create_patch, &existing_path, &engine, &ctx, true).unwrap();

    let backup_path = dir.path.join("existing.jsonc.original");
    assert_eq!(fs::read_to_string(&backup_path).unwrap(), original_existing);

    let after_first = fs::read_to_string(&existing_path).unwrap();
    let mut direct_updates = serde_json::Map::new();
    direct_updates.insert("mode".to_string(), serde_json::json!("dark"));
    direct_updates.insert("size".to_string(), serde_json::json!(12));
    let cow_repeat = patch_jsonc_content(&after_first, &direct_updates).unwrap();
    assert!(matches!(cow_repeat, Cow::Borrowed(_)));

    let mtime_before = fs::metadata(&existing_path).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    apply_json_patch(&create_patch, &existing_path, &engine, &ctx, true).unwrap();
    let mtime_after = fs::metadata(&existing_path).unwrap().modified().unwrap();
    assert_eq!(mtime_before, mtime_after);
    assert_eq!(fs::read_to_string(&existing_path).unwrap(), after_first);
}

#[test]
fn test_jsonc_rejects_corrupt_json_and_non_object_root_without_touching_disk() {
    let dir = TempTestDir::new("reject_invalid");
    let (engine, ctx) = test_engine_and_ctx(true);

    let mut set = BTreeMap::new();
    set.insert("theme".to_string(), toml::Value::String("Termonet".into()));

    let invalid_cases = [
        ("corrupt.json", "{ \"a\": [1, 2 "),
        ("unterminated_comment.jsonc", "{ \"a\": 1 } /* unclosed"),
        ("array_root.json", "[1, 2, 3]\n"),
        ("string_root.json", "\"hello\"\n"),
        ("double_comma.json", "[,]\n"),
    ];

    for (filename, content) in invalid_cases {
        let file_path = dir.path.join(filename);
        fs::write(&file_path, content).unwrap();
        let patch = make_json_patch(file_path.clone(), true, set.clone());
        let err = apply_json_patch(&patch, &file_path, &engine, &ctx, true);
        assert!(
            matches!(err, Err(TermonetError::Config(_))),
            "Expected TermonetError::Config for {filename}, got {err:?}"
        );
        assert_eq!(
            fs::read_to_string(&file_path).unwrap(),
            content,
            "File {filename} must remain byte-for-byte untouched on error"
        );
        let backup_path = dir.path.join(format!("{filename}.original"));
        assert!(
            !backup_path.exists(),
            "Backup {backup_path:?} must not be created when patching fails"
        );
    }

    // Destination is a directory -> TermonetError::Config
    let sub_dir = dir.path.join("subdir");
    fs::create_dir_all(&sub_dir).unwrap();
    let dir_patch = make_json_patch(sub_dir.clone(), true, set);
    let dir_err = apply_json_patch(&dir_patch, &sub_dir, &engine, &ctx, true);
    assert!(matches!(dir_err, Err(TermonetError::Config(_))));
}

#[test]
fn test_jsonc_crlf_unicode_keys_and_multiline_block_comment_edge_cases() {
    let original = concat!(
        "{\r\n",
        "  \"workbench\\u002ecolorTheme\": \"Old\",\r\n",
        "  \"last\": 1 /* multi\r\n",
        "    line comment */ }\r\n",
    );

    let mut updates = serde_json::Map::new();
    updates.insert(
        "workbench.colorTheme".to_string(),
        serde_json::Value::String("New".to_string()),
    );
    updates.insert("added".to_string(), serde_json::json!([1, 2]));

    let patched = patch_jsonc_content(original, &updates).unwrap();
    let patched_str = patched.as_ref();
    assert!(patched_str.contains("\r\n"));
    assert!(patched_str.contains("/* multi\r\n    line comment */"));

    let parsed: serde_json::Value =
        serde_json::from_str(&strip_jsonc_to_json(patched_str).unwrap()).unwrap();
    assert_eq!(parsed["workbench.colorTheme"], "New");
    assert_eq!(parsed["last"], 1);
    assert_eq!(parsed["added"], serde_json::json!([1, 2]));
}

#[test]
fn test_jsonc_strips_utf8_bom_and_handles_empty_existing_file() {
    let mut updates = serde_json::Map::new();
    updates.insert(
        "theme".to_string(),
        serde_json::Value::String("Termonet".into()),
    );

    let with_bom = "\u{feff}{\n  \"other\": 1\n}\n";
    let patched_bom = patch_jsonc_content(with_bom, &updates).unwrap();
    assert!(!patched_bom.starts_with('\u{feff}'));
    let parsed: serde_json::Value = serde_json::from_str(patched_bom.as_ref()).unwrap();
    assert_eq!(parsed["other"], 1);
    assert_eq!(parsed["theme"], "Termonet");

    let empty_ws = "\u{feff}   \n\t";
    let patched_empty = patch_jsonc_content(empty_ws, &updates).unwrap();
    let parsed_empty: serde_json::Value = serde_json::from_str(patched_empty.as_ref()).unwrap();
    assert_eq!(parsed_empty["theme"], "Termonet");
}
