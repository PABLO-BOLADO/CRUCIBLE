//! Actor identity, `roles.toml` and capability checks (docs/14 §1.3,
//! docs/03 §12, docs/20 §7.1).
//!
//! * **The actor is the client's account**: SID + `DOMAIN\user`, read by the
//!   host from the pipe at `SecurityIdentification` level. It never travels in
//!   the message and cannot be typed by hand.
//! * **Roles** are assigned by SID in `roles.toml`, which lives **under the
//!   data root** (`<data_root>/config/roles.toml`), not in the project folder
//!   that OneDrive syncs. It changes only through `roles.change`
//!   (`ROLES_ADMIN`, H-207), which is not part of Phase 0.
//! * **Being the host account grants no role**: capabilities come only from
//!   `roles.toml`.
//! * `ROLES_ADMIN` is held by the **administrators group**, not by any of the
//!   four tool roles (H-207).
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-11).** docs/14 §1.3 names
//! `roles.toml` but not its syntax. Phase 0 uses the minimal TOML below:
//!
//! ```toml
//! schema = "crucible.roles.v1"
//!
//! [[actor]]
//! sid = "S-1-5-21-…"
//! roles = ["Operator", "Supervisor"]
//! ```

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::{Capability, ReasonCode, Role};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Schema tag of `roles.toml`.
pub const ROLES_SCHEMA: &str = "crucible.roles.v1";

/// The actor of a call: SID and `DOMAIN\user`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    /// Windows SID.
    pub sid: String,
    /// `DOMAIN\user`.
    pub name: String,
}

impl Actor {
    /// The host's own account, used only for the log and for the pipe DACL.
    pub fn host(sid: impl Into<String>, name: impl Into<String>) -> Actor {
        Actor {
            sid: sid.into(),
            name: name.into(),
        }
    }
}

/// One entry of `roles.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleEntry {
    /// Windows SID.
    pub sid: String,
    /// Roles held by that SID.
    pub roles: Vec<Role>,
}

/// The content of `roles.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolesFile {
    /// Schema tag.
    pub schema: String,
    /// Entries.
    #[serde(default)]
    pub actor: Vec<RoleEntry>,
}

/// The role assignment of the installation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roles {
    by_sid: BTreeMap<String, BTreeSet<Role>>,
}

impl Roles {
    /// Parses `roles.toml`.
    pub fn from_toml(text: &str) -> Result<Roles> {
        let file: RolesFile = toml::from_str(text).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("config/roles.toml")
        })?;
        if file.schema != ROLES_SCHEMA {
            return Err(CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address("config/roles.toml: schema"));
        }
        let mut by_sid: BTreeMap<String, BTreeSet<Role>> = BTreeMap::new();
        for entry in file.actor {
            by_sid.entry(entry.sid).or_default().extend(entry.roles);
        }
        Ok(Roles { by_sid })
    }

    /// An empty assignment: nobody holds anything.
    pub fn empty() -> Roles {
        Roles::default()
    }

    /// The roles held by a SID.
    pub fn roles_of(&self, sid: &str) -> Vec<Role> {
        self.by_sid
            .get(sid)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default()
    }

    /// The capabilities held by a SID.
    pub fn capabilities_of(&self, sid: &str) -> BTreeSet<Capability> {
        let mut capabilities = BTreeSet::new();
        for role in self.roles_of(sid) {
            for capability in Capability::ALL {
                if capability.held_by(role) {
                    capabilities.insert(*capability);
                }
            }
        }
        capabilities
    }

    /// Checks that the actor holds the capability; otherwise exit code 7.
    pub fn check(&self, sid: &str, capability: Capability) -> Result<()> {
        if self.capabilities_of(sid).contains(&capability) {
            Ok(())
        } else {
            Err(CrucibleError::new(ErrorCode::CapabilityDenied)
                .with_reason(ReasonCode::CapabilityDenied)
                .with_address(capability.as_str()))
        }
    }

    /// Every SID in the file: the pipe DACL admits these, plus the host's own
    /// account and the administrators group (docs/20 §7.1).
    pub fn sids(&self) -> Vec<String> {
        self.by_sid.keys().cloned().collect()
    }

    /// `true` when the file has no entry at all.
    pub fn is_empty(&self) -> bool {
        self.by_sid.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-1-1001"
roles = ["Operator"]

[[actor]]
sid = "S-1-5-21-1-1002"
roles = ["Supervisor", "Auditor"]
"#;

    #[test]
    fn roles_are_parsed_and_capabilities_derived() {
        let roles = Roles::from_toml(FILE).unwrap();
        assert_eq!(roles.roles_of("S-1-5-21-1-1001"), vec![Role::Operator]);
        assert_eq!(
            roles.roles_of("S-1-5-21-1-1002"),
            vec![Role::Supervisor, Role::Auditor]
        );
        assert!(roles
            .capabilities_of("S-1-5-21-1-1001")
            .contains(&Capability::Run));
        assert!(!roles
            .capabilities_of("S-1-5-21-1-1001")
            .contains(&Capability::Decide));
        assert!(roles
            .capabilities_of("S-1-5-21-1-1002")
            .contains(&Capability::Decide));
        assert!(roles
            .capabilities_of("S-1-5-21-1-1002")
            .contains(&Capability::Arbitrate));
        assert!(!roles
            .capabilities_of("S-1-5-21-1-1002")
            .contains(&Capability::Load));
    }

    #[test]
    fn an_unknown_sid_holds_nothing() {
        let roles = Roles::from_toml(FILE).unwrap();
        assert!(roles.capabilities_of("S-1-5-21-9-9999").is_empty());
        let err = roles.check("S-1-5-21-9-9999", Capability::Run).unwrap_err();
        assert_eq!(
            err.exit_code,
            crucible_core::taxonomy::ExitCode::CapabilityDenied
        );
    }

    #[test]
    fn roles_admin_is_never_granted_by_a_role() {
        let roles = Roles::from_toml(FILE).unwrap();
        assert!(!roles
            .capabilities_of("S-1-5-21-1-1002")
            .contains(&Capability::RolesAdmin));
    }

    #[test]
    fn an_empty_assignment_denies_everything() {
        let roles = Roles::empty();
        assert!(roles.is_empty());
        for capability in Capability::ALL {
            assert!(
                roles.check("S-1-5-21-1-1001", *capability).is_err(),
                "{capability}"
            );
        }
    }

    #[test]
    fn a_wrong_schema_tag_is_refused() {
        let text = "schema = \"crucible.roles.v2\"\n";
        assert!(Roles::from_toml(text).is_err());
    }

    #[test]
    fn the_sids_are_listed_for_the_pipe_dacl() {
        let roles = Roles::from_toml(FILE).unwrap();
        assert_eq!(roles.sids(), vec!["S-1-5-21-1-1001", "S-1-5-21-1-1002"]);
    }
}
