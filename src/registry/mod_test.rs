use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};

use crate::config::{AppConfig, AppStateCache};
use crate::error::TermonetError;

use super::storage::acquire_lock_file_with_timeout;
use super::*;

struct MockTransport {
    responses: HashMap<String, std::result::Result<String, String>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl MockTransport {
    fn new(responses: HashMap<String, std::result::Result<String, String>>) -> Self {
        Self {
            responses,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl RegistryTransport for MockTransport {
    fn fetch_text(&self, url: &str, max_bytes: usize) -> Result<String> {
        self.calls.lock().unwrap().push(url.to_string());
        match self.responses.get(url) {
            Some(Ok(body)) if body.len() <= max_bytes => Ok(body.clone()),
            Some(Ok(_)) => Err(TermonetError::Registry("exceeds max_bytes".into())),
            Some(Err(msg)) => Err(TermonetError::Registry(msg.clone())),
            None => Err(TermonetError::Registry(format!(
                "404 mock not found: {url}"
            ))),
        }
    }
}

fn temp_registry_paths(suffix: &str) -> RegistryPaths {
    let base = std::env::temp_dir().join(format!(
        "termonet_reg_test_{}_{}",
        suffix,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    RegistryPaths {
        repos_dir: base.join("repos"),
        rules_dir: base.join("rules"),
        templates_dir: base.join("templates"),
        cache_dir: base.join("cache"),
        installed_file: base.join("installed.toml"),
        state_file: base.join("state.toml"),
    }
}

fn sample_rule(name: &str, version: u32, template: &str) -> String {
    format!(
        "version = {version}\nname = \"{name}\"\ntemplate = \"{template}\"\noutput_path = \"~/.config/app/colors.conf\"\ntarget_config = \"~/.config/app/app.conf\"\nimport_line = \"include colors.conf\"\nreload_cmd = \"killall -SIGUSR1 app\"\n"
    )
}

fn sample_tmpl(version: u32) -> String {
    format!("# termonet-version: {version}\nfg = {{{{ active.primary.hex }}}}\n")
}

fn build_manifest(entries: &[(&str, &str, u32, u32, &str, &str, &str)]) -> String {
    let mut out = String::from("schema_version = 1\n\n");
    for &(id, name, rv, tv, min_ver, r_sha, t_sha) in entries {
        out.push_str(&format!(
            "[[programs]]\nid = \"{id}\"\nname = \"{name}\"\ncategory = \"terminal\"\ndescription = \"{name} theme\"\ndescription_ru = \"Тема {name}\"\nrule = \"rules/{id}.toml\"\ntemplate = \"templates/{id}.tmpl\"\nrule_version = {rv}\ntemplate_version = {tv}\nmin_termonet_version = \"{min_ver}\"\nrule_sha256 = \"{r_sha}\"\ntemplate_sha256 = \"{t_sha}\"\n\n"
        ));
    }
    out
}

#[test]
fn test_install_programs_validates_in_memory_and_normalizes_template_name() {
    let paths = temp_registry_paths("install_norm");
    let rule_txt = sample_rule("Foot", 1, "shared_weird_name.tmpl");
    let tmpl_txt = sample_tmpl(1);
    let r_sha = sha256_hex(rule_txt.as_bytes());
    let t_sha = sha256_hex(tmpl_txt.as_bytes());
    let manifest = build_manifest(&[("foot", "Foot", 1, 1, "1.6.0", &r_sha, &t_sha)]);

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(rule_txt));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"),
        Ok(tmpl_txt.clone()),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    let prepared = svc.prepare_install(&["foot".into()], false).unwrap();
    assert_eq!(prepared.len(), 1);
    assert_eq!(
        prepared[0].preview.reload_cmd.as_deref(),
        Some("killall -SIGUSR1 app")
    );

    let installed_ids = svc.commit_install(&prepared, false, false).unwrap();
    assert_eq!(installed_ids, vec!["foot".to_string()]);

    let disk_rule = fs::read_to_string(paths.rules_dir.join("foot.toml")).unwrap();
    let parsed = ProgramRule::from_toml(&disk_rule).unwrap();
    assert_eq!(parsed.template, "foot.tmpl");
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("foot.tmpl")).unwrap(),
        tmpl_txt
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_install_programs_rolls_back_rule_if_template_write_fails() {
    let paths = temp_registry_paths("rollback");
    let rule_txt = sample_rule("Foot", 1, "foot.tmpl");
    let tmpl_txt = sample_tmpl(1);
    let r_sha = sha256_hex(rule_txt.as_bytes());
    let t_sha = sha256_hex(tmpl_txt.as_bytes());
    let manifest = build_manifest(&[("foot", "Foot", 1, 1, "1.6.0", &r_sha, &t_sha)]);

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(rule_txt));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"),
        Ok(tmpl_txt),
    );

    // Force templates_dir/foot.tmpl to be a directory so writing template file fails
    fs::create_dir_all(paths.templates_dir.join("foot.tmpl")).unwrap();

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    let res = svc.install_programs(&["foot".into()], false, false);
    assert!(res.is_err());
    assert!(
        !paths.rules_dir.join("foot.toml").exists(),
        "Rule file must be rolled back when template write fails"
    );
    assert!(!paths.installed_file.exists());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_install_rejects_sha256_mismatch_and_incompatible_version_without_disk_writes() {
    let paths = temp_registry_paths("mismatch");
    let rule_txt = sample_rule("Foot", 1, "foot.tmpl");
    let tmpl_txt = sample_tmpl(1);
    let r_sha = sha256_hex(rule_txt.as_bytes());
    let t_sha = sha256_hex(tmpl_txt.as_bytes());
    let zero_sha = "0".repeat(64);
    let manifest = build_manifest(&[
        ("badhash", "BadHash", 1, 1, "1.6.0", &zero_sha, &t_sha),
        ("future", "Future", 1, 1, "2.0.0", &r_sha, &t_sha),
    ]);

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/rules/badhash.toml"),
        Ok(rule_txt.clone()),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/badhash.tmpl"),
        Ok(tmpl_txt.clone()),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/rules/future.toml"),
        Ok(rule_txt),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/future.tmpl"),
        Ok(tmpl_txt),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    assert!(
        svc.install_programs(&["badhash".into()], false, false)
            .is_err()
    );
    assert!(
        svc.install_programs(&["future".into()], false, false)
            .is_err()
    );
    assert!(!paths.rules_dir.join("badhash.toml").exists());
    assert!(!paths.rules_dir.join("future.toml").exists());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_update_installed_skips_locally_modified_without_force_and_backups_with_force() {
    let paths = temp_registry_paths("update_guard");
    let r1 = sample_rule("Foot", 1, "foot.tmpl");
    let t1 = sample_tmpl(1);
    let r2 = sample_rule("Foot", 2, "foot.tmpl");
    let t2 = sample_tmpl(2);

    let m1 = build_manifest(&[(
        "foot",
        "Foot",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let m2 = build_manifest(&[(
        "foot",
        "Foot",
        2,
        2,
        "1.6.0",
        &sha256_hex(r2.as_bytes()),
        &sha256_hex(t2.as_bytes()),
    )]);

    let mut map1 = HashMap::new();
    map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t1));

    let svc1 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map1),
        "1.6.0".into(),
    );
    svc1.ensure_default_repo_config().unwrap();
    svc1.sync_indexes().unwrap();
    svc1.install_programs(&["foot".into()], false, false)
        .unwrap();

    // User edits local template manually
    fs::write(
        paths.templates_dir.join("foot.tmpl"),
        "# termonet-version: 1\n# user custom tweak\n",
    )
    .unwrap();

    let mut map2 = HashMap::new();
    map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/rules/foot.toml"),
        Ok(r2.clone()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"),
        Ok(t2.clone()),
    );

    let svc2 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map2),
        "1.6.0".into(),
    );
    let rep = svc2.update_installed(false, true).unwrap();
    assert_eq!(rep.skipped_modified, vec!["foot".to_string()]);
    assert!(rep.updated.is_empty());

    // Forced update must backup and overwrite
    let rep_force = svc2.update_installed(true, true).unwrap();
    assert_eq!(rep_force.updated, vec!["foot".to_string()]);
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("foot.tmpl")).unwrap(),
        t2
    );
    assert!(paths.templates_dir.join("foot.tmpl.bak").exists());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_catalog_pins_installed_repo_and_deduplicates_uninstalled_by_priority() {
    let paths = temp_registry_paths("catalog_pin");
    fs::create_dir_all(&paths.repos_dir).unwrap();
    fs::write(
        paths.repos_dir.join("custom.toml"),
        "name = \"custom\"\nurl = \"https://example.com/custom\"\npriority = 100\nenabled = true\n",
    )
    .unwrap();

    let r1 = sample_rule("Kitty", 1, "kitty.tmpl");
    let t1 = sample_tmpl(1);
    let r_custom = sample_rule("Kitty", 99, "kitty.tmpl");
    let r_foot_off = sample_rule("Foot", 1, "foot.tmpl");
    let t_foot_off = sample_tmpl(1);
    let r_foot_cust = sample_rule("Foot", 5, "foot.tmpl");
    let t_foot_cust = sample_tmpl(5);

    let m_official = build_manifest(&[
        (
            "kitty",
            "Kitty",
            1,
            1,
            "1.6.0",
            &sha256_hex(r1.as_bytes()),
            &sha256_hex(t1.as_bytes()),
        ),
        (
            "foot",
            "Foot",
            1,
            1,
            "1.6.0",
            &sha256_hex(r_foot_off.as_bytes()),
            &sha256_hex(t_foot_off.as_bytes()),
        ),
    ]);
    let m_custom = build_manifest(&[
        (
            "kitty",
            "Kitty Custom",
            99,
            1,
            "1.6.0",
            &sha256_hex(r_custom.as_bytes()),
            &sha256_hex(t1.as_bytes()),
        ),
        (
            "foot",
            "Foot Custom",
            5,
            5,
            "1.6.0",
            &sha256_hex(r_foot_cust.as_bytes()),
            &sha256_hex(t_foot_cust.as_bytes()),
        ),
    ]);

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m_official));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/kitty.toml"), Ok(r1));
    map.insert(format!("{OFFICIAL_REPO_URL}/templates/kitty.tmpl"), Ok(t1));
    map.insert(
        "https://example.com/custom/registry.toml".into(),
        Ok(m_custom),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();
    svc.install_programs(&["official/kitty".into()], false, false)
        .unwrap();

    let (catalog, _warnings) = svc.catalog().unwrap();
    let kitty = catalog.iter().find(|e| e.id == "kitty").unwrap();
    assert_eq!(
        kitty.status,
        CatalogStatus::Installed {
            repo: "official".into(),
            update_available: None,
            locally_modified: false,
        }
    );

    let foot = catalog.iter().find(|e| e.id == "foot").unwrap();
    assert_eq!(
        foot.status,
        CatalogStatus::Available {
            repo: "custom".into(),
            compatible: true,
        }
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_malformed_custom_repo_produces_warning_without_breaking_official() {
    let paths = temp_registry_paths("bad_custom_repo");
    fs::create_dir_all(&paths.repos_dir).unwrap();
    fs::write(paths.repos_dir.join("broken.toml"), "not valid = [toml").unwrap();

    let r1 = sample_rule("Kitty", 1, "kitty.tmpl");
    let t1 = sample_tmpl(1);
    let manifest = build_manifest(&[(
        "kitty",
        "Kitty",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    let (repos, repo_warnings) = svc.load_repos().unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].name, OFFICIAL_REPO_NAME);
    assert!(!repo_warnings.is_empty());

    let sync_warnings = svc.sync_indexes().unwrap();
    assert!(!sync_warnings.is_empty());
    let (catalog, _) = svc.catalog().unwrap();
    assert!(catalog.iter().any(|c| c.id == "kitty"));

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_maybe_auto_update_respects_7_day_ttl_and_returns_warning_on_network_error() {
    let paths = temp_registry_paths("auto_ttl");
    let r1 = sample_rule("Kitty", 1, "kitty.tmpl");
    let t1 = sample_tmpl(1);
    let manifest = build_manifest(&[(
        "kitty",
        "Kitty",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/kitty.toml"), Ok(r1));
    map.insert(format!("{OFFICIAL_REPO_URL}/templates/kitty.tmpl"), Ok(t1));

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();
    svc.install_programs(&["kitty".into()], false, false)
        .unwrap();

    let state = AppStateCache::load_from_path(&paths.state_file).unwrap();
    let now = state.last_registry_sync_at.unwrap();

    let cfg_disabled = AppConfig {
        auto_update_rules: false,
        ..Default::default()
    };
    assert_eq!(
        svc.maybe_auto_update(&cfg_disabled, now + WEEKLY_SYNC_INTERVAL_SECS + 10),
        AutoUpdateOutcome::SkippedDisabled
    );

    let cfg = AppConfig {
        auto_update_rules: true,
        ..Default::default()
    };
    assert_eq!(
        svc.maybe_auto_update(&cfg, now + 3600),
        AutoUpdateOutcome::SkippedIntervalNotElapsed
    );

    // Network failure after 7 days must be non-fatal
    let mut failing_map = HashMap::new();
    failing_map.insert(
        format!("{OFFICIAL_REPO_URL}/registry.toml"),
        Err("offline".into()),
    );
    let svc_offline = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(failing_map),
        "1.6.0".into(),
    );
    match svc_offline.maybe_auto_update(&cfg, now + WEEKLY_SYNC_INTERVAL_SECS + 1) {
        AutoUpdateOutcome::FailedNonFatal(msg) => assert!(msg.contains("offline")),
        other => panic!("Expected non-fatal network failure, got {other:?}"),
    }

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_remove_program_deletes_tracked_and_refuses_local_rule() {
    let paths = temp_registry_paths("remove");
    let r1 = sample_rule("Kitty", 1, "kitty.tmpl");
    let t1 = sample_tmpl(1);
    let manifest = build_manifest(&[(
        "kitty",
        "Kitty",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/kitty.toml"), Ok(r1));
    map.insert(format!("{OFFICIAL_REPO_URL}/templates/kitty.tmpl"), Ok(t1));

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();
    svc.install_programs(&["kitty".into()], false, false)
        .unwrap();

    fs::write(
        paths.rules_dir.join("mycustom.toml"),
        sample_rule("MyCustom", 1, "mycustom.tmpl"),
    )
    .unwrap();

    assert!(svc.remove_program("mycustom").is_err());
    assert!(paths.rules_dir.join("mycustom.toml").exists());

    svc.remove_program("kitty").unwrap();
    assert!(!paths.rules_dir.join("kitty.toml").exists());
    assert!(!paths.templates_dir.join("kitty.tmpl").exists());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_deleted_local_files_reconcile_installed_manifest_without_false_conflict() {
    let paths = temp_registry_paths("reconcile_deleted");
    let r1 = sample_rule("Kitty", 1, "kitty.tmpl");
    let t1 = sample_tmpl(1);
    let manifest = build_manifest(&[(
        "kitty",
        "Kitty",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/kitty.toml"), Ok(r1));
    map.insert(format!("{OFFICIAL_REPO_URL}/templates/kitty.tmpl"), Ok(t1));

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();
    svc.install_programs(&["kitty".into()], false, false)
        .unwrap();

    // Manually delete BOTH rule and template from .config while installed.toml remains
    fs::remove_file(paths.rules_dir.join("kitty.toml")).unwrap();
    fs::remove_file(paths.templates_dir.join("kitty.tmpl")).unwrap();

    let (catalog, _) = svc.catalog().unwrap();
    let kitty = catalog.iter().find(|e| e.id == "kitty").unwrap();
    assert_eq!(
        kitty.status,
        CatalogStatus::Available {
            repo: "official".into(),
            compatible: true,
        }
    );

    let installed_raw = fs::read_to_string(&paths.installed_file).unwrap();
    assert!(!installed_raw.contains("id = \"kitty\""));

    let report = svc.update_installed(false, false).unwrap();
    assert!(report.skipped_modified.is_empty());

    // Reinstall must succeed cleanly without --force
    svc.install_programs(&["kitty".into()], false, false)
        .unwrap();
    assert!(paths.rules_dir.join("kitty.toml").exists());

    // Deleting only rules/<id>.toml must reconcile catalog to Available without fake "modified" status,
    // while the leftover untracked template in templates/ still requires --force to overwrite.
    fs::remove_file(paths.rules_dir.join("kitty.toml")).unwrap();
    let (catalog2, _) = svc.catalog().unwrap();
    assert!(matches!(
        catalog2.iter().find(|e| e.id == "kitty").unwrap().status,
        CatalogStatus::Available { .. }
    ));
    assert!(
        svc.install_programs(&["kitty".into()], false, false)
            .is_err()
    );
    svc.install_programs(&["kitty".into()], true, false)
        .unwrap();

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_stress_empty_corrupted_and_oversized_registry_and_repos() {
    let paths = temp_registry_paths("stress_corrupt_repos");
    fs::create_dir_all(&paths.repos_dir).unwrap();

    fs::write(paths.repos_dir.join("empty.toml"), "").unwrap();
    fs::write(paths.repos_dir.join("nullbytes.toml"), "\0\0\0\0").unwrap();
    fs::write(
        paths.repos_dir.join("invalid_utf8.toml"),
        [0xff, 0xfe, 0xfd],
    )
    .unwrap();
    fs::write(
        paths.repos_dir.join("traversal_name.toml"),
        "name = \"../evil\"\nurl = \"https://example.com\"\n",
    )
    .unwrap();
    fs::write(
        paths.repos_dir.join("empty_url.toml"),
        "name = \"emptyurl\"\nurl = \"   \"\n",
    )
    .unwrap();
    fs::write(
        paths.repos_dir.join("huge_garbage.toml"),
        "a = 1\n".repeat(100_000),
    )
    .unwrap();
    fs::create_dir_all(paths.repos_dir.join("dir_as_file.toml")).unwrap();
    fs::write(
        paths.repos_dir.join("official.toml"),
        format!(
            "name = \"official\"\nurl = \"{OFFICIAL_REPO_URL}\"\npriority = 0\nenabled = true\n"
        ),
    )
    .unwrap();

    let mut responses = HashMap::new();
    let bad_manifests = [
        "not toml ][",
        "schema_version = 999\n",
        "schema_version = 0\n",
        "unrelated_key = \"hello\"\n",
        "schema_version = 1\n[[programs]]\nid = \"../escape\"\nname = \"Bad\"\nrule = \"rules/a.toml\"\ntemplate = \"templates/a.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"aa\"\ntemplate_sha256 = \"bb\"\n",
        "schema_version = 1\n[[programs]]\nid = \"good\"\nname = \"Good\"\nrule = \"../secret.toml\"\ntemplate = \"templates/a.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"aa\"\ntemplate_sha256 = \"bb\"\n",
        "schema_version = 1\n[[programs]]\nid = \"good\"\nname = \"Good\"\nrule = \"rules/a.toml\"\ntemplate = \"templates/../../etc/passwd\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"aa\"\ntemplate_sha256 = \"bb\"\n",
        "schema_version = 1\n[[programs]]\nid = \"dup\"\nname = \"A\"\nrule = \"rules/a.toml\"\ntemplate = \"templates/a.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"aa\"\ntemplate_sha256 = \"bb\"\n[[programs]]\nid = \"dup\"\nname = \"B\"\nrule = \"rules/b.toml\"\ntemplate = \"templates/b.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"aa\"\ntemplate_sha256 = \"bb\"\n",
    ];

    for bad in bad_manifests {
        responses.insert(
            format!("{OFFICIAL_REPO_URL}/registry.toml"),
            Ok(bad.to_string()),
        );
        let svc = RegistryService::with_paths_and_transport(
            paths.clone(),
            MockTransport::new(responses.clone()),
            "1.6.0".into(),
        );
        let (repos, warnings) = svc.load_repos().unwrap();
        assert_eq!(repos.len(), 1);
        assert!(!warnings.is_empty());
        assert!(
            svc.sync_indexes().is_err(),
            "Bad manifest must be rejected:\n{bad}"
        );
    }

    // Giant manifest (~4500 entries, under MAX_MANIFEST_BYTES) must parse and catalog cleanly
    let zero_sha = "0".repeat(64);
    let mut big_manifest = String::from("schema_version = 1\n\n");
    for i in 0..4500 {
        big_manifest.push_str(&format!(
            "[[programs]]\nid = \"app-{i:04}\"\nname = \"App {i}\"\ncategory = \"terminal\"\ndescription = \"App\"\ndescription_ru = \"App\"\nrule = \"rules/app-{i:04}.toml\"\ntemplate = \"templates/app-{i:04}.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{zero_sha}\"\ntemplate_sha256 = \"{zero_sha}\"\n\n"
        ));
    }
    assert!(big_manifest.len() < crate::registry::MAX_MANIFEST_BYTES);
    responses.insert(
        format!("{OFFICIAL_REPO_URL}/registry.toml"),
        Ok(big_manifest),
    );
    let svc_big = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(responses),
        "1.6.0".into(),
    );
    let t0 = std::time::Instant::now();
    svc_big.sync_indexes().unwrap();
    let (catalog, _) = svc_big.catalog().unwrap();
    assert_eq!(catalog.len(), 4500);
    assert!(t0.elapsed() < std::time::Duration::from_secs(5));

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_stress_tampered_installed_toml_path_traversal() {
    let paths = temp_registry_paths("tampered_installed");
    let root = paths.repos_dir.parent().unwrap().to_path_buf();
    fs::create_dir_all(&paths.rules_dir).unwrap();
    fs::create_dir_all(&paths.templates_dir).unwrap();

    let victim_rule = root.join("victim.toml");
    let victim_tmpl = root.join("victim.tmpl");
    fs::write(&victim_rule, "important user file").unwrap();
    fs::write(&victim_tmpl, "important template").unwrap();

    let installed_toml = r#"
schema_version = 1

[[installed]]
id = "kitty"
repo = "official"
rule_file = "../victim.toml"
template_file = "../victim.tmpl"
rule_version = 1
template_version = 1
rule_sha256 = "00"
template_sha256 = "00"
"#;
    fs::write(&paths.installed_file, installed_toml).unwrap();

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(HashMap::new()),
        "1.6.0".into(),
    );
    assert!(svc.remove_program("kitty").is_err());
    assert!(victim_rule.exists());
    assert!(victim_tmpl.exists());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn test_stress_update_rules_modified_same_version_and_reset_backups() {
    let paths = temp_registry_paths("update_vs_reset");
    let r1 = sample_rule("Foot", 1, "foot.tmpl");
    let t1 = sample_tmpl(1);
    let m1 = build_manifest(&[(
        "foot",
        "Foot",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"),
        Ok(t1.clone()),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();
    svc.install_programs(&["foot".into()], false, false)
        .unwrap();

    fs::write(paths.templates_dir.join("foot.tmpl"), "USER EDITED\n").unwrap();

    let rep_no_force = svc.update_installed(false, false).unwrap();
    assert_eq!(rep_no_force.skipped_modified, vec!["foot".to_string()]);
    assert!(rep_no_force.updated.is_empty());

    let rep_force_bak = svc.update_installed(true, true).unwrap();
    assert_eq!(rep_force_bak.updated, vec!["foot".to_string()]);
    assert!(paths.templates_dir.join("foot.tmpl.bak").exists());
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("foot.tmpl")).unwrap(),
        t1
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_stress_commit_install_partial_failure_on_manifest_save() {
    let paths = temp_registry_paths("commit_manifest_fail");
    let r1 = sample_rule("Foot", 1, "foot.tmpl");
    let t1 = sample_tmpl(1);
    let m1 = build_manifest(&[(
        "foot",
        "Foot",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
    map.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t1));

    // Directory blocks save_installed_manifest so rollback must remove written rule and template
    fs::create_dir_all(&paths.installed_file).unwrap();

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    assert!(
        svc.install_programs(&["foot".into()], false, false)
            .is_err()
    );
    assert!(!paths.rules_dir.join("foot.toml").exists());
    assert!(!paths.templates_dir.join("foot.tmpl").exists());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_stress_concurrent_sync_catalog_and_install() {
    let paths = temp_registry_paths("concurrency_24");
    let mut map = HashMap::new();
    let mut manifest = String::from("schema_version = 1\n\n");
    for i in 0..24 {
        let id = format!("app{i:02}");
        let r = sample_rule(&format!("App{i:02}"), 1, &format!("{id}.tmpl"));
        let t = sample_tmpl(1);
        manifest.push_str(&format!(
            "[[programs]]\nid = \"{id}\"\nname = \"App{i:02}\"\ncategory = \"terminal\"\ndescription = \"App\"\ndescription_ru = \"App\"\nrule = \"rules/{id}.toml\"\ntemplate = \"templates/{id}.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n\n",
            sha256_hex(r.as_bytes()),
            sha256_hex(t.as_bytes()),
        ));
        map.insert(format!("{OFFICIAL_REPO_URL}/rules/{id}.toml"), Ok(r));
        map.insert(format!("{OFFICIAL_REPO_URL}/templates/{id}.tmpl"), Ok(t));
    }
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));

    let svc = Arc::new(RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.6.0".into(),
    ));
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    let mut handles = Vec::new();
    for i in 0..24 {
        let svc_c = Arc::clone(&svc);
        handles.push(std::thread::spawn(move || {
            let id = format!("app{i:02}");
            let _ = svc_c.sync_indexes();
            let _ = svc_c.catalog();
            svc_c.install_programs(&[id], false, false)
        }));
    }

    for h in handles {
        h.join().expect("worker thread must not panic").unwrap();
    }

    let installed_text = fs::read_to_string(&paths.installed_file).unwrap();
    let installed_manifest: InstalledManifest = toml::from_str(&installed_text).unwrap();
    assert_eq!(installed_manifest.installed.len(), 24);

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_stress_auto_update_skips_when_disabled_or_nothing_installed() {
    let paths = temp_registry_paths("auto_update_skips");
    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(HashMap::new()),
        "1.6.0".into(),
    );
    let mut cfg = AppConfig::default();
    assert_eq!(
        svc.maybe_auto_update(&cfg, 1_000_000),
        AutoUpdateOutcome::SkippedNothingInstalled
    );
    cfg.auto_update_rules = false;
    assert_eq!(
        svc.maybe_auto_update(&cfg, 1_000_000),
        AutoUpdateOutcome::SkippedDisabled
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_acquire_lock_times_out_instead_of_hanging() {
    let paths = temp_registry_paths("lock_timeout");
    let lock_path = paths.installed_file.with_extension("toml.lock");
    let held =
        acquire_lock_file_with_timeout(&lock_path, std::time::Duration::from_secs(1)).unwrap();

    let err = acquire_lock_file_with_timeout(&lock_path, std::time::Duration::from_millis(120))
        .unwrap_err();
    drop(held);
    assert!(
        err.to_string().to_lowercase().contains("lock")
            || err.to_string().to_lowercase().contains("timed out"),
        "Expected lock timeout error, got: {err}"
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_corrupt_installed_toml_fails_instead_of_wiping_manifest() {
    let paths = temp_registry_paths("corrupt_installed");
    fs::create_dir_all(paths.installed_file.parent().unwrap()).unwrap();
    fs::write(&paths.installed_file, "schema_version = [not valid").unwrap();

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(HashMap::new()),
        "1.7.0".into(),
    );
    assert!(svc.prepare_install(&["kitty".into()], false).is_err());
    assert!(svc.commit_install(&[], false, false).is_ok()); // empty is no-op
    assert!(svc.remove_program("kitty").is_err());

    // Non-empty commit_install must also fail on corrupt installed.toml
    let dummy = PreparedInstall {
        preview: InstallPreview {
            id: "kitty".into(),
            repo: "official".into(),
            name: "Kitty".into(),
            output_path: Some("~/.config/kitty/colors.conf".into()),
            target_config: None,
            extra_files: vec![],
            patches: vec![],
            reload_cmd: None,
            reload_trust: crate::template::HookTrustLevel::Green,
            has_local_conflict: false,
            rule_version: 1,
            template_version: 1,
        },
        rule_bytes: b"version = 1\nname = \"Kitty\"\ntemplate = \"kitty.tmpl\"\noutput_path = \"~/.config/kitty/c.conf\"\n".to_vec(),
        template_bytes: Some(b"fg={{theme.primary.hex}}".to_vec()),
        extra_templates: vec![],
        parsed_rule: ProgramRule {
            id: "kitty".into(),
            version: 1,
            name: "Kitty".into(),
            template: "kitty.tmpl".into(),
            output_path: PathBuf::from("~/.config/kitty/c.conf"),
            target_config: None,
            import_line: None,
            import_position: crate::template::ImportPosition::Bottom,
            reload_cmd: None,
            comment_style: None,
            files: vec![],
            patches: vec![],
        },
    };
    assert!(svc.commit_install(&[dummy], false, false).is_err());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_prepare_install_accepts_uppercase_sha256_and_blocks_red_hook() {
    let paths = temp_registry_paths("upper_sha_red");
    let r_ok = sample_rule("Kitty", 1, "kitty.tmpl");
    let t_ok = sample_tmpl(1);
    let r_red = "version = 1\nname = \"Evil\"\ntemplate = \"evil.tmpl\"\noutput_path = \"~/.config/evil/c.conf\"\nreload_cmd = \"sudo rm -rf /\"\n".to_string();
    let t_red = sample_tmpl(1);

    let manifest = build_manifest(&[
        (
            "kitty",
            "Kitty",
            1,
            1,
            "1.6.0",
            &sha256_hex(r_ok.as_bytes()).to_ascii_uppercase(),
            &sha256_hex(t_ok.as_bytes()).to_ascii_uppercase(),
        ),
        (
            "evil",
            "Evil",
            1,
            1,
            "1.6.0",
            &sha256_hex(r_red.as_bytes()),
            &sha256_hex(t_red.as_bytes()),
        ),
    ]);

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/kitty.toml"), Ok(r_ok));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kitty.tmpl"),
        Ok(t_ok),
    );
    map.insert(format!("{OFFICIAL_REPO_URL}/rules/evil.toml"), Ok(r_red));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/evil.tmpl"),
        Ok(t_red),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.7.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    let prepared = svc.prepare_install(&["kitty".into()], false).unwrap();
    assert_eq!(prepared.len(), 1);
    assert!(svc.prepare_install(&["evil".into()], false).is_err());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_commit_install_rolls_back_entire_batch_on_second_package_error() {
    let paths = temp_registry_paths("batch_rollback");
    fs::create_dir_all(&paths.rules_dir).unwrap();
    fs::create_dir_all(&paths.templates_dir).unwrap();

    let make_prepared = |id: &str| {
        PreparedInstall {
        preview: InstallPreview {
            id: id.into(),
            repo: "official".into(),
            name: id.into(),
            output_path: Some(format!("~/.config/{id}/c.conf")),
            target_config: None,
            extra_files: vec![],
            patches: vec![],
            reload_cmd: None,
            reload_trust: crate::template::HookTrustLevel::Green,
            has_local_conflict: false,
            rule_version: 1,
            template_version: 1,
        },
        rule_bytes: format!(
            "version = 1\nname = \"{id}\"\ntemplate = \"{id}.tmpl\"\noutput_path = \"~/.config/{id}/c.conf\"\n"
        )
        .into_bytes(),
        template_bytes: Some(b"fg={{theme.primary.hex}}".to_vec()),
        extra_templates: vec![],
        parsed_rule: ProgramRule {
            id: id.into(),
            version: 1,
            name: id.into(),
            template: format!("{id}.tmpl"),
            output_path: PathBuf::from(format!("~/.config/{id}/c.conf")),
            target_config: None,
            import_line: None,
            import_position: crate::template::ImportPosition::Bottom,
            reload_cmd: None,
            comment_style: None,
            files: vec![],
            patches: vec![],
        },
    }
    };

    // Block second package template write with a directory
    fs::create_dir_all(paths.templates_dir.join("pkg2.tmpl")).unwrap();

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(HashMap::new()),
        "1.7.0".into(),
    );
    let res = svc.commit_install(
        &[make_prepared("pkg1"), make_prepared("pkg2")],
        false,
        false,
    );
    assert!(res.is_err());
    assert!(
        !paths.rules_dir.join("pkg1.toml").exists(),
        "First package rule must be rolled back when second package fails"
    );
    assert!(
        !paths.templates_dir.join("pkg1.tmpl").exists(),
        "First package template must be rolled back when second package fails"
    );
    assert!(
        !paths.installed_file.exists(),
        "installed.toml must not retain pkg1 after batch rollback"
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_update_flags_changed_hook_without_force() {
    let paths = temp_registry_paths("hook_changed");
    let r1 = sample_rule("Foot", 1, "foot.tmpl");
    let t1 = sample_tmpl(1);
    let m1 = build_manifest(&[(
        "foot",
        "Foot",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map1 = HashMap::new();
    map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"),
        Ok(t1.clone()),
    );

    let svc1 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map1),
        "1.7.0".into(),
    );
    svc1.ensure_default_repo_config().unwrap();
    svc1.sync_indexes().unwrap();
    svc1.install_programs(&["foot".into()], false, false)
        .unwrap();

    // Upstream v2 changes reload_cmd from `killall -SIGUSR1 app` to a custom script (Yellow)
    let r2 = "version = 2\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\nreload_cmd = \"systemctl --user restart foot\"\n".to_string();
    let m2 = build_manifest(&[(
        "foot",
        "Foot",
        2,
        1,
        "1.6.0",
        &sha256_hex(r2.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let mut map2 = HashMap::new();
    map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
    map2.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r2));
    map2.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t1));

    let svc2 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map2),
        "1.7.0".into(),
    );
    let rep = svc2.update_installed(false, false).unwrap();
    assert_eq!(rep.skipped_hook_changed, vec!["foot".to_string()]);
    assert!(rep.updated.is_empty());

    let rep_force = svc2.update_installed(true, false).unwrap();
    assert_eq!(rep_force.updated, vec!["foot".to_string()]);

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_prepare_and_commit_multi_template_package_and_remove() {
    let paths = temp_registry_paths("v2_multi_pkg");
    let rule_txt = concat!(
        "version = 2\n",
        "name = \"Kvantum\"\n",
        "template = \"ignored_upstream.tmpl\"\n",
        "output_path = \"~/.config/Kvantum/Termonet/Termonet.kvconfig\"\n",
        "[[files]]\n",
        "template = \"kvantum-svg.tmpl\"\n",
        "output_path = \"~/.config/Kvantum/Termonet/Termonet.svg\"\n",
        "write_mode = \"overwrite\"\n",
        "when = \"dark\"\n",
        "[[patches]]\n",
        "format = \"ini\"\n",
        "path = \"~/.config/Kvantum/kvantum.kvconfig\"\n",
        "section = \"General\"\n",
        "[patches.set]\n",
        "theme = \"Termonet\"\n",
    );
    let primary_tmpl = "# termonet-version: 1\n[General]\ncolor={{ active.primary.hex }}\n";
    let extra_tmpl = "# termonet-version: 2\n<svg fill=\"{{ active.primary.hex }}\"/>\n";

    let r_sha = sha256_hex(rule_txt.as_bytes());
    let t_sha = sha256_hex(primary_tmpl.as_bytes());
    let e_sha = sha256_hex(extra_tmpl.as_bytes());

    let manifest = format!(
        "schema_version = 2\n\n[[programs]]\nid = \"kvantum\"\nname = \"Kvantum\"\ncategory = \"desktop\"\nrule = \"rules/kvantum.toml\"\ntemplate = \"templates/kvantum.tmpl\"\nrule_version = 2\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{r_sha}\"\ntemplate_sha256 = \"{t_sha}\"\n\n[[programs.extra_templates]]\npath = \"templates/kvantum/svg.tmpl\"\nfilename = \"kvantum-svg.tmpl\"\nversion = 2\nsha256 = \"{e_sha}\"\n"
    );

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/rules/kvantum.toml"),
        Ok(rule_txt.to_string()),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum.tmpl"),
        Ok(primary_tmpl.to_string()),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum/svg.tmpl"),
        Ok(extra_tmpl.to_string()),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map.clone()),
        "1.8.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    let prepared = svc.prepare_install(&["kvantum".into()], false).unwrap();
    assert_eq!(prepared.len(), 1);
    let pv = &prepared[0].preview;
    assert_eq!(
        pv.output_path.as_deref(),
        Some("~/.config/Kvantum/Termonet/Termonet.kvconfig")
    );
    assert_eq!(pv.extra_files.len(), 1);
    assert_eq!(
        pv.extra_files[0].output_path,
        "~/.config/Kvantum/Termonet/Termonet.svg"
    );
    assert_eq!(
        pv.extra_files[0].write_mode,
        crate::template::WriteMode::Overwrite
    );
    assert_eq!(
        pv.extra_files[0].when,
        crate::template::ThemeCondition::Dark
    );
    assert_eq!(pv.patches.len(), 1);
    assert_eq!(pv.patches[0].path, "~/.config/Kvantum/kvantum.kvconfig");
    assert_eq!(pv.patches[0].format, crate::template::PatchFormat::Ini);
    assert!(pv.patches[0].create_if_missing);

    svc.commit_install(&prepared, false, false).unwrap();
    assert!(paths.rules_dir.join("kvantum.toml").is_file());
    assert!(paths.templates_dir.join("kvantum.tmpl").is_file());
    assert!(paths.templates_dir.join("kvantum-svg.tmpl").is_file());
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("kvantum-svg.tmpl")).unwrap(),
        extra_tmpl
    );

    // Extra template SHA mismatch must reject without touching disk
    let mut bad_map = map;
    bad_map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum/svg.tmpl"),
        Ok("tampered".to_string()),
    );
    let svc_bad = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(bad_map),
        "1.8.0".into(),
    );
    assert!(svc_bad.prepare_install(&["kvantum".into()], true).is_err());

    // Remove deletes rule + primary + all extra templates cleanly
    svc.remove_program("kvantum").unwrap();
    assert!(!paths.rules_dir.join("kvantum.toml").exists());
    assert!(!paths.templates_dir.join("kvantum.tmpl").exists());
    assert!(!paths.templates_dir.join("kvantum-svg.tmpl").exists());

    // Also test patch-only v2 package without primary template
    let patch_only_rule = concat!(
        "version = 1\n",
        "name = \"PatchOnly\"\n",
        "[[patches]]\n",
        "format = \"json\"\n",
        "path = \"~/.config/app/settings.json\"\n",
        "[patches.set]\n",
        "\"workbench.colorTheme\" = \"Termonet\"\n",
    );
    let po_sha = sha256_hex(patch_only_rule.as_bytes());
    let po_manifest = format!(
        "schema_version = 2\n\n[[programs]]\nid = \"patchonly\"\nname = \"PatchOnly\"\nrule = \"rules/patchonly.toml\"\nrule_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{po_sha}\"\n"
    );
    let mut po_map = HashMap::new();
    po_map.insert(
        format!("{OFFICIAL_REPO_URL}/registry.toml"),
        Ok(po_manifest),
    );
    po_map.insert(
        format!("{OFFICIAL_REPO_URL}/rules/patchonly.toml"),
        Ok(patch_only_rule.to_string()),
    );
    let svc_po = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(po_map),
        "1.8.0".into(),
    );
    svc_po.sync_indexes().unwrap();
    let po_prep = svc_po
        .prepare_install(&["patchonly".into()], false)
        .unwrap();
    assert!(po_prep[0].preview.output_path.is_none());
    assert!(po_prep[0].template_bytes.is_none());
    svc_po.commit_install(&po_prep, false, false).unwrap();
    assert!(paths.rules_dir.join("patchonly.toml").is_file());
    svc_po.remove_program("patchonly").unwrap();
    assert!(!paths.rules_dir.join("patchonly.toml").exists());

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_prepare_install_rejects_missing_extra_template_ref_bad_patch_jinja_and_unsafe_paths() {
    let paths = temp_registry_paths("v2_prepare_rejects");

    let cases: Vec<(&str, &str)> = vec![
        (
            "missing_tpl",
            concat!(
                "version = 1\nname = \"Missing\"\n",
                "[[files]]\ntemplate = \"undeclared.tmpl\"\noutput_path = \"~/.config/app/a.conf\"\n",
            ),
        ),
        (
            "traversal_tpl",
            concat!(
                "version = 1\nname = \"Trav\"\n",
                "[[files]]\ntemplate = \"../secret.tmpl\"\noutput_path = \"~/.config/app/a.conf\"\n",
            ),
        ),
        (
            "bad_file_jinja",
            concat!(
                "version = 1\nname = \"BadJinja\"\n",
                "[[files]]\ncontent = \"{{ unclosed\"\noutput_path = \"~/.config/app/a.conf\"\n",
            ),
        ),
        (
            "bad_patch_marker_jinja",
            concat!(
                "version = 1\nname = \"BadPatchMarker\"\n",
                "[[patches]]\nformat = \"marker_block\"\npath = \"~/.config/app/a.conf\"\ncontent = \"{% if bad %}\"\n",
            ),
        ),
        (
            "bad_patch_nested_json_jinja",
            concat!(
                "version = 1\nname = \"BadPatchJson\"\n",
                "[[patches]]\nformat = \"json\"\npath = \"~/.config/app/a.json\"\n",
                "[patches.set.nested]\ncolor = \"{{ broken\"\n",
            ),
        ),
        (
            "unsafe_file_path",
            concat!(
                "version = 1\nname = \"UnsafeFile\"\n",
                "[[files]]\ncontent = \"ok\"\noutput_path = \"~/.ssh/authorized_keys\"\nwhen = \"light\"\n",
            ),
        ),
        (
            "unsafe_patch_path",
            concat!(
                "version = 1\nname = \"UnsafePatch\"\n",
                "[[patches]]\nformat = \"ini\"\npath = \"/etc/passwd\"\n[patches.set]\na = \"b\"\n",
            ),
        ),
    ];

    for (id, rule_txt) in cases {
        let r_sha = sha256_hex(rule_txt.as_bytes());
        let manifest = format!(
            "schema_version = 2\n\n[[programs]]\nid = \"{id}\"\nname = \"{id}\"\nrule = \"rules/{id}.toml\"\nrule_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{r_sha}\"\n"
        );
        let mut map = HashMap::new();
        map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
        map.insert(
            format!("{OFFICIAL_REPO_URL}/rules/{id}.toml"),
            Ok(rule_txt.to_string()),
        );

        let svc = RegistryService::with_paths_and_transport(
            paths.clone(),
            MockTransport::new(map),
            "1.8.0".into(),
        );
        svc.ensure_default_repo_config().unwrap();
        svc.sync_indexes().unwrap();

        let res = svc.prepare_install(&[id.into()], false);
        assert!(
            res.is_err(),
            "Expected prepare_install to reject case '{id}'"
        );
    }

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_commit_install_rejects_cross_package_template_filename_collision_and_cleans_obsolete_on_upgrade()
 {
    let paths = temp_registry_paths("v2_ownership_obsolete");

    let rule_a_v1 = concat!(
        "version = 1\nname = \"AppA\"\ntemplate = \"a.tmpl\"\noutput_path = \"~/.config/a/a.conf\"\n",
        "[[files]]\ntemplate = \"shared.tmpl\"\noutput_path = \"~/.config/a/shared.conf\"\n",
        "[[files]]\ntemplate = \"obsolete.tmpl\"\noutput_path = \"~/.config/a/obs.conf\"\n",
    );
    let tmpl_a = "# termonet-version: 1\na={{ active.primary.hex }}\n";
    let tmpl_shared = "# termonet-version: 1\ns={{ active.primary.hex }}\n";
    let tmpl_obs = "# termonet-version: 1\no={{ active.primary.hex }}\n";

    let rule_b = concat!(
        "version = 1\nname = \"AppB\"\ntemplate = \"b.tmpl\"\noutput_path = \"~/.config/b/b.conf\"\n",
        "[[files]]\ntemplate = \"shared.tmpl\"\noutput_path = \"~/.config/b/shared.conf\"\n",
    );
    let tmpl_b = "# termonet-version: 1\nb={{ active.primary.hex }}\n";

    let m1 = format!(
        concat!(
            "schema_version = 2\n\n",
            "[[programs]]\nid = \"appa\"\nname = \"AppA\"\nrule = \"rules/appa.toml\"\ntemplate = \"templates/appa.tmpl\"\n",
            "rule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{ra}\"\ntemplate_sha256 = \"{ta}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/appa/shared.tmpl\"\nversion = 1\nsha256 = \"{ts}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/appa/obsolete.tmpl\"\nversion = 1\nsha256 = \"{to}\"\n\n",
            "[[programs]]\nid = \"appb\"\nname = \"AppB\"\nrule = \"rules/appb.toml\"\ntemplate = \"templates/appb.tmpl\"\n",
            "rule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{rb}\"\ntemplate_sha256 = \"{tb}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/appb/shared.tmpl\"\nversion = 1\nsha256 = \"{ts}\"\n",
        ),
        ra = sha256_hex(rule_a_v1.as_bytes()),
        ta = sha256_hex(tmpl_a.as_bytes()),
        ts = sha256_hex(tmpl_shared.as_bytes()),
        to = sha256_hex(tmpl_obs.as_bytes()),
        rb = sha256_hex(rule_b.as_bytes()),
        tb = sha256_hex(tmpl_b.as_bytes()),
    );

    let mut map1 = HashMap::new();
    map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/rules/appa.toml"),
        Ok(rule_a_v1.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appa.tmpl"),
        Ok(tmpl_a.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appa/shared.tmpl"),
        Ok(tmpl_shared.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appa/obsolete.tmpl"),
        Ok(tmpl_obs.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/rules/appb.toml"),
        Ok(rule_b.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appb.tmpl"),
        Ok(tmpl_b.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appb/shared.tmpl"),
        Ok(tmpl_shared.into()),
    );

    let svc1 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map1),
        "1.8.0".into(),
    );
    svc1.ensure_default_repo_config().unwrap();
    svc1.sync_indexes().unwrap();

    // Install appa first
    svc1.install_programs(&["appa".into()], false, false)
        .unwrap();
    assert!(paths.templates_dir.join("shared.tmpl").is_file());
    assert!(paths.templates_dir.join("obsolete.tmpl").is_file());

    // Installing appb claiming shared.tmpl must be rejected under lock (even with force = true)
    let prep_b = svc1.prepare_install(&["appb".into()], true).unwrap();
    let collision_err = svc1.commit_install(&prep_b, true, false).unwrap_err();
    assert!(
        collision_err
            .to_string()
            .to_lowercase()
            .contains("collision")
            || collision_err.to_string().to_lowercase().contains("owned"),
        "Expected template ownership collision error, got: {collision_err}"
    );
    assert!(!paths.rules_dir.join("appb.toml").exists());
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("shared.tmpl")).unwrap(),
        tmpl_shared
    );

    // Upgrade appa v2 dropping obsolete.tmpl, paired with a failing batch item appc to test rollback
    let rule_a_v2 = concat!(
        "version = 2\nname = \"AppA\"\ntemplate = \"appa.tmpl\"\noutput_path = \"~/.config/a/a.conf\"\n",
        "[[files]]\ntemplate = \"shared.tmpl\"\noutput_path = \"~/.config/a/shared.conf\"\n",
    );
    let rule_c = "version = 1\nname = \"AppC\"\ntemplate = \"appc.tmpl\"\noutput_path = \"~/.config/c/c.conf\"\n";
    let tmpl_c = "# termonet-version: 1\nc={{ active.primary.hex }}\n";

    let m2 = format!(
        concat!(
            "schema_version = 2\n\n",
            "[[programs]]\nid = \"appa\"\nname = \"AppA\"\nrule = \"rules/appa.toml\"\ntemplate = \"templates/appa.tmpl\"\n",
            "rule_version = 2\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{ra2}\"\ntemplate_sha256 = \"{ta}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/appa/shared.tmpl\"\nversion = 1\nsha256 = \"{ts}\"\n\n",
            "[[programs]]\nid = \"appc\"\nname = \"AppC\"\nrule = \"rules/appc.toml\"\ntemplate = \"templates/appc.tmpl\"\n",
            "rule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{rc}\"\ntemplate_sha256 = \"{tc}\"\n",
        ),
        ra2 = sha256_hex(rule_a_v2.as_bytes()),
        ta = sha256_hex(tmpl_a.as_bytes()),
        ts = sha256_hex(tmpl_shared.as_bytes()),
        rc = sha256_hex(rule_c.as_bytes()),
        tc = sha256_hex(tmpl_c.as_bytes()),
    );
    let mut map2 = HashMap::new();
    map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/rules/appa.toml"),
        Ok(rule_a_v2.into()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appa.tmpl"),
        Ok(tmpl_a.into()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appa/shared.tmpl"),
        Ok(tmpl_shared.into()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/rules/appc.toml"),
        Ok(rule_c.into()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/templates/appc.tmpl"),
        Ok(tmpl_c.into()),
    );

    let svc2 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map2),
        "1.8.0".into(),
    );
    svc2.sync_indexes().unwrap();

    // Force appc.tmpl write failure so batch [appa, appc] rolls back
    let blocking_dir = paths.templates_dir.join("appc.tmpl");
    fs::create_dir_all(&blocking_dir).unwrap();
    let prep_batch = svc2
        .prepare_install(&["appa".into(), "appc".into()], true)
        .unwrap();
    assert!(svc2.commit_install(&prep_batch, true, false).is_err());

    // Rollback must restore obsolete.tmpl and appa v1 rule
    assert!(
        paths.templates_dir.join("obsolete.tmpl").is_file(),
        "Obsolete extra template must be restored if upgrade rolls back"
    );
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("obsolete.tmpl")).unwrap(),
        tmpl_obs
    );
    let installed_after_rb: InstalledManifest =
        toml::from_str(&fs::read_to_string(&paths.installed_file).unwrap()).unwrap();
    assert_eq!(installed_after_rb.installed[0].rule_version, 1);

    // Now upgrade appa alone -> obsolete.tmpl must be deleted cleanly
    let _ = fs::remove_dir_all(&blocking_dir);
    let rep = svc2
        .update_specific_ids(&["appa".into()], false, false)
        .unwrap();
    assert_eq!(rep.updated, vec!["appa".to_string()]);
    assert!(
        !paths.templates_dir.join("obsolete.tmpl").exists(),
        "Obsolete extra template must be deleted after successful upgrade"
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_update_and_catalog_detect_extra_template_modifications_and_version_bumps() {
    let paths = temp_registry_paths("v2_update_catalog");
    let rule_txt = concat!(
        "version = 1\nname = \"Kvantum\"\ntemplate = \"kvantum.tmpl\"\noutput_path = \"~/.config/k/k.kvconfig\"\n",
        "[[files]]\ntemplate = \"kvantum-svg.tmpl\"\noutput_path = \"~/.config/k/k.svg\"\n",
    );
    let primary_tmpl = "# termonet-version: 1\nfg={{ active.primary.hex }}\n";
    let extra_v1 = "# termonet-version: 1\n<svg fill=\"{{ active.primary.hex }}\"/>\n";
    let extra_v2 = "# termonet-version: 2\n<svg fill=\"{{ active.secondary.hex }}\"/>\n";

    let m1 = format!(
        concat!(
            "schema_version = 2\n\n[[programs]]\nid = \"kvantum\"\nname = \"Kvantum\"\n",
            "rule = \"rules/kvantum.toml\"\ntemplate = \"templates/kvantum.tmpl\"\n",
            "rule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\n",
            "rule_sha256 = \"{rs}\"\ntemplate_sha256 = \"{ts}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/kvantum/kvantum-svg.tmpl\"\nversion = 1\nsha256 = \"{es}\"\n",
        ),
        rs = sha256_hex(rule_txt.as_bytes()),
        ts = sha256_hex(primary_tmpl.as_bytes()),
        es = sha256_hex(extra_v1.as_bytes()),
    );
    let m2 = format!(
        concat!(
            "schema_version = 2\n\n[[programs]]\nid = \"kvantum\"\nname = \"Kvantum\"\n",
            "rule = \"rules/kvantum.toml\"\ntemplate = \"templates/kvantum.tmpl\"\n",
            "rule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\n",
            "rule_sha256 = \"{rs}\"\ntemplate_sha256 = \"{ts}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/kvantum/kvantum-svg.tmpl\"\nversion = 2\nsha256 = \"{es2}\"\n",
        ),
        rs = sha256_hex(rule_txt.as_bytes()),
        ts = sha256_hex(primary_tmpl.as_bytes()),
        es2 = sha256_hex(extra_v2.as_bytes()),
    );

    let mut map1 = HashMap::new();
    map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/rules/kvantum.toml"),
        Ok(rule_txt.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum.tmpl"),
        Ok(primary_tmpl.into()),
    );
    map1.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum/kvantum-svg.tmpl"),
        Ok(extra_v1.into()),
    );

    let svc1 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map1),
        "1.8.0".into(),
    );
    svc1.ensure_default_repo_config().unwrap();
    svc1.sync_indexes().unwrap();
    svc1.install_programs(&["kvantum".into()], false, false)
        .unwrap();

    // Edit extra template locally -> locally_modified = true, non-forced update skips
    fs::write(paths.templates_dir.join("kvantum-svg.tmpl"), "USER TWEAK\n").unwrap();

    let mut map2 = HashMap::new();
    map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/rules/kvantum.toml"),
        Ok(rule_txt.into()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum.tmpl"),
        Ok(primary_tmpl.into()),
    );
    map2.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum/kvantum-svg.tmpl"),
        Ok(extra_v2.into()),
    );

    let svc2 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map2),
        "1.8.0".into(),
    );
    svc2.sync_indexes().unwrap();

    let (catalog_mod, _) = svc2.catalog().unwrap();
    let entry_mod = catalog_mod.iter().find(|e| e.id == "kvantum").unwrap();
    assert_eq!(
        entry_mod.status,
        CatalogStatus::Installed {
            repo: "official".into(),
            update_available: Some((1, 1)),
            locally_modified: true,
        }
    );

    let rep_skip = svc2.update_installed(false, false).unwrap();
    assert_eq!(rep_skip.skipped_modified, vec!["kvantum".to_string()]);
    assert!(rep_skip.updated.is_empty());

    // Restore extra_v1 so locally_modified is false -> only extra_templates[0].version bump triggers update
    fs::write(paths.templates_dir.join("kvantum-svg.tmpl"), extra_v1).unwrap();
    let (catalog_clean, _) = svc2.catalog().unwrap();
    let entry_clean = catalog_clean.iter().find(|e| e.id == "kvantum").unwrap();
    assert_eq!(
        entry_clean.status,
        CatalogStatus::Installed {
            repo: "official".into(),
            update_available: Some((1, 1)),
            locally_modified: false,
        }
    );

    let rep_upd = svc2.update_installed(false, false).unwrap();
    assert_eq!(rep_upd.updated, vec!["kvantum".to_string()]);
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("kvantum-svg.tmpl")).unwrap(),
        extra_v2
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_install_rejects_untracked_templates_without_force_and_backups_with_force() {
    let paths = temp_registry_paths("v2_untracked_tpl_conflict");
    fs::create_dir_all(&paths.templates_dir).unwrap();

    let rule_txt = concat!(
        "version = 2\n",
        "name = \"Kvantum\"\n",
        "template = \"kvantum.tmpl\"\n",
        "output_path = \"~/.config/k/k.kvconfig\"\n",
        "[[files]]\n",
        "template = \"kvantum-svg.tmpl\"\n",
        "output_path = \"~/.config/k/k.svg\"\n",
    );
    let primary_tmpl = "# termonet-version: 1\nfg={{ active.primary.hex }}\n";
    let extra_tmpl = "# termonet-version: 1\n<svg fill=\"{{ active.primary.hex }}\"/>\n";
    let r_sha = sha256_hex(rule_txt.as_bytes());
    let t_sha = sha256_hex(primary_tmpl.as_bytes());
    let e_sha = sha256_hex(extra_tmpl.as_bytes());

    let manifest = format!(
        concat!(
            "schema_version = 2\n\n[[programs]]\nid = \"kvantum\"\nname = \"Kvantum\"\n",
            "rule = \"rules/kvantum.toml\"\ntemplate = \"templates/kvantum.tmpl\"\n",
            "rule_version = 2\ntemplate_version = 1\nmin_termonet_version = \"1.8.0\"\n",
            "rule_sha256 = \"{r_sha}\"\ntemplate_sha256 = \"{t_sha}\"\n",
            "[[programs.extra_templates]]\npath = \"templates/kvantum/kvantum-svg.tmpl\"\n",
            "version = 1\nsha256 = \"{e_sha}\"\n",
        ),
        r_sha = r_sha,
        t_sha = t_sha,
        e_sha = e_sha,
    );

    let mut map = HashMap::new();
    map.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(manifest));
    map.insert(
        format!("{OFFICIAL_REPO_URL}/rules/kvantum.toml"),
        Ok(rule_txt.into()),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum.tmpl"),
        Ok(primary_tmpl.into()),
    );
    map.insert(
        format!("{OFFICIAL_REPO_URL}/templates/kvantum/kvantum-svg.tmpl"),
        Ok(extra_tmpl.into()),
    );

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "1.8.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    // Case 1: Untracked local <id>.tmpl blocks install when !force and stays untouched
    let untracked_primary = paths.templates_dir.join("kvantum.tmpl");
    let custom_primary_body = "# user handwritten primary template\n";
    fs::write(&untracked_primary, custom_primary_body).unwrap();

    let err_primary = svc
        .install_programs(&["kvantum".into()], false, false)
        .unwrap_err();
    assert!(
        err_primary.to_string().contains("--force"),
        "Expected conflict error for untracked primary template, got: {err_primary}"
    );
    assert_eq!(
        fs::read_to_string(&untracked_primary).unwrap(),
        custom_primary_body
    );
    assert!(!paths.rules_dir.join("kvantum.toml").exists());

    // Even if prepared with force = true, commit_install(..., force = false, ...) must still block
    let prepared_forced = svc.prepare_install(&["kvantum".into()], true).unwrap();
    assert!(prepared_forced[0].preview.has_local_conflict);
    assert!(svc.commit_install(&prepared_forced, false, false).is_err());
    assert_eq!(
        fs::read_to_string(&untracked_primary).unwrap(),
        custom_primary_body
    );

    fs::remove_file(&untracked_primary).unwrap();

    // Case 2: Untracked local extra template blocks install when !force and stays untouched
    let untracked_extra = paths.templates_dir.join("kvantum-svg.tmpl");
    let custom_extra_body = "<!-- user custom svg template -->\n";
    fs::write(&untracked_extra, custom_extra_body).unwrap();

    let err_extra = svc
        .install_programs(&["kvantum".into()], false, false)
        .unwrap_err();
    assert!(
        err_extra.to_string().contains("--force"),
        "Expected conflict error for untracked extra template, got: {err_extra}"
    );
    assert_eq!(
        fs::read_to_string(&untracked_extra).unwrap(),
        custom_extra_body
    );
    assert!(!paths.rules_dir.join("kvantum.toml").exists());

    // Case 3: force = true with create_backups = true succeeds and backs up untracked local file
    let prepared_extra_forced = svc.prepare_install(&["kvantum".into()], true).unwrap();
    assert!(prepared_extra_forced[0].preview.has_local_conflict);
    svc.commit_install(&prepared_extra_forced, true, true)
        .unwrap();

    assert_eq!(fs::read_to_string(&untracked_extra).unwrap(), extra_tmpl);
    assert_eq!(
        fs::read_to_string(paths.templates_dir.join("kvantum-svg.tmpl.bak")).unwrap(),
        custom_extra_body
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_sync_indexes_rejects_invalid_v1_and_v2_manifest_template_rules() {
    let paths = temp_registry_paths("validate_manifest_v1_v2");
    let valid_sha = "a".repeat(64);

    let bad_manifests = [
        // v1 manifest with empty template
        format!(
            concat!(
                "schema_version = 1\n\n[[programs]]\nid = \"kitty\"\nname = \"Kitty\"\n",
                "rule = \"rules/kitty.toml\"\ntemplate = \"\"\nrule_version = 1\ntemplate_version = 1\n",
                "min_termonet_version = \"1.8.0\"\nrule_sha256 = \"{valid_sha}\"\ntemplate_sha256 = \"{valid_sha}\"\n",
            ),
            valid_sha = valid_sha,
        ),
        // v2 manifest with template set and template_sha256 omitted
        format!(
            concat!(
                "schema_version = 2\n\n[[programs]]\nid = \"kitty\"\nname = \"Kitty\"\n",
                "rule = \"rules/kitty.toml\"\ntemplate = \"templates/kitty.tmpl\"\nrule_version = 1\ntemplate_version = 1\n",
                "min_termonet_version = \"1.8.0\"\nrule_sha256 = \"{valid_sha}\"\n",
            ),
            valid_sha = valid_sha,
        ),
        // v2 manifest with template omitted and template_sha256 set
        format!(
            concat!(
                "schema_version = 2\n\n[[programs]]\nid = \"kitty\"\nname = \"Kitty\"\n",
                "rule = \"rules/kitty.toml\"\nrule_version = 1\ntemplate_version = 0\n",
                "min_termonet_version = \"1.8.0\"\nrule_sha256 = \"{valid_sha}\"\ntemplate_sha256 = \"{valid_sha}\"\n",
            ),
            valid_sha = valid_sha,
        ),
        // v2 manifest with duplicate local filenames across extra_templates
        format!(
            concat!(
                "schema_version = 2\n\n[[programs]]\nid = \"kvantum\"\nname = \"Kvantum\"\n",
                "rule = \"rules/kvantum.toml\"\nrule_version = 1\nmin_termonet_version = \"1.8.0\"\n",
                "rule_sha256 = \"{valid_sha}\"\n",
                "[[programs.extra_templates]]\npath = \"templates/a/shared.tmpl\"\nversion = 1\nsha256 = \"{valid_sha}\"\n",
                "[[programs.extra_templates]]\npath = \"templates/b/other.tmpl\"\nfilename = \"shared.tmpl\"\nversion = 1\nsha256 = \"{valid_sha}\"\n",
            ),
            valid_sha = valid_sha,
        ),
        // v2 manifest where extra_templates local filename collides with primary <id>.tmpl
        format!(
            concat!(
                "schema_version = 2\n\n[[programs]]\nid = \"kitty\"\nname = \"Kitty\"\n",
                "rule = \"rules/kitty.toml\"\ntemplate = \"templates/kitty.tmpl\"\nrule_version = 1\ntemplate_version = 1\n",
                "min_termonet_version = \"1.8.0\"\nrule_sha256 = \"{valid_sha}\"\ntemplate_sha256 = \"{valid_sha}\"\n",
                "[[programs.extra_templates]]\npath = \"templates/extra/kitty.tmpl\"\nversion = 1\nsha256 = \"{valid_sha}\"\n",
            ),
            valid_sha = valid_sha,
        ),
    ];

    for bad in bad_manifests {
        let mut map = HashMap::new();
        map.insert(
            format!("{OFFICIAL_REPO_URL}/registry.toml"),
            Ok(bad.clone()),
        );

        let svc = RegistryService::with_paths_and_transport(
            paths.clone(),
            MockTransport::new(map),
            "1.8.0".into(),
        );
        svc.ensure_default_repo_config().unwrap();
        let res = svc.sync_indexes();
        assert!(
            res.is_err(),
            "Expected sync_indexes to reject invalid manifest:\n{bad}"
        );
    }

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_sync_indexes_if_empty_fetches_newly_added_uncached_enabled_repo() {
    let paths = temp_registry_paths("sync_missing_second_repo");
    fs::create_dir_all(&paths.repos_dir).unwrap();
    fs::create_dir_all(&paths.cache_dir).unwrap();

    let repo1_url = "https://repo1.example.invalid";
    let repo2_url = "https://repo2.example.invalid";
    fs::write(
        paths.repos_dir.join("repo1.toml"),
        format!("name = \"repo1\"\nurl = \"{repo1_url}\"\npriority = 10\nenabled = true\n"),
    )
    .unwrap();
    fs::write(
        paths.repos_dir.join("repo2.toml"),
        format!("name = \"repo2\"\nurl = \"{repo2_url}\"\npriority = 5\nenabled = true\n"),
    )
    .unwrap();

    let m1 = "schema_version = 2\nprograms = []\n".to_string();
    let r2 = "version = 2\nname = \"ExtraApp\"\n[[patches]]\nformat = \"ini\"\npath = \"~/.config/extra/app.ini\"\nsection = \"Theme\"\n[patches.set]\ncolor = \"{{ active.primary.hex }}\"\n";
    let m2 = format!(
        "schema_version = 2\n\n[[programs]]\nid = \"extra-app\"\nname = \"ExtraApp\"\ncategory = \"tools\"\nrule = \"rules/extra.toml\"\nrule_version = 1\nmin_termonet_version = \"1.8.0\"\nrule_sha256 = \"{}\"\n",
        sha256_hex(r2.as_bytes())
    );

    // Pre-populate cache ONLY for repo1; repo2 has no cached manifest yet
    fs::write(paths.cache_dir.join("repo1.toml"), &m1).unwrap();

    let mut map = HashMap::new();
    map.insert(format!("{repo1_url}/registry.toml"), Ok(m1));
    map.insert(format!("{repo2_url}/registry.toml"), Ok(m2));

    let svc = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map),
        "2.0.0".into(),
    );
    svc.sync_indexes_if_empty().unwrap();

    assert!(
        paths.cache_dir.join("repo2.toml").is_file(),
        "sync_indexes_if_empty must fetch missing cache for newly enabled repo2"
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

struct HookedTransport<F> {
    responses: HashMap<String, std::result::Result<String, String>>,
    on_fetch: Mutex<Option<F>>,
}

impl<F: FnMut(&str) + Send> HookedTransport<F> {
    fn new(responses: HashMap<String, std::result::Result<String, String>>, on_fetch: F) -> Self {
        Self {
            responses,
            on_fetch: Mutex::new(Some(on_fetch)),
        }
    }
}

impl<F: FnMut(&str) + Send> RegistryTransport for HookedTransport<F> {
    fn fetch_text(&self, url: &str, max_bytes: usize) -> Result<String> {
        if let Some(cb) = self.on_fetch.lock().unwrap().as_mut() {
            cb(url);
        }
        match self.responses.get(url) {
            Some(Ok(body)) if body.len() <= max_bytes => Ok(body.clone()),
            Some(Ok(_)) => Err(TermonetError::Registry("exceeds max_bytes".into())),
            Some(Err(msg)) => Err(TermonetError::Registry(msg.clone())),
            None => Err(TermonetError::Registry(format!(
                "404 mock not found: {url}"
            ))),
        }
    }
}

#[test]
fn test_update_skips_when_locally_modified_during_fetch() {
    let paths = temp_registry_paths("update_toctou_mod");
    let r1 = sample_rule("Foot", 1, "foot.tmpl");
    let t1 = sample_tmpl(1);
    let r2 = sample_rule("Foot", 2, "foot.tmpl");
    let t2 = sample_tmpl(2);

    let m1 = build_manifest(&[(
        "foot",
        "Foot",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let m2 = build_manifest(&[(
        "foot",
        "Foot",
        2,
        2,
        "1.6.0",
        &sha256_hex(r2.as_bytes()),
        &sha256_hex(t2.as_bytes()),
    )]);

    let mut map1 = HashMap::new();
    map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t1));

    let svc1 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map1),
        "1.6.0".into(),
    );
    svc1.ensure_default_repo_config().unwrap();
    svc1.sync_indexes().unwrap();
    svc1.install_programs(&["foot".into()], false, false)
        .unwrap();

    let mut map2 = HashMap::new();
    map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
    map2.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r2));
    map2.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t2));

    let tmpl_path = paths.templates_dir.join("foot.tmpl");
    let tmpl_path_cb = tmpl_path.clone();
    let user_edit = "# termonet-version: 1\n# concurrent user edit\n";
    let fired = std::sync::atomic::AtomicBool::new(false);
    let svc2 = RegistryService::with_paths_and_transport(
        paths.clone(),
        HookedTransport::new(map2, move |url: &str| {
            if url.ends_with("/templates/foot.tmpl")
                && !fired.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                fs::write(&tmpl_path_cb, user_edit).unwrap();
            }
        }),
        "1.6.0".into(),
    );

    let report = svc2.update_installed(false, false).unwrap();
    assert!(report.updated.is_empty());
    assert_eq!(report.skipped_modified, vec!["foot".to_string()]);
    assert_eq!(fs::read_to_string(&tmpl_path).unwrap(), user_edit);

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_update_does_not_resurrect_package_removed_during_fetch() {
    for force in [false, true] {
        let paths = temp_registry_paths(&format!("update_toctou_remove_{force}"));
        let r1 = sample_rule("Foot", 1, "foot.tmpl");
        let t1 = sample_tmpl(1);
        let r2 = sample_rule("Foot", 2, "foot.tmpl");
        let t2 = sample_tmpl(2);

        let m1 = build_manifest(&[(
            "foot",
            "Foot",
            1,
            1,
            "1.6.0",
            &sha256_hex(r1.as_bytes()),
            &sha256_hex(t1.as_bytes()),
        )]);
        let m2 = build_manifest(&[(
            "foot",
            "Foot",
            2,
            2,
            "1.6.0",
            &sha256_hex(r2.as_bytes()),
            &sha256_hex(t2.as_bytes()),
        )]);

        let mut map1 = HashMap::new();
        map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
        map1.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
        map1.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t1));

        let svc1 = RegistryService::with_paths_and_transport(
            paths.clone(),
            MockTransport::new(map1),
            "1.6.0".into(),
        );
        svc1.ensure_default_repo_config().unwrap();
        svc1.sync_indexes().unwrap();
        svc1.install_programs(&["foot".into()], false, false)
            .unwrap();

        let mut map2 = HashMap::new();
        map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
        map2.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r2));
        map2.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t2));

        let paths_cb = paths.clone();
        let fired = std::sync::atomic::AtomicBool::new(false);
        let svc2 = RegistryService::with_paths_and_transport(
            paths.clone(),
            HookedTransport::new(map2, move |url: &str| {
                if url.ends_with("/templates/foot.tmpl")
                    && !fired.swap(true, std::sync::atomic::Ordering::SeqCst)
                {
                    let remover = RegistryService::with_paths_and_transport(
                        paths_cb.clone(),
                        MockTransport::new(HashMap::new()),
                        "1.6.0".into(),
                    );
                    remover.remove_program("foot").unwrap();
                }
            }),
            "1.6.0".into(),
        );

        let report = svc2.update_installed(force, false).unwrap();
        assert!(
            report.updated.is_empty(),
            "Removed package must not be resurrected (force={force})"
        );
        assert!(!paths.rules_dir.join("foot.toml").exists());
        assert!(
            svc2.load_installed_manifest()
                .unwrap()
                .installed
                .iter()
                .all(|e| e.id != "foot")
        );

        let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
    }
}

#[test]
fn test_update_skips_when_hook_changed_on_disk_during_fetch() {
    let paths = temp_registry_paths("update_toctou_hook");
    let r1 = sample_rule("Foot", 1, "foot.tmpl");
    let t1 = sample_tmpl(1);
    let r2 = sample_rule("Foot", 2, "foot.tmpl");
    let t2 = sample_tmpl(2);

    let m1 = build_manifest(&[(
        "foot",
        "Foot",
        1,
        1,
        "1.6.0",
        &sha256_hex(r1.as_bytes()),
        &sha256_hex(t1.as_bytes()),
    )]);
    let m2 = build_manifest(&[(
        "foot",
        "Foot",
        2,
        2,
        "1.6.0",
        &sha256_hex(r2.as_bytes()),
        &sha256_hex(t2.as_bytes()),
    )]);

    let mut map1 = HashMap::new();
    map1.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r1));
    map1.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t1));

    let svc1 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map1),
        "1.6.0".into(),
    );
    svc1.ensure_default_repo_config().unwrap();
    svc1.sync_indexes().unwrap();
    svc1.install_programs(&["foot".into()], false, false)
        .unwrap();

    let mut map2 = HashMap::new();
    map2.insert(format!("{OFFICIAL_REPO_URL}/registry.toml"), Ok(m2));
    map2.insert(format!("{OFFICIAL_REPO_URL}/rules/foot.toml"), Ok(r2));
    map2.insert(format!("{OFFICIAL_REPO_URL}/templates/foot.tmpl"), Ok(t2));

    let svc2 = RegistryService::with_paths_and_transport(
        paths.clone(),
        MockTransport::new(map2),
        "1.6.0".into(),
    );
    svc2.sync_indexes().unwrap();
    let prepared = svc2.prepare_install(&["foot".into()], true).unwrap();

    // Update installed manifest hash to match a concurrently edited rule whose reload_cmd changed.
    let edited_rule = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\ntarget_config = \"~/.config/app/app.conf\"\nimport_line = \"include colors.conf\"\nreload_cmd = \"pkill -USR2 app\"\n";
    let rule_path = paths.rules_dir.join("foot.toml");
    fs::write(&rule_path, edited_rule).unwrap();
    let mut manifest = svc2.load_installed_manifest().unwrap();
    manifest.installed[0].rule_sha256 = sha256_hex(edited_rule.as_bytes());
    svc2.save_installed_manifest(&manifest).unwrap();

    let outcome = svc2.commit_updates(&prepared, false, false).unwrap();
    assert!(outcome.updated.is_empty());
    assert_eq!(outcome.skipped_hook_changed, vec!["foot".to_string()]);
    assert_eq!(fs::read_to_string(&rule_path).unwrap(), edited_rule);

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}

#[test]
fn test_sync_indexes_and_prepare_install_parallel_fetches() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    struct ConcurrencyTrackingTransport {
        responses: HashMap<String, String>,
        in_flight: AtomicUsize,
        max_in_flight: AtomicUsize,
    }

    impl RegistryTransport for ConcurrencyTrackingTransport {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> Result<String> {
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            let res = self
                .responses
                .get(url)
                .cloned()
                .ok_or_else(|| TermonetError::Registry(format!("404: {url}")));
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            res
        }
    }

    let paths = temp_registry_paths("parallel_http");
    fs::create_dir_all(&paths.repos_dir).unwrap();
    let mut responses = HashMap::new();
    let mut specs = Vec::new();
    let mut m0_programs = String::new();

    for i in 0..4 {
        let base_url = format!("https://par{i}.example.invalid");
        fs::write(
            paths.repos_dir.join(format!("repo{i}.toml")),
            format!("name = \"repo{i}\"\nurl = \"{base_url}\"\npriority = {i}\nenabled = true\n"),
        )
        .unwrap();
        if i == 0 {
            for j in 0..4 {
                let id = format!("pkg{j}");
                let rule = sample_rule(&format!("Pkg{j}"), 1, &format!("{id}.tmpl"));
                let tmpl = sample_tmpl(1);
                m0_programs.push_str(&format!(
                    "[[programs]]\nid = \"{id}\"\nname = \"Pkg{j}\"\ncategory = \"tools\"\nrule = \"rules/{id}.toml\"\ntemplate = \"templates/{id}.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n\n",
                    sha256_hex(rule.as_bytes()),
                    sha256_hex(tmpl.as_bytes()),
                ));
                responses.insert(format!("{base_url}/rules/{id}.toml"), rule);
                responses.insert(format!("{base_url}/templates/{id}.tmpl"), tmpl);
                specs.push(format!("repo0/{id}"));
            }
            responses.insert(
                format!("{base_url}/registry.toml"),
                format!("schema_version = 1\n\n{m0_programs}"),
            );
        } else {
            responses.insert(
                format!("{base_url}/registry.toml"),
                "schema_version = 1\nprograms = []\n".to_string(),
            );
        }
    }

    let transport = ConcurrencyTrackingTransport {
        responses,
        in_flight: AtomicUsize::new(0),
        max_in_flight: AtomicUsize::new(0),
    };
    let svc = RegistryService::with_paths_and_transport(paths.clone(), transport, "2.0.0".into());

    svc.sync_indexes().unwrap();
    assert!(
        svc.transport.max_in_flight.load(Ordering::SeqCst) > 1,
        "sync_indexes should fetch multiple repositories concurrently"
    );

    svc.transport.max_in_flight.store(0, Ordering::SeqCst);
    let prepared = svc.prepare_install(&specs, true).unwrap();
    assert_eq!(prepared.len(), 4);
    assert_eq!(
        prepared
            .iter()
            .map(|p| p.preview.id.as_str())
            .collect::<Vec<_>>(),
        vec!["pkg0", "pkg1", "pkg2", "pkg3"]
    );
    assert!(
        svc.transport.max_in_flight.load(Ordering::SeqCst) > 1,
        "prepare_install should fetch multiple assets concurrently"
    );
    assert!(
        svc.transport.max_in_flight.load(Ordering::SeqCst) <= MAX_CONCURRENT_HTTP_FETCHES,
        "prepare_install must respect MAX_CONCURRENT_HTTP_FETCHES cap"
    );

    let _ = fs::remove_dir_all(paths.repos_dir.parent().unwrap());
}
