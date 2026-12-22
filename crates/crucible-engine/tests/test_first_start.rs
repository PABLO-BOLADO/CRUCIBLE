//! First start of a portable installation (portable contract, point d):
//! the host registers the project its configuration declares, exactly as
//! `project.create` would, and a data root that already holds a project is
//! left alone. The portable configuration template of the release script must
//! pass the very validation `project.create` applies to it.

mod common;

use std::sync::Arc;

use common::{actor, repo_root, scratch, TestProbes, SID};
use crucible_core::config::Config;
use crucible_core::log::MemorySink;
use crucible_engine::host::Host;
use crucible_engine::install;

/// The portable configuration template written by `build-portable.ps1`, with
/// the variables the script substitutes filled in.
fn portable_template() -> String {
    let script = std::fs::read_to_string(
        repo_root()
            .join("delivery")
            .join("release")
            .join("build-portable.ps1"),
    )
    .expect("the release script reads");
    let start = script
        .find("$configText = @\"")
        .expect("the script holds the portable configuration template");
    let body_start = start + "$configText = @\"".len();
    let rest = &script[body_start..];
    let end = rest.find("\n\"@").expect("the template here-string ends");
    rest[..end]
        .replace("$projectId", "prj_demo")
        .replace("$sourceProfile", "generic_odm")
        .replace("$mappingTemplate", "generic_odm/cdash-core@3")
}

#[test]
fn the_portable_configuration_template_passes_the_validation_project_create_applies() {
    let text = portable_template();
    let config = Config::from_toml(&text).expect("the portable template is a configuration");
    config
        .validate()
        .expect("the portable template passes Config::validate (GATE 0 keys on)");
    assert!(
        config.runtime.first_start_project,
        "the portable template registers its declared project on first start"
    );
    assert!(config.project.is_some() && config.study.is_some());
}

#[test]
fn a_first_start_registers_the_declared_project_and_a_second_start_leaves_it() {
    let root = scratch("first-start");
    let data_root = root.join("data");
    let config_dir = root.join("bundle").join("config");
    std::fs::create_dir_all(&config_dir).expect("the configuration folder is created");
    let config_path = config_dir.join("crucible.toml");
    // The template's paths are relative to its own folder; point them at the
    // scratch root so nothing outside it is named.
    let text = portable_template()
        .replace(
            "'%LOCALAPPDATA%\\CRUCIBLE\\data'",
            &format!("'{}'", data_root.display()),
        )
        .replace("'..\\", "'");
    std::fs::write(&config_path, &text).expect("the configuration is written");

    let config = crucible_engine::project::read_config(&config_path)
        .expect("the configuration of the host is read and validated");
    // The engine main writes the first-start roles before it builds the host.
    install::ensure_first_start_roles(&data_root, SID).expect("the roles file is written");
    let host = Host::new(
        config,
        data_root.clone(),
        Arc::new(TestProbes::default()),
        Arc::new(MemorySink::new()),
    )
    .expect("the host is built");
    let created = host
        .first_start_project(&config_path, &actor())
        .expect("first start registers the declared project");
    assert_eq!(created.as_deref(), Some("prj_demo"));

    let project = crucible_engine::project::read(&data_root, "prj_demo")
        .expect("the project reads")
        .expect("first start wrote project.json");
    assert_eq!(project.project_id, "prj_demo");
    assert!(
        crucible_engine::keys::load_project_key(&data_root, "prj_demo")
            .expect("the project key reads")
            .is_some(),
        "first start stores the project key K"
    );
    let chain = std::fs::read_to_string(
        data_root
            .join("projects")
            .join("prj_demo")
            .join("audit")
            .join("chains")
            .join("project.jsonl"),
    )
    .expect("the audit chain of the project reads");
    assert!(
        chain.contains("PROJECT_CREATED"),
        "first start records PROJECT_CREATED as project.create does"
    );

    let again = host
        .first_start_project(&config_path, &actor())
        .expect("a second start is not an error");
    assert_eq!(
        again, None,
        "a data root that holds a project is left alone"
    );
}

#[test]
fn the_first_start_roles_of_the_starting_account_are_written_once() {
    let data_root = scratch("first-start-roles");
    let written = install::ensure_first_start_roles(&data_root, "S-1-5-21-1-1001")
        .expect("the roles file is written");
    assert!(written);
    let text = std::fs::read_to_string(data_root.join("config").join("roles.toml"))
        .expect("roles.toml reads");
    assert!(text.contains("S-1-5-21-1-1001"));
    let second = install::ensure_first_start_roles(&data_root, "S-1-5-21-1-1002")
        .expect("an existing roles file is not an error");
    assert!(!second, "an existing roles.toml is never rewritten");
    let unchanged = std::fs::read_to_string(data_root.join("config").join("roles.toml"))
        .expect("roles.toml reads");
    assert_eq!(text, unchanged);
}
