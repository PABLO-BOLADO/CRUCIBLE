//! The migration provenance fields of a package (docs/23 §6.4, H-263).
//!
//! The five fields — Source System, Source ID, Source User, Source Type and
//! Source System Created Date — are a function of the **source package
//! alone**: `source_system` of its `package.json`, the legacy record id of each
//! record (`xcr:RecordID` / `RECORDID`) or its accession number (`ACCSNUM`),
//! the earliest and the latest `AuditRecord` of the record, and the type the
//! project declares. Nothing outside the package is read, so any engine and any
//! oracle compute the same five values.
//!
//! Time stamps are compared as **instants**, never as text: a legacy export may
//! carry the offset of each site, so `2025-01-11T00:30:00+02:00` is earlier than
//! `2025-01-10T23:00:00-05:00` although its text sorts after it.

use std::collections::BTreeMap;

/// The provenance of one legacy record, from its `AuditRecord`s (docs/23 §6.4).
///
/// `created` is the `DateTimeStamp` of the **earliest** audit record of the
/// record, verbatim (its offset kept); `user` is the `LoginName` of the user of
/// the **latest** one. Both are `None` for a record whose items carry no audit
/// record at all — external data such as the central lab (H-263).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordProvenance {
    /// `DateTimeStamp` of the earliest `AuditRecord`, text unchanged.
    pub created: Option<String>,
    /// `LoginName` of the user of the latest `AuditRecord`.
    pub user: Option<String>,
}

/// The five provenance fields of one row, in the order of the package columns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields {
    /// Source System: the declared system of the source package.
    pub source_system: String,
    /// Source ID: the legacy record id, else the accession number, else empty.
    pub source_id: String,
    /// Source User: the user of the latest `AuditRecord` of the record.
    pub source_user: String,
    /// Source Type: declared per project.
    pub source_type: String,
    /// Source System Created Date: the stamp of the earliest `AuditRecord`.
    pub source_created: String,
}

/// The provenance of the records of one source package (docs/23 §6.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provenance {
    /// Source System, verbatim from the package.
    pub source_system: String,
    /// Source Type, declared by the project.
    pub source_type: String,
    /// Record id → the stamp of its earliest audit record and the user of its
    /// latest one. A record with no audit record is absent.
    pub audits: BTreeMap<String, RecordProvenance>,
}

impl Provenance {
    /// Builds the provenance of a package.
    pub fn new(
        source_system: impl Into<String>,
        source_type: impl Into<String>,
        audits: BTreeMap<String, RecordProvenance>,
    ) -> Provenance {
        Provenance {
            source_system: source_system.into(),
            source_type: source_type.into(),
            audits,
        }
    }

    /// The fields of one record: its legacy record id, or the accession number
    /// of a transfer that carries none, or neither (docs/23 §6.4).
    pub fn row(&self, record_id: Option<&str>, accession: Option<&str>) -> Fields {
        let record_id = record_id.filter(|value| !value.is_empty());
        let audit = record_id.and_then(|id| self.audits.get(id));
        Fields {
            source_system: self.source_system.clone(),
            source_id: record_id
                .or_else(|| accession.filter(|value| !value.is_empty()))
                .unwrap_or_default()
                .to_string(),
            source_user: audit
                .and_then(|audit| audit.user.clone())
                .unwrap_or_default(),
            source_type: self.source_type.clone(),
            source_created: audit
                .and_then(|audit| audit.created.clone())
                .unwrap_or_default(),
        }
    }

    /// The fields of the **earliest created** record of a set, the smallest
    /// record id winning a tie; when no record of the set carries an audit
    /// record, those of the smallest record id.
    pub fn earliest<'a>(&self, records: impl IntoIterator<Item = &'a str>) -> Fields {
        let mut smallest: Option<&str> = None;
        let mut earliest: Option<(&str, i64)> = None;
        for record in records {
            if record.is_empty() {
                continue;
            }
            if smallest.is_none_or(|current| record < current) {
                smallest = Some(record);
            }
            let Some(audit) = self.audits.get(record) else {
                continue;
            };
            let Some(instant) = audit
                .created
                .as_deref()
                .and_then(crate::gate4::provenance::instant)
            else {
                continue;
            };
            let better = match earliest {
                None => true,
                Some((current, current_instant)) => (instant, record) < (current_instant, current),
            };
            if better {
                earliest = Some((record, instant));
            }
        }
        match earliest {
            Some((record, _)) => self.row(Some(record), None),
            None => match smallest {
                Some(record) => self.row(Some(record), None),
                None => self.row(None, None),
            },
        }
    }

    /// The fields of an item group no source record created — an event that did
    /// not occur, `LOGS`: the system and the type only (docs/23 §6.4).
    pub fn derived(&self) -> Fields {
        Fields {
            source_system: self.source_system.clone(),
            source_type: self.source_type.clone(),
            ..Fields::default()
        }
    }
}

/// Parses a `DateTimeStamp` to an instant, in seconds (docs/23 §6.4).
///
/// The text is `YYYY-MM-DDThh:mm:ss[.fff][Z|±hh:mm|±hhmm]`; a stamp without an
/// offset is UTC. `None` when the text is not a time stamp.
pub fn instant(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> {
        let slice = text.get(from..to)?;
        if !slice.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        slice.parse().ok()
    };
    let year = number(0, 4)?;
    let month = number(5, 7)? as u32;
    let day = number(8, 10)? as u32;
    let hour = number(11, 13)?;
    let minute = number(14, 16)?;
    let second = number(17, 19)?;
    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        rest = &fraction[digits..];
    }
    let offset_minutes = if rest.is_empty() || rest == "Z" {
        0
    } else {
        let sign = match rest.as_bytes().first()? {
            b'+' => 1i64,
            b'-' => -1i64,
            _ => return None,
        };
        let body = &rest[1..];
        let (hours, minutes) = match body.split_once(':') {
            Some((hours, minutes)) => (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?),
            None if body.len() == 4 => (
                body.get(0..2)?.parse::<i64>().ok()?,
                body.get(2..4)?.parse::<i64>().ok()?,
            ),
            None => return None,
        };
        sign * (hours * 60 + minutes)
    };
    let days = crucible_core::timefmt::days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - offset_minutes * 60)
}

/// Reads the provenance of a source package (docs/23 §6.4).
///
/// `source_system` is the declared value of `package.json`, verbatim; the audit
/// index is built from `odm.xml`, streamed once. `fallback` is the system the
/// project declares, used when the source does not declare one (a source that
/// is not a package).
pub fn of_source_package(
    directory: &std::path::Path,
    source_type: &str,
    fallback: &str,
) -> Result<Provenance, crucible_core::error::CrucibleError> {
    let declaration = directory.join("package.json");
    let source_system = std::fs::read_to_string(&declaration)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("source_system")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_string());
    let odm = directory.join("odm.xml");
    let audits = if odm.exists() {
        crate::gate4::provenance::audit_index_of(&odm)?
    } else {
        BTreeMap::new()
    };
    Ok(Provenance::new(source_system, source_type, audits))
}

/// Builds the audit index of an ODM document: record id → the stamp of its
/// earliest `AuditRecord` and the user of its latest one (docs/23 §6.4).
///
/// The document is streamed once; nothing of it is kept but the index.
pub fn audit_index_of(
    path: &std::path::Path,
) -> Result<BTreeMap<String, RecordProvenance>, crucible_core::error::CrucibleError> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    let file = std::fs::File::open(path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("gate4: odm.xml cannot be read")
    })?;
    let mut reader = quick_xml::Reader::from_reader(std::io::BufReader::new(file));
    reader.config_mut().trim_text(false);

    /// One `AuditRecord`, as the pass reads it.
    struct Audit {
        stamp: String,
        instant: Option<i64>,
        user_oid: Option<String>,
    }

    let mut logins: BTreeMap<String, String> = BTreeMap::new();
    let mut index: BTreeMap<String, RecordProvenance> = BTreeMap::new();
    let mut record_id: Option<String> = None;
    let mut audits: Vec<Audit> = Vec::new();
    let mut item_depth = 0usize;
    let mut user_oid: Option<String> = None;
    let mut login = String::new();
    let mut in_login = false;
    let mut stamp: Option<String> = None;
    let mut capture: Option<u8> = None; // 1 = LoginName, 2 = DateTimeStamp
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer) {
            Ok(quick_xml::events::Event::Start(element)) => {
                let name = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
                match name.as_str() {
                    "User" => user_oid = attribute(&element, b"OID")?,
                    "ItemGroupData" => {
                        record_id = attribute(&element, b"RecordID")?;
                        audits.clear();
                    }
                    "ItemData" => item_depth += 1,
                    "AuditRecord" => {
                        if item_depth > 0 {
                            // The stamp of the audit record is its own: the one
                            // of a `Signature` is never inherited.
                            stamp = None;
                            audits.push(Audit {
                                stamp: String::new(),
                                instant: None,
                                user_oid: None,
                            });
                        }
                    }
                    "UserRef" => {
                        if let Some(audit) = audits.last_mut() {
                            if audit.user_oid.is_none() {
                                audit.user_oid = attribute(&element, b"UserOID")?;
                            }
                        }
                    }
                    "LoginName" => {
                        login.clear();
                        in_login = true;
                        capture = Some(1);
                    }
                    "DateTimeStamp" => {
                        stamp = Some(String::new());
                        capture = Some(2);
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Empty(element)) => {
                // A `UserRef` and a `DateTimeStamp` may be written empty.
                if element.local_name().as_ref() == b"UserRef" {
                    if let Some(audit) = audits.last_mut() {
                        if audit.user_oid.is_none() {
                            audit.user_oid = attribute(&element, b"UserOID")?;
                        }
                    }
                }
            }
            Ok(quick_xml::events::Event::Text(text)) => match capture {
                Some(1) if in_login => {
                    login.push_str(&String::from_utf8_lossy(text.as_ref()));
                }
                Some(2) => {
                    if let Some(current) = stamp.as_mut() {
                        current.push_str(&String::from_utf8_lossy(text.as_ref()));
                    }
                }
                _ => {}
            },
            Ok(quick_xml::events::Event::End(element)) => {
                let name = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
                match name.as_str() {
                    "User" => {
                        if let (Some(oid), false) = (user_oid.take(), login.is_empty()) {
                            logins.insert(oid, std::mem::take(&mut login));
                        }
                    }
                    "ItemData" => item_depth = item_depth.saturating_sub(1),
                    "AuditRecord" => {
                        if let Some(audit) = audits.last_mut() {
                            if let Some(text) = stamp.take() {
                                if !text.is_empty() && audit.stamp.is_empty() {
                                    audit.instant = instant(&text);
                                    audit.stamp = text;
                                }
                            }
                        }
                        capture = None;
                    }
                    "LoginName" => {
                        in_login = false;
                        capture = None;
                    }
                    "DateTimeStamp" => capture = None,
                    "ItemGroupData" => {
                        if let Some(id) = record_id.take() {
                            if !audits.is_empty() {
                                let earliest = audits
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, audit)| audit.instant.is_some())
                                    .min_by_key(|(position, audit)| {
                                        (audit.instant.unwrap_or(i64::MAX), *position)
                                    })
                                    .map(|(_, audit)| audit);
                                let latest = audits
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, audit)| audit.instant.is_some())
                                    .max_by_key(|(position, audit)| {
                                        (audit.instant.unwrap_or(i64::MIN), *position)
                                    })
                                    .map(|(_, audit)| audit);
                                if let (Some(earliest), Some(latest)) = (earliest, latest) {
                                    index.insert(
                                        id,
                                        RecordProvenance {
                                            created: Some(earliest.stamp.clone()),
                                            user: latest
                                                .user_oid
                                                .as_ref()
                                                .and_then(|oid| logins.get(oid))
                                                .cloned(),
                                        },
                                    );
                                }
                            }
                        }
                        audits.clear();
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(CrucibleError::new(ErrorCode::SchemaViolation)
                    .with_address("gate4: odm.xml is not well-formed"))
            }
        }
    }
    Ok(index)
}

/// The value of an attribute, by its local name.
fn attribute(
    element: &quick_xml::events::BytesStart<'_>,
    name: &[u8],
) -> Result<Option<String>, crucible_core::error::CrucibleError> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address("gate4: the attributes of odm.xml cannot be read")
        })?;
        if attribute.key.local_name().as_ref() == name {
            let value = String::from_utf8_lossy(&attribute.value).into_owned();
            return Ok(Some(value));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(created: &str, user: &str) -> RecordProvenance {
        RecordProvenance {
            created: Some(created.to_string()),
            user: Some(user.to_string()),
        }
    }

    fn provenance() -> Provenance {
        let mut audits = BTreeMap::new();
        audits.insert(
            "R-1".to_string(),
            record("2025-01-10T23:00:00-05:00", "alice"),
        );
        audits.insert(
            "R-2".to_string(),
            record("2025-01-11T00:30:00+02:00", "bob"),
        );
        audits.insert("R-3".to_string(), record("2024-12-31T00:00:00Z", "carol"));
        Provenance::new("LEGACY-EDC", "migration", audits)
    }

    #[test]
    fn a_row_takes_its_record_and_the_fields_of_its_audit_records() {
        let fields = provenance().row(Some("R-1"), None);
        assert_eq!(fields.source_system, "LEGACY-EDC");
        assert_eq!(fields.source_id, "R-1");
        assert_eq!(fields.source_user, "alice");
        assert_eq!(fields.source_type, "migration");
        assert_eq!(fields.source_created, "2025-01-10T23:00:00-05:00");
    }

    #[test]
    fn a_row_without_a_record_id_takes_its_accession_number() {
        let fields = provenance().row(None, Some("ACC-9"));
        assert_eq!(fields.source_id, "ACC-9");
        assert_eq!(fields.source_user, "");
        assert_eq!(fields.source_created, "");
        assert_eq!(fields.source_type, "migration");
    }

    #[test]
    fn a_row_with_neither_carries_no_source_id() {
        let fields = provenance().row(None, None);
        assert_eq!(fields.source_id, "");
        let empty = provenance().row(Some(""), Some(""));
        assert_eq!(empty.source_id, "");
    }

    #[test]
    fn a_record_without_audit_records_has_no_user_and_no_created_date() {
        let fields = provenance().row(Some("R-9"), Some("ACC-1"));
        assert_eq!(fields.source_id, "R-9");
        assert_eq!(fields.source_user, "");
        assert_eq!(fields.source_created, "");
    }

    #[test]
    fn the_earliest_record_is_decided_by_instant_not_by_text() {
        // `R-2` sorts after `R-1` as text, and it is earlier as an instant.
        let fields = provenance().earliest(["R-1", "R-2"]);
        assert_eq!(fields.source_id, "R-2");
        assert_eq!(fields.source_created, "2025-01-11T00:30:00+02:00");
        assert_eq!(fields.source_user, "bob");
    }

    #[test]
    fn a_tie_on_the_instant_is_broken_by_the_smallest_record_id() {
        let mut audits = BTreeMap::new();
        audits.insert("R-b".to_string(), record("2025-01-01T00:00:00Z", "alice"));
        audits.insert("R-a".to_string(), record("2025-01-01T00:00:00Z", "bob"));
        let fields = Provenance::new("S", "migration", audits).earliest(["R-b", "R-a"]);
        assert_eq!(fields.source_id, "R-a");
        assert_eq!(fields.source_user, "bob");
    }

    #[test]
    fn a_set_without_audit_records_takes_the_smallest_record_id() {
        let fields = provenance().earliest(["R-9", "R-8"]);
        assert_eq!(fields.source_id, "R-8");
        assert_eq!(fields.source_created, "");
    }

    #[test]
    fn a_derived_row_carries_the_system_and_the_type_only() {
        let fields = provenance().derived();
        assert_eq!(fields.source_system, "LEGACY-EDC");
        assert_eq!(fields.source_type, "migration");
        assert_eq!(fields.source_id, "");
        assert_eq!(fields.source_user, "");
        assert_eq!(fields.source_created, "");
    }

    #[test]
    fn instants_of_different_offsets_are_compared_as_instants() {
        let east = instant("2025-01-11T00:30:00+02:00").expect("east");
        let west = instant("2025-01-10T23:00:00-05:00").expect("west");
        assert!(east < west);
        assert_eq!(instant("2025-01-11T04:00:00Z"), Some(west));
        assert_eq!(instant("not a stamp"), None);
    }

    /// One ODM document with every case the index must decide: instants that
    /// disagree with their texts, a tie broken by document order, an audit
    /// record with no stamp after a signature whose stamp must not be read as
    /// one, and a record with no audit record at all.
    const ODM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ODM xmlns="http://www.cdisc.org/ns/odm/v1.3" xmlns:xcr="http://www.cdisc.org/ns/xcr/v1.0">
  <AdminData>
    <User OID="U-1"><LoginName>dmw</LoginName></User>
    <User OID="U-2"><LoginName>cra</LoginName></User>
  </AdminData>
  <ClinicalData StudyOID="S" MetaDataVersionOID="1">
    <SubjectData SubjectKey="01-001">
      <StudyEventData StudyEventOID="SCR">
        <FormData FormOID="DM">
          <ItemGroupData ItemGroupOID="DM" xcr:RecordID="REC-1">
            <ItemData ItemOID="DM.SEX" TransactionType="Insert">
              <AuditRecord>
                <UserRef UserOID="U-1"/>
                <DateTimeStamp>2025-01-10T23:00:00-05:00</DateTimeStamp>
              </AuditRecord>
              <AuditRecord>
                <UserRef UserOID="U-2"/>
                <DateTimeStamp>2025-01-11T00:30:00+02:00</DateTimeStamp>
              </AuditRecord>
            </ItemData>
          </ItemGroupData>
          <ItemGroupData ItemGroupOID="DM" xcr:RecordID="REC-2">
            <ItemData ItemOID="DM.SEX" TransactionType="Insert">
              <Signature>
                <DateTimeStamp>2030-01-01T00:00:00Z</DateTimeStamp>
              </Signature>
              <AuditRecord>
                <UserRef UserOID="U-1"/>
              </AuditRecord>
            </ItemData>
          </ItemGroupData>
          <ItemGroupData ItemGroupOID="DM" xcr:RecordID="REC-3">
            <ItemData ItemOID="DM.SEX" TransactionType="Insert">
              <AuditRecord>
                <UserRef UserOID="U-1"/>
                <DateTimeStamp>2025-02-01T00:00:00Z</DateTimeStamp>
              </AuditRecord>
              <AuditRecord>
                <UserRef UserOID="U-2"/>
                <DateTimeStamp>2025-02-01T00:00:00Z</DateTimeStamp>
              </AuditRecord>
            </ItemData>
          </ItemGroupData>
          <ItemGroupData ItemGroupOID="DM" xcr:RecordID="REC-4">
            <ItemData ItemOID="DM.SEX" TransactionType="Insert"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
  </ClinicalData>
</ODM>
"#;

    #[test]
    fn the_audit_index_of_an_odm_dates_and_names_each_record() {
        let dir = std::env::temp_dir().join("crucible-gate4-provenance");
        std::fs::create_dir_all(&dir).expect("the directory");
        let path = dir.join("odm.xml");
        std::fs::write(&path, ODM).expect("the document");
        let index = audit_index_of(&path).expect("the index");

        // REC-1: the earliest instant is the `+02:00` one although its text
        // sorts **after** the `-05:00` one; the latest names the user.
        let record = index.get("REC-1").expect("REC-1");
        assert_eq!(record.created.as_deref(), Some("2025-01-11T00:30:00+02:00"));
        assert_eq!(record.user.as_deref(), Some("dmw"));

        // REC-3: the same instant twice — the last in document order names the
        // user, the stamp is the shared one.
        let record = index.get("REC-3").expect("REC-3");
        assert_eq!(record.created.as_deref(), Some("2025-02-01T00:00:00Z"));
        assert_eq!(record.user.as_deref(), Some("cra"));

        // REC-2: the stamp of a `Signature` is not the stamp of an audit
        // record, so the record has an audit record with no instant and no
        // provenance; REC-4 has no audit record at all.
        assert!(!index.contains_key("REC-2"));
        assert!(!index.contains_key("REC-4"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
