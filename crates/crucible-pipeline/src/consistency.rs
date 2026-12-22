//! The XPT ↔ ODM consistency check of the `generic_odm` profile (docs/04 §1.8,
//! docs/25 §4.1 BP-02).
//!
//! Every `ItemGroupData` of `odm.xml` carries the legacy record id of its XPT
//! row (`xcr:RecordID` = `RECORDID`). The profile checks that **every ODM
//! record has an XPT row**: an ODM record with no row means the XPT file lost
//! rows, and GATE 1 stops with `EXTRACT_MISMATCH` (BP-02: "the XPT/ODM
//! consistency check of the source profile finds 5 ODM records with no XPT
//! row"). The converse is **not** an error: an XPT row with no ODM record is
//! data that exists only in the export (BP-31, a destination collision decided
//! later), so it is counted and reported, never dropped.
//!
//! The declared row count of `package.json` is checked as well: a file that
//! does not hold the rows its own package declares has lost data, whatever the
//! ODM says, and that is a totality break (`defect_class = structural`,
//! docs/03 §4) → `EXTRACT_MISMATCH`. See IMPLEMENTATION_NOTES.md D-28.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::ReasonCode;

use crate::source::odm::{OdmCounts, OdmScan};

/// The record ids of the datasets that exist in the ODM, and what the XPT rows
/// matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSets {
    odm: BTreeMap<String, BTreeSet<Vec<u8>>>,
    item_groups_by_dataset: BTreeMap<String, u64>,
    record_id_namespace: String,
    xpt_rows: BTreeMap<String, u64>,
    xpt_without_odm: BTreeMap<String, u64>,
}

impl RecordSets {
    /// Takes the record sets out of an ODM scan.
    ///
    /// The scan's counts stay with the caller; everything else is kept here so
    /// that the check and the manifest describe the same pass.
    pub fn from_scan(scan: OdmScan) -> (RecordSets, OdmCounts) {
        let counts = scan.counts;
        (
            RecordSets {
                odm: scan.records,
                item_groups_by_dataset: scan.item_groups_by_dataset,
                record_id_namespace: scan.record_id_namespace,
                xpt_rows: BTreeMap::new(),
                xpt_without_odm: BTreeMap::new(),
            },
            counts,
        )
    }

    /// The datasets the ODM declares.
    pub fn datasets(&self) -> Vec<String> {
        self.odm.keys().cloned().collect()
    }

    /// Number of ODM records of a dataset.
    pub fn odm_records(&self, dataset: &str) -> u64 {
        self.odm
            .get(dataset)
            .map(|set| set.len() as u64)
            .unwrap_or(0)
    }

    /// Records one XPT row of a dataset that also exists in the ODM.
    ///
    /// `record_id` is the value of the row's `RECORDID` cell; `None` when the
    /// cell is null or does not decode. Returns `true` when the row matches an
    /// ODM record.
    pub fn observe_xpt_row(&mut self, dataset: &str, record_id: Option<&[u8]>) -> bool {
        *self.xpt_rows.entry(dataset.to_string()).or_insert(0) += 1;
        let matched = match (record_id, self.odm.get_mut(dataset)) {
            (Some(id), Some(set)) => set.remove(id),
            _ => false,
        };
        if !matched {
            *self.xpt_without_odm.entry(dataset.to_string()).or_insert(0) += 1;
        }
        matched
    }

    /// Closes the check: what is left in the ODM sets has no XPT row.
    pub fn finish(&mut self) -> RecordCheck {
        let mut per_dataset = BTreeMap::new();
        let mut odm_without_xpt = 0u64;
        let mut xpt_without_odm = 0u64;
        for (dataset, remaining) in &self.odm {
            let xpt_rows = self.xpt_rows.get(dataset).copied().unwrap_or(0);
            let unmatched_xpt = self.xpt_without_odm.get(dataset).copied().unwrap_or(0);
            let odm_records = self
                .item_groups_by_dataset
                .get(dataset)
                .copied()
                .unwrap_or(remaining.len() as u64);
            odm_without_xpt += remaining.len() as u64;
            xpt_without_odm += unmatched_xpt;
            per_dataset.insert(
                dataset.clone(),
                DatasetRecordCheck {
                    odm_records,
                    xpt_rows,
                    odm_without_xpt: remaining.len() as u64,
                    xpt_without_odm: unmatched_xpt,
                },
            );
        }
        RecordCheck {
            per_dataset,
            odm_records_without_xpt_row: odm_without_xpt,
            xpt_rows_without_odm_record: xpt_without_odm,
            record_id_namespace: self.record_id_namespace.clone(),
        }
    }
}

/// What the check found, per dataset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatasetRecordCheck {
    /// `ItemGroupData` elements of the dataset in `odm.xml`.
    pub odm_records: u64,
    /// XPT rows of the dataset.
    pub xpt_rows: u64,
    /// ODM records with no XPT row: a stop.
    pub odm_without_xpt: u64,
    /// XPT rows with no ODM record: reported, not a stop.
    pub xpt_without_odm: u64,
}

/// The result of the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordCheck {
    /// Per dataset.
    pub per_dataset: BTreeMap<String, DatasetRecordCheck>,
    /// Total ODM records with no XPT row.
    pub odm_records_without_xpt_row: u64,
    /// Total XPT rows with no ODM record.
    pub xpt_rows_without_odm_record: u64,
    /// The namespace of the record-id extension, as it appeared in the file.
    pub record_id_namespace: String,
}

impl RecordCheck {
    /// `true` when every ODM record has an XPT row.
    pub fn is_consistent(&self) -> bool {
        self.odm_records_without_xpt_row == 0
    }

    /// Refuses the source when an ODM record has no XPT row.
    pub fn ensure_consistent(&self) -> Result<()> {
        if self.is_consistent() {
            return Ok(());
        }
        let dataset = self
            .per_dataset
            .iter()
            .find(|(_, check)| check.odm_without_xpt > 0)
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| "unknown".to_string());
        Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address(format!(
                "source {dataset}: {} ODM records have no XPT row",
                self.odm_records_without_xpt_row
            )))
    }
}

/// Checks the row count a package declares against the rows of its file.
///
/// A file that does not hold the rows its own package declares has lost data:
/// `EXTRACT_MISMATCH`, `defect_class = structural` (IMPLEMENTATION_NOTES.md
/// D-28).
pub fn check_declared_rows(dataset: &str, declared: u64, observed: u64) -> Result<()> {
    if declared == observed {
        return Ok(());
    }
    Err(CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(ReasonCode::ExtractMismatch)
        .with_address(format!(
            "source {dataset}: the file holds {observed} rows and the package declares {declared}"
        )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::odm::{DatasetItems, ExtensionAttribute, OdmDeclaration};

    fn scan_with(records: &[(&str, &[&str])]) -> OdmScan {
        // Build a minimal ODM whose record ids are the given ones.
        let mut items = DatasetItems::default();
        let mut body = String::new();
        for (dataset, ids) in records {
            items.declare(dataset, [format!("ITEM_{dataset}")]);
            for id in *ids {
                body.push_str(&format!(
                    "<SubjectData SubjectKey=\"S1\"><StudyEventData StudyEventOID=\"E\" StudyEventRepeatKey=\"1\"><FormData FormOID=\"{dataset}\" FormRepeatKey=\"1\"><ItemGroupData ItemGroupOID=\"{dataset}\" ItemGroupRepeatKey=\"1\" xcr:RecordID=\"{id}\"><ItemData ItemOID=\"ITEM_{dataset}\" TransactionType=\"Insert\" Value=\"v\"/></ItemGroupData></FormData></StudyEventData></SubjectData>"
                ));
            }
        }
        let document = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ODM xmlns="http://www.cdisc.org/ns/odm/v1.3" xmlns:xcr="urn:crucible:testdata:legacy" ODMVersion="1.3.2" FileType="Transactional" FileOID="F"><ClinicalData StudyOID="S" MetaDataVersionOID="M">{body}</ClinicalData></ODM>"#
        );
        let declaration = OdmDeclaration {
            record_id: ExtensionAttribute {
                namespace: "urn:crucible:testdata:legacy".to_string(),
                local_name: "RecordID".to_string(),
            },
        };
        crate::source::odm::scan(document.as_bytes(), &declaration, &items).unwrap()
    }

    #[test]
    fn every_odm_record_with_an_xpt_row_is_consistent() {
        let scan = scan_with(&[("VS", &["VS-1", "VS-2"]), ("DM", &["DM-1"])]);
        let (mut sets, counts) = RecordSets::from_scan(scan);
        assert_eq!(counts.item_groups, 3);
        assert!(sets.observe_xpt_row("VS", Some(b"VS-1")));
        assert!(sets.observe_xpt_row("VS", Some(b"VS-2")));
        assert!(sets.observe_xpt_row("DM", Some(b"DM-1")));
        let check = sets.finish();
        assert!(check.is_consistent());
        assert_eq!(check.odm_records_without_xpt_row, 0);
        assert_eq!(check.xpt_rows_without_odm_record, 0);
        assert_eq!(check.per_dataset["VS"].odm_records, 2);
        assert_eq!(check.per_dataset["VS"].xpt_rows, 2);
        assert!(check.ensure_consistent().is_ok());
    }

    #[test]
    fn an_odm_record_without_an_xpt_row_stops_the_gate() {
        // BP-02: five ODM records with no XPT row.
        let scan = scan_with(&[("AE", &["AE-1", "AE-2", "AE-3", "AE-4", "AE-5", "AE-6"])]);
        let (mut sets, _) = RecordSets::from_scan(scan);
        assert!(sets.observe_xpt_row("AE", Some(b"AE-1")));
        let check = sets.finish();
        assert!(!check.is_consistent());
        assert_eq!(check.odm_records_without_xpt_row, 5);
        let err = check.ensure_consistent().unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractMismatch));
        assert_eq!(err.exit_code as u8, 2);
        assert!(err.address.unwrap().contains("5 ODM records"));
    }

    #[test]
    fn an_xpt_row_without_an_odm_record_is_reported_and_is_not_a_stop() {
        // BP-31: two rows that exist only in the export.
        let scan = scan_with(&[("VS", &["VS-1"])]);
        let (mut sets, _) = RecordSets::from_scan(scan);
        assert!(sets.observe_xpt_row("VS", Some(b"VS-1")));
        assert!(!sets.observe_xpt_row("VS", Some(b"VS-9")));
        assert!(!sets.observe_xpt_row("VS", None));
        let check = sets.finish();
        assert!(check.is_consistent());
        assert_eq!(check.xpt_rows_without_odm_record, 2);
        assert_eq!(check.per_dataset["VS"].xpt_without_odm, 2);
    }

    #[test]
    fn a_row_of_a_dataset_that_is_not_in_the_odm_is_ignored() {
        let scan = scan_with(&[("VS", &["VS-1"])]);
        let (mut sets, _) = RecordSets::from_scan(scan);
        // LB has no ODM records: the extract does not call observe for it, and
        // a call anyway is counted as unmatched without touching the sets.
        assert!(!sets.observe_xpt_row("LB", Some(b"LB-1")));
        let check = sets.finish();
        assert_eq!(check.odm_records_without_xpt_row, 1);
        assert_eq!(check.per_dataset.len(), 1);
    }

    #[test]
    fn the_declared_row_count_is_checked() {
        assert!(check_declared_rows("AE", 152, 152).is_ok());
        let err = check_declared_rows("AE", 152, 147).unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractMismatch));
        assert!(err.address.unwrap().contains("147"));
    }
}
