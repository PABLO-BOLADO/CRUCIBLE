//! The declared sinks and their capabilities (docs/05 §4, §1.6.6).
//!
//! Phase 1 **declares** the sinks: their name, whether they write through the
//! broker or write a package, their version, the phase that implements them
//! and the capabilities the plan compiler checks against. No sink writes
//! anything here: `sink_edc_migrator_package` is implemented in Phase 5,
//! `sink_edc_api` and `sink_vault_objects` in Phase 9, and
//! `sink_edc_internal` is an interface the vendor may plug in, for which
//! CRUCIBLE ships no implementation (docs/05 §4, H-223).
//!
//! **The plan reuses the name `SinkKind` for two enums.** `docs/05` §2 has
//! `SinkKind = Direct | Package` (the mode, [`crucible_core::sink::SinkKind`]);
//! the sink list of `docs/05` §4 is the seven names of
//! [`crucible_core::taxonomy::SinkKind`]. Both exist, with the names the plan
//! gives them; `mode` maps one to the other.

use crucible_core::contract::{Capabilities, TransactionalScope};
use crucible_core::sink::SinkKind as SinkMode;
use crucible_core::taxonomy::SinkKind;

/// What a sink declares about itself before it is implemented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkDeclaration {
    /// The sink.
    pub kind: SinkKind,
    /// Direct (through the egress-broker) or package (never connects).
    pub mode: SinkMode,
    /// Version of the sink's contract: `v1`, `v2` or `—` for an interface.
    pub version: &'static str,
    /// Does CRUCIBLE ship an implementation of it?
    pub implemented: bool,
    /// The phase that implements it; `0` for an interface that never ships one.
    pub phase: u8,
    /// Capabilities of the target as a whole (docs/05 §1.4, §1.6.6).
    pub capabilities: Capabilities,
}

const fn object_capabilities() -> Capabilities {
    Capabilities {
        // A picklist of a Vault object can be extended by the destination
        // owner under change control; CRUCIBLE never does it itself
        // (docs/05 §1.2, §6 L3).
        mutable_value_sets: true,
        // `object_audit_trail` is readable (docs/09 §7).
        exposes_change_log: true,
        transactional_scope: TransactionalScope::PerBlock,
        aggregate_readback: true,
        readable_sample: true,
        lookup_by_field: true,
        // Confirmed: there is no recycle bin (docs/09 §7.1, H-218).
        deletes_recoverable: false,
        // 500 records per request, 50 MB (H-213).
        max_batch_records: Some(500),
        max_filter_values: None,
    }
}

const fn file_capabilities() -> Capabilities {
    Capabilities {
        mutable_value_sets: false,
        exposes_change_log: false,
        transactional_scope: TransactionalScope::PerBlock,
        aggregate_readback: false,
        readable_sample: true,
        lookup_by_field: true,
        deletes_recoverable: false,
        max_batch_records: None,
        max_filter_values: None,
    }
}

const fn sql_capabilities() -> Capabilities {
    Capabilities {
        mutable_value_sets: false,
        exposes_change_log: false,
        transactional_scope: TransactionalScope::PerBlock,
        aggregate_readback: true,
        readable_sample: true,
        lookup_by_field: true,
        deletes_recoverable: false,
        max_batch_records: None,
        max_filter_values: None,
    }
}

/// The capabilities of an EDC sink (docs/05 §1.6.6).
///
/// `None` when the sink is not an EDC sink.
pub fn edc_capabilities(kind: SinkKind) -> Option<Capabilities> {
    let mut common = Capabilities::edc_common();
    match kind {
        SinkKind::SinkEdcApi => {
            // Public limits: 100 subjects or events per call; 25 forms x 100
            // items per set-data call (docs/23 §5.2).
            common.max_batch_records = Some(100);
            Some(common)
        }
        SinkKind::SinkEdcMigratorPackage => {
            // Not applicable: package files < 4 GB, per-study load and volume
            // limits (docs/23 §5.1, §10).
            Some(common)
        }
        SinkKind::SinkEdcInternal => {
            // Interface only: the capabilities of the vendor's loader are
            // unknown; the common EDC ones are the floor.
            Some(common)
        }
        _ => None,
    }
}

/// Every sink of docs/05 §4, declared.
pub const DECLARED_SINKS: [SinkDeclaration; 7] = [
    SinkDeclaration {
        kind: SinkKind::SinkEdcMigratorPackage,
        mode: SinkMode::Package,
        version: "v1",
        implemented: false,
        phase: 5,
        capabilities: Capabilities::edc_common(),
    },
    SinkDeclaration {
        kind: SinkKind::SinkEdcApi,
        mode: SinkMode::Direct,
        version: "v1",
        implemented: false,
        phase: 9,
        capabilities: edc_capabilities_const(SinkKind::SinkEdcApi),
    },
    SinkDeclaration {
        kind: SinkKind::SinkEdcInternal,
        mode: SinkMode::Direct,
        version: "—",
        implemented: false,
        phase: 0,
        capabilities: Capabilities::edc_common(),
    },
    SinkDeclaration {
        kind: SinkKind::SinkVaultObjects,
        mode: SinkMode::Direct,
        version: "v2",
        implemented: false,
        phase: 9,
        capabilities: object_capabilities(),
    },
    SinkDeclaration {
        kind: SinkKind::SinkFile,
        mode: SinkMode::Direct,
        version: "v1",
        implemented: false,
        phase: 7,
        capabilities: file_capabilities(),
    },
    SinkDeclaration {
        kind: SinkKind::SinkSql,
        mode: SinkMode::Direct,
        version: "v1",
        implemented: false,
        phase: 7,
        capabilities: sql_capabilities(),
    },
    SinkDeclaration {
        kind: SinkKind::SinkGeneric,
        mode: SinkMode::Direct,
        version: "v1",
        implemented: false,
        phase: 7,
        capabilities: file_capabilities(),
    },
];

const fn edc_capabilities_const(kind: SinkKind) -> Capabilities {
    let mut common = Capabilities::edc_common();
    if matches!(kind, SinkKind::SinkEdcApi) {
        common.max_batch_records = Some(100);
    }
    common
}

/// The declaration of a sink.
pub fn declaration(kind: SinkKind) -> &'static SinkDeclaration {
    DECLARED_SINKS
        .iter()
        .find(|d| d.kind == kind)
        .expect("every sink of the taxonomy is declared")
}
/// The mode of a sink: through the broker, or a package (docs/05 §2).
pub fn mode_of(kind: SinkKind) -> SinkMode {
    declaration(kind).mode
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sink_of_the_taxonomy_is_declared_once() {
        assert_eq!(DECLARED_SINKS.len(), SinkKind::ALL.len());
        for kind in SinkKind::ALL {
            let matches = DECLARED_SINKS.iter().filter(|d| d.kind == *kind).count();
            assert_eq!(matches, 1, "{kind}");
            assert_eq!(declaration(*kind).kind, *kind);
        }
    }

    #[test]
    fn the_package_sink_never_connects() {
        assert_eq!(mode_of(SinkKind::SinkEdcMigratorPackage), SinkMode::Package);
        for kind in SinkKind::ALL {
            if *kind != SinkKind::SinkEdcMigratorPackage {
                assert_eq!(mode_of(*kind), SinkMode::Direct, "{kind}");
            }
        }
    }

    #[test]
    fn the_edc_capabilities_are_the_table_of_docs05() {
        let api = edc_capabilities(SinkKind::SinkEdcApi).unwrap();
        assert!(!api.mutable_value_sets);
        assert!(api.exposes_change_log);
        assert!(!api.aggregate_readback);
        assert!(api.readable_sample);
        assert!(api.lookup_by_field);
        assert!(!api.deletes_recoverable);
        assert_eq!(api.max_batch_records, Some(100));

        let package = edc_capabilities(SinkKind::SinkEdcMigratorPackage).unwrap();
        assert_eq!(package.max_batch_records, None);
        assert_eq!(package, Capabilities::edc_common());

        assert!(edc_capabilities(SinkKind::SinkFile).is_none());
        assert!(edc_capabilities(SinkKind::SinkVaultObjects).is_none());
    }

    #[test]
    fn the_internal_sink_is_an_interface_no_implementation_ships() {
        let d = declaration(SinkKind::SinkEdcInternal);
        assert!(!d.implemented);
        assert_eq!(d.phase, 0);
        assert_eq!(d.version, "—");
    }

    #[test]
    fn the_vault_objects_sink_declares_the_confirmed_limits() {
        let d = declaration(SinkKind::SinkVaultObjects);
        assert_eq!(d.version, "v2");
        assert_eq!(d.capabilities.max_batch_records, Some(500));
        assert!(!d.capabilities.deletes_recoverable);
        assert!(d.capabilities.mutable_value_sets);
    }

    #[test]
    fn no_sink_is_implemented_in_phase_1() {
        // Phase 1 declares them; every implementation arrives with its phase.
        for d in DECLARED_SINKS.iter() {
            assert!(!d.implemented, "{}", d.kind);
            assert!(d.phase >= 5 || d.phase == 0, "{}", d.kind);
        }
    }
}
