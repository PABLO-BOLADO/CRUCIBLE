//! `project.json`: the project-level state written only by the engine host
//! (docs/22 §1.1, docs/20 §8, H-174).
//!
//! | Piece | Where it comes from |
//! | --- | --- |
//! | `idempotency_domain`, `target_application`, `sink`, `source_profile`, `mapping_template`, identities | the `[project]` section of the project's configuration (docs/22 §1.1) |
//! | `idem_key_id` | the digest of the domain: it names `K_idem` without revealing it |
//! | `contracts` | every `contract.snapshot` accepted for the project, per identity |
//! | `state` | `OPEN` from `project create`; `CLOSED` with the close act (Phase 7) |
//!
//! docs/20 defines no schema for `project.json`; `schemas/project.v1.json` is
//! the answer of IMPLEMENTATION_NOTES.md Q-31, and the host validates the
//! document against it before every write.

use crucible_core::config::Config;
use crucible_core::contract::Identity;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::jcs;
use crucible_core::schema::Schema;
use crucible_core::taxonomy::{ProjectState, SinkKind, SourceProfile};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Schema tag of `project.json`.
pub const PROJECT_SCHEMA: &str = "crucible.project.v1";

/// The JSON Schema of `project.json`, embedded so that the host validates
/// against the same file as the tests and `verifier-py`.
const SCHEMA_TEXT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../schemas/project.v1.json"
));

/// The compiled schema of `project.json`.
pub fn schema() -> Result<Schema> {
    Schema::from_json(SCHEMA_TEXT)
}

/// The source profile of the project, with its version (docs/24 §4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceProfileRef {
    /// Profile name.
    pub name: SourceProfile,
    /// Profile version, from 1.
    pub version: u32,
}

/// One contract accepted for an identity (docs/22 §1.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedContract {
    /// `contract_hash` of the snapshot (docs/05 §1.0).
    pub contract_hash: Hash,
    /// The run whose `contract.snapshot` recorded it.
    pub run_id: String,
    /// Pinned API version, part of `contract_hash` (H-203).
    pub api_version: String,
    /// Casebook version of the design (docs/23 §3).
    pub casebook_version: String,
    /// The event that recorded the snapshot.
    pub event_id: String,
}

/// The accepted contracts of the two identities.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contracts {
    /// Accepted contracts of `identity_test`.
    pub test: Vec<AcceptedContract>,
    /// Accepted contracts of `identity_prod`.
    pub prod: Vec<AcceptedContract>,
}

impl Contracts {
    /// The last accepted contract of an identity (`test` or `prod`).
    pub fn last(&self, identity: &str) -> Option<&AcceptedContract> {
        match identity {
            "test" => self.test.last(),
            "prod" => self.prod.last(),
            _ => None,
        }
    }

    /// Records an accepted contract, replacing one with the same hash: the
    /// history keeps one entry per distinct contract.
    pub fn accept(&mut self, identity: &str, contract: AcceptedContract) -> Result<()> {
        let list = match identity {
            "test" => &mut self.test,
            "prod" => &mut self.prod,
            _ => {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("contract: identity is test or prod"))
            }
        };
        if let Some(existing) = list
            .iter_mut()
            .find(|entry| entry.contract_hash == contract.contract_hash)
        {
            *existing = contract;
        } else {
            list.push(contract);
        }
        Ok(())
    }
}

/// `project.json` (docs/22 §1.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
    /// Schema tag.
    pub schema: String,
    /// Project identifier.
    pub project_id: String,
    /// `OPEN` or `CLOSED`.
    pub state: ProjectState,
    /// Engine version that created the project (docs/14 §11).
    pub engine_version: String,
    /// The project's configuration file, as an absolute path.
    pub config_path: String,
    /// Study × target vault: what `K_idem` belongs to (H-175).
    pub idempotency_domain: String,
    /// Digest of the domain: names `K_idem` without revealing it.
    pub idem_key_id: Hash,
    /// What the project loads into.
    pub target_application: String,
    /// The sink every run loads through.
    pub sink: SinkKind,
    /// The source profile, with its version.
    pub source_profile: SourceProfileRef,
    /// The pinned mapping template `<profile>/<name>@<version>`.
    pub mapping_template: String,
    /// Identity of the production destination.
    pub identity_prod: Identity,
    /// Identity of the test destination, when the project has one.
    pub identity_test: Option<Identity>,
    /// The accepted contracts per identity.
    pub contracts: Contracts,
}

impl ProjectFile {
    /// Builds the file of a new project from its declarations.
    pub fn new(
        project_id: &str,
        config_path: &Path,
        config: &Config,
        idem_key_id: Hash,
    ) -> Result<ProjectFile> {
        let declared = config.project.as_ref().ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("config: the [project] section is required to create a project")
        })?;
        Ok(ProjectFile {
            schema: PROJECT_SCHEMA.to_string(),
            project_id: project_id.to_string(),
            state: ProjectState::Open,
            engine_version: crucible_core::ENGINE_VERSION.to_string(),
            config_path: config_path.to_string_lossy().to_string(),
            idempotency_domain: declared.idempotency_domain.clone(),
            idem_key_id,
            target_application: declared.target_application.clone(),
            sink: declared.sink,
            source_profile: SourceProfileRef {
                name: declared.source_profile,
                version: declared.source_profile_version,
            },
            mapping_template: declared.mapping_template.clone(),
            identity_prod: declared.identity_prod.clone(),
            identity_test: declared.identity_test.clone(),
            contracts: Contracts::default(),
        })
    }

    /// The identity named `test` or `prod`.
    pub fn identity(&self, which: &str) -> Result<&Identity> {
        match which {
            "prod" => Ok(&self.identity_prod),
            "test" => self.identity_test.as_ref().ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("project: it has no identity_test")
            }),
            _ => Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("project: identity is test or prod")),
        }
    }

    /// The document as a JSON value.
    pub fn to_value(&self) -> Result<serde_json::Value> {
        jcs::to_value(self)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("project.json"))
    }

    /// The canonical bytes written to disk: the JCS form of the document.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let value = self.to_value()?;
        schema()?.validate(&value)?;
        jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("project.json"))
    }

    /// The artifact hash of `project.json` (docs/20 §0.1).
    pub fn artifact_hash(&self) -> Result<Hash> {
        Ok(Hash::of(&self.to_bytes()?))
    }
}

/// Path of `project.json` under a data root.
pub fn path_of(data_root: &Path, project_id: &str) -> PathBuf {
    data_root
        .join("projects")
        .join(project_id)
        .join("project.json")
}

/// Reads `project.json`; `Ok(None)` when the project does not exist.
pub fn read(data_root: &Path, project_id: &str) -> Result<Option<ProjectFile>> {
    let path = path_of(data_root, project_id);
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(&path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("project.json"))?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| CrucibleError::new(ErrorCode::SchemaViolation).with_address("project.json"))?;
    schema()?.validate(&value)?;
    let project: ProjectFile = serde_json::from_value(value)
        .map_err(|_| CrucibleError::new(ErrorCode::SchemaViolation).with_address("project.json"))?;
    if project.project_id != project_id {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("project.json: it belongs to another project"));
    }
    Ok(Some(project))
}

/// Writes `project.json` atomically.
pub fn write(data_root: &Path, project: &ProjectFile) -> Result<()> {
    let path = path_of(data_root, &project.project_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("project directory"))?;
    }
    crucible_ledger::fsutil::atomic_write(&path, &project.to_bytes()?)
}

/// Reads and validates a project's configuration file.
pub fn read_config(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        CrucibleError::new(ErrorCode::InvalidArgument).with_address("config: it cannot be read")
    })?;
    let mut config = Config::from_toml(&text)?;
    crate::install::resolve_runtime_paths(&mut config, path).map_err(|err| {
        CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("config: {err}"))
    })?;
    config.validate()?;
    Ok(config)
}

/// Two paths are the same file when their normalized forms are equal: the
/// comparison is textual, case-insensitive and ignores trailing separators,
/// and it never touches the network (docs/04 GATE 0 #1's rule).
pub fn same_path(left: &Path, right: &Path) -> bool {
    fn normalize(path: &Path) -> String {
        let text = path.to_string_lossy().replace('/', "\\");
        let trimmed = text.trim_end_matches('\\');
        trimmed.to_lowercase()
    }
    normalize(left) == normalize(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::config::ProjectDecl;
    use crucible_core::contract::IdentityKind;
    use crucible_core::taxonomy::SourceProfile as Profile;

    fn identity() -> Identity {
        Identity {
            kind: IdentityKind::File,
            dsn: Some(r"C:\vault\XP-301".to_string()),
            schema: None,
            api_version: Some("26.1".to_string()),
            remote_id: None,
            hosts: Vec::new(),
            extra: [("study".to_string(), "XP-301".to_string())]
                .into_iter()
                .collect(),
        }
    }

    fn declared() -> ProjectDecl {
        ProjectDecl {
            idempotency_domain: "XP-301 x vault-xyz".to_string(),
            target_application: "vault-edc".to_string(),
            sink: SinkKind::SinkEdcMigratorPackage,
            source_profile: Profile::GenericOdm,
            source_profile_version: 1,
            mapping_template: "generic_odm/cdash-core@3".to_string(),
            identity_prod: identity(),
            identity_test: Some(identity()),
            required_external_signoffs: crucible_core::config::default_required_signoffs(),
        }
    }

    fn project() -> ProjectFile {
        let config = Config {
            project: Some(declared()),
            ..Config::default()
        };
        ProjectFile::new(
            "prj_xp-301",
            Path::new(r"C:\cfg\xp-301.toml"),
            &config,
            Hash::of(b"domain"),
        )
        .unwrap()
    }

    #[test]
    fn a_new_project_validates_against_its_schema() {
        let project = project();
        let bytes = project.to_bytes().unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        schema().unwrap().validate(&value).unwrap();
        assert_eq!(value["schema"], serde_json::json!("crucible.project.v1"));
        assert_eq!(value["state"], serde_json::json!("OPEN"));
        assert_eq!(value["contracts"]["test"], serde_json::json!([]));
    }

    #[test]
    fn the_bytes_are_canonical_and_stable() {
        let project = project();
        assert_eq!(project.to_bytes().unwrap(), project.to_bytes().unwrap());
        assert_eq!(
            project.artifact_hash().unwrap(),
            Hash::of(&project.to_bytes().unwrap())
        );
    }

    #[test]
    fn a_project_round_trips_through_the_file() {
        let root = std::env::temp_dir().join("crucible-project-roundtrip");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let project = project();
        write(&root, &project).unwrap();
        let read_back = read(&root, "prj_xp-301").unwrap().unwrap();
        assert_eq!(read_back, project);
        assert!(read(&root, "prj_other").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_accepted_contract_is_recorded_once_per_hash() {
        let mut contracts = Contracts::default();
        let entry = AcceptedContract {
            contract_hash: Hash::of(b"c1"),
            run_id: "run_1".to_string(),
            api_version: "26.1".to_string(),
            casebook_version: "1".to_string(),
            event_id: "evt_project-7".to_string(),
        };
        contracts.accept("prod", entry.clone()).unwrap();
        contracts.accept("prod", entry.clone()).unwrap();
        assert_eq!(contracts.prod.len(), 1);
        let mut next = entry.clone();
        next.contract_hash = Hash::of(b"c2");
        next.run_id = "run_2".to_string();
        contracts.accept("prod", next).unwrap();
        assert_eq!(contracts.prod.len(), 2);
        assert_eq!(contracts.last("prod").unwrap().run_id, "run_2");
        assert!(contracts.last("test").is_none());
        assert!(contracts.accept("other", entry).is_err());
    }

    #[test]
    fn a_configuration_without_the_project_section_cannot_create_a_project() {
        let config = Config::default();
        assert!(ProjectFile::new(
            "prj_xp-301",
            Path::new(r"C:\cfg\xp-301.toml"),
            &config,
            Hash::of(b"domain")
        )
        .is_err());
    }

    #[test]
    fn paths_are_compared_textually() {
        assert!(same_path(
            Path::new(r"C:\cfg\x.toml"),
            Path::new(r"c:/cfg/x.toml")
        ));
        assert!(same_path(
            Path::new(r"C:\cfg\x.toml"),
            Path::new(r"C:\cfg\x.toml\")
        ));
        assert!(!same_path(
            Path::new(r"C:\cfg\x.toml"),
            Path::new(r"C:\cfg\y.toml")
        ));
    }
}
