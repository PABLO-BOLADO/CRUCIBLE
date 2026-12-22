//! The `TargetContract` of an EDC sink (docs/05 §1, §1.6).
//!
//! A contract has **either** a `design` (the EDC sinks) **or** `objects`,
//! `fields` and `relations` (every other sink); a plan that mixes them does
//! not compile. This one carries the design.
//!
//! The identity of `sink_edc_migrator_package` is `kind = File`: the sink
//! writes a package and never connects, so the `remote_id` check of GATE 0 and
//! GATE 5 is made by whoever runs the load, and the report declares it
//! (docs/05 §1.1).

use crucible_core::contract::{
    Capabilities, Field, Identity, Object, Relation, StudyDesign, TargetContract, UsedContractParts,
};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::SinkKind;

use crate::sinks::edc_capabilities;

/// The contract of an EDC sink: the study design at one casebook version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdcContract {
    identity_prod: Identity,
    identity_test: Option<Identity>,
    design: StudyDesign,
    capabilities: Capabilities,
}

impl EdcContract {
    /// Builds the contract of an EDC sink.
    ///
    /// The design's own `capabilities` are replaced by the ones the sink
    /// declares (docs/05 §1.6.6); they are not part of the canonical CDE.
    pub fn new(
        mut design: StudyDesign,
        identity_prod: Identity,
        identity_test: Option<Identity>,
        sink: SinkKind,
    ) -> Result<EdcContract> {
        let capabilities = edc_capabilities(sink).ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("contract: the sink is not an EDC sink")
        })?;
        design.capabilities = capabilities.clone();
        Ok(EdcContract {
            identity_prod,
            identity_test,
            design,
            capabilities,
        })
    }

    /// The design, with the capabilities of the sink.
    pub fn design(&self) -> &StudyDesign {
        &self.design
    }

    /// `contract_hash` of the production identity: over the whole canonical
    /// design, plus the SDS hash and the pinned API version (docs/05 §1.0).
    pub fn contract_hash(&self) -> Result<Hash> {
        let api_version = self.identity_prod.api_version.clone().unwrap_or_default();
        self.design.contract_hash(&api_version)
    }

    /// The binding hash of one identity (`test` or `prod`), read separately:
    /// a sandbox and production drift apart (docs/05 §1.0, H-71).
    pub fn contract_hash_of(&self, identity: &Identity) -> Result<Hash> {
        let api_version = identity.api_version.clone().unwrap_or_default();
        self.design.contract_hash(&api_version)
    }
}

impl TargetContract for EdcContract {
    fn identity_prod(&self) -> &Identity {
        &self.identity_prod
    }

    fn identity_test(&self) -> Option<&Identity> {
        self.identity_test.as_ref()
    }

    fn design(&self) -> Option<&StudyDesign> {
        Some(&self.design)
    }

    fn objects(&self) -> &[Object] {
        &[]
    }

    fn fields(&self) -> &[Field] {
        &[]
    }

    fn relations(&self) -> &[Relation] {
        &[]
    }

    fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }

    fn contract_hash(&self, _used: &UsedContractParts) -> Result<Hash> {
        // For the EDC sinks the binding hash covers the whole design; the
        // "only what the plan uses" subset applies to object contracts
        // (docs/05 §1.0).
        self.contract_hash()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::contract::IdentityKind;
    use crucible_core::contract::{
        Codelist, CodelistCode, EventDef, EventGroupDef, FormDef, ItemDef, ItemGroupDef, ItemType,
    };

    fn identity(api_version: Option<&str>) -> Identity {
        Identity {
            kind: IdentityKind::File,
            dsn: Some("packages/xp-301".to_string()),
            schema: None,
            api_version: api_version.map(str::to_string),
            remote_id: None,
            hosts: Vec::new(),
            extra: Default::default(),
        }
    }

    fn design() -> StudyDesign {
        StudyDesign {
            study: "XP-301".to_string(),
            casebook_version: "1".to_string(),
            cde_hash: Hash::of(b"cde"),
            sds_hash: None,
            event_groups: vec![EventGroupDef {
                name: "SCR".to_string(),
                label: "Screening".to_string(),
                repeating: false,
                max_repeats: None,
                order: 1,
                events: vec![EventDef {
                    name: "SCR".to_string(),
                    label: "Screening".to_string(),
                    order: 1,
                    forms: vec!["DM".to_string()],
                }],
            }],
            forms: vec![FormDef {
                name: "DM".to_string(),
                label: "Demographics".to_string(),
                repeating: false,
                max_repeats: None,
                item_groups: vec![ItemGroupDef {
                    name: "DM".to_string(),
                    label: "Demographics".to_string(),
                    repeating: false,
                    max_repeats: None,
                    order: 1,
                    items: vec![ItemDef {
                        name: "SEX".to_string(),
                        label: "Sex".to_string(),
                        item_type: ItemType::Codelist,
                        required: true,
                        length: None,
                        precision: None,
                        codelist: Some("SEX".to_string()),
                        unit_codelist: None,
                        unknown_parts: false,
                        order: 1,
                        derived_by: None,
                    }],
                }],
            }],
            codelists: vec![Codelist {
                name: "SEX".to_string(),
                codes: vec![CodelistCode {
                    code: "M".to_string(),
                    label: "Male".to_string(),
                    order: 1,
                }],
            }],
            unit_codelists: Vec::new(),
            rules: Vec::new(),
            capabilities: Capabilities::edc_common(),
        }
    }

    #[test]
    fn a_design_contract_is_well_formed_and_has_no_objects() {
        let contract = EdcContract::new(
            design(),
            identity(Some("26.1")),
            Some(identity(Some("26.1"))),
            SinkKind::SinkEdcMigratorPackage,
        )
        .unwrap();
        assert!(contract.is_well_formed());
        assert!(TargetContract::design(&contract).is_some());
        assert_eq!(contract.design().study, "XP-301");
        assert!(contract.objects().is_empty());
        assert!(contract.fields().is_empty());
        assert!(contract.relations().is_empty());
    }

    #[test]
    fn the_sink_decides_the_capabilities_of_the_design() {
        let contract =
            EdcContract::new(design(), identity(None), None, SinkKind::SinkEdcApi).unwrap();
        assert_eq!(contract.capabilities().max_batch_records, Some(100));
        assert_eq!(contract.design().capabilities.max_batch_records, Some(100));
        // The capabilities are not part of the canonical CDE.
        let text = String::from_utf8(contract.design().canonical_cde().unwrap()).unwrap();
        assert!(!text.contains("capabilities"));
    }

    #[test]
    fn a_sink_that_is_not_edc_is_refused() {
        let err = EdcContract::new(design(), identity(None), None, SinkKind::SinkFile).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn the_hash_is_per_identity_and_binds_the_api_version() {
        let contract = EdcContract::new(
            design(),
            identity(Some("26.1")),
            Some(identity(Some("26.2"))),
            SinkKind::SinkEdcMigratorPackage,
        )
        .unwrap();
        let prod = contract.contract_hash().unwrap();
        let test = contract
            .contract_hash_of(contract.identity_test().unwrap())
            .unwrap();
        assert_ne!(prod, test);
        // The trait method gives the production hash.
        let used = UsedContractParts::default();
        assert_eq!(
            TargetContract::contract_hash(&contract, &used).unwrap(),
            prod
        );
    }
}
