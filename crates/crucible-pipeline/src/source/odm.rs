//! CDISC ODM 1.3.2 `ClinicalData`, streamed once (docs/04 §1.8-§1.9, H-224).
//!
//! The ODM file of a legacy package is read **once**, in a single streaming
//! pass, and never held in memory as a tree: at 10⁹ cells it is gigabytes.
//!
//! What this pass produces in Phase 2 is what GATE 1 needs and nothing more:
//!
//! * the **counts** of the side streams of docs/04 §1.9 (subjects, events,
//!   forms, item groups, item data by transaction, audit records, signatures,
//!   annotations, and the `ItemData` with no `AuditRecord`): the MVP carries
//!   counts only;
//! * the **record set** of every dataset that also exists in the ODM, keyed by
//!   the legacy record id, for the XPT ↔ ODM consistency check of
//!   [`crate::consistency`];
//! * the declared facts of the file (`ODMVersion`, `FileType`, `FileOID`,
//!   `StudyOID`, the extension namespace).
//!
//! **The ODM is not the data supplier here.** When the profile declares that a
//! dataset is supplied by its XPT file, the rows come from the XPT and the ODM
//! is read only for the two things above (docs/04 §1.8: "the profile declares
//! which file supplies the source dataset; the other is not read as data").
//! The path where the ODM *is* the supplier — one source dataset per item
//! group definition, with `__phys` as the element path — is not implemented in
//! Phase 2; see IMPLEMENTATION_NOTES.md Q-37.
//!
//! Vendor extensions are configuration, never code: the attribute that carries
//! the legacy record id is declared by the profile
//! ([`OdmDeclaration::record_id`]), with its namespace.
//!
//! Only UTF-8 ODM files are read (the XML declaration must say so or say
//! nothing); IMPLEMENTATION_NOTES.md G-07.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

/// The namespace of CDISC ODM 1.3.x.
pub const ODM_NAMESPACE: &str = "http://www.cdisc.org/ns/odm/v1.3";
/// The only ODM version this engine reads.
pub const ODM_VERSION: &str = "1.3.2";

/// A vendor extension attribute, identified by its namespace and local name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionAttribute {
    /// Namespace URI of the attribute.
    pub namespace: String,
    /// Local name of the attribute.
    pub local_name: String,
}

/// What the profile declares about the ODM file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdmDeclaration {
    /// The attribute of `ItemGroupData` that carries the legacy record id
    /// (`xcr:RecordID` in the test sets, docs/25 §6.2).
    pub record_id: ExtensionAttribute,
}

/// What the profile declares about the datasets that also exist in the ODM.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatasetItems {
    /// Dataset name → the `ItemOID`s its columns declare (`package.json`).
    pub items: BTreeMap<String, BTreeSet<String>>,
}

impl DatasetItems {
    /// Declares one dataset with the item OIDs of its columns.
    pub fn declare(&mut self, dataset: &str, item_oids: impl IntoIterator<Item = String>) {
        self.items
            .insert(dataset.to_string(), item_oids.into_iter().collect());
    }

    /// `true` when the dataset is declared.
    pub fn declares(&self, dataset: &str) -> bool {
        self.items.contains_key(dataset)
    }
}

/// The counts of one streaming pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OdmCounts {
    /// `ODM/@ODMVersion`.
    pub odm_version: String,
    /// `ODM/@FileType`.
    pub file_type: String,
    /// `ODM/@FileOID`.
    pub file_oid: String,
    /// `ClinicalData/@StudyOID`.
    pub study_oid: String,
    /// `ClinicalData/@MetaDataVersionOID`.
    pub metadata_version_oid: String,
    /// `AdminData/User`.
    pub users: u64,
    /// `AdminData/Location`.
    pub locations: u64,
    /// `AdminData/SignatureDef`.
    pub signature_defs: u64,
    /// `SubjectData`.
    pub subjects: u64,
    /// `StudyEventData`.
    pub study_events: u64,
    /// `FormData`.
    pub forms: u64,
    /// `ItemGroupData`.
    pub item_groups: u64,
    /// `ItemData`.
    pub item_data: u64,
    /// `ItemData` with `IsNull="Yes"`.
    pub item_data_null: u64,
    /// `AuditRecord`.
    pub audit_records: u64,
    /// `Signature`, by the level it signs (`SubjectData`, `FormData`, …).
    pub signatures_by_level: BTreeMap<String, u64>,
    /// `Annotation`.
    pub annotations: u64,
    /// `ItemData` with no `AuditRecord` (an audit-archive gap, docs/23 §6.1).
    pub item_data_without_audit_record: u64,
    /// `ItemData` by `TransactionType` (`Insert`, `Update`, `Remove`).
    pub by_transaction: BTreeMap<String, u64>,
    /// Elements in a namespace that is not the ODM one.
    pub extension_elements: u64,
    /// Attributes in a namespace that is not the ODM one and is not the
    /// declared record-id extension.
    pub other_extension_attributes: u64,
}

impl OdmCounts {
    /// Total number of signatures, whatever the level.
    pub fn signatures(&self) -> u64 {
        self.signatures_by_level.values().sum()
    }
}

/// The result of one streaming pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdmScan {
    /// The counts of the pass.
    pub counts: OdmCounts,
    /// The `SubjectKey` of every subject that carries a `Signature`
    /// (docs/04 §1.9: the signature is carried as the `ESIG` attribute).
    pub signed_subjects: BTreeSet<String>,
    /// Dataset → the legacy record ids of its `ItemGroupData` elements.
    pub records: BTreeMap<String, BTreeSet<Vec<u8>>>,
    /// Dataset → its number of `ItemGroupData` elements.
    pub item_groups_by_dataset: BTreeMap<String, u64>,
    /// The namespace of the declared record-id extension, as it appeared.
    pub record_id_namespace: String,
}

impl OdmScan {
    /// Number of `ItemGroupData` elements of a dataset.
    pub fn item_groups(&self, dataset: &str) -> u64 {
        self.item_groups_by_dataset
            .get(dataset)
            .copied()
            .unwrap_or(0)
    }

    /// The record ids of a dataset.
    pub fn record_ids(&self, dataset: &str) -> Option<&BTreeSet<Vec<u8>>> {
        self.records.get(dataset)
    }
}

fn malformed(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(crucible_core::taxonomy::ReasonCode::ExtractAborted)
        .with_address(format!("odm: {what}"))
}

/// Splits `prefix:local` into its two parts.
fn split_qname(raw: &[u8]) -> (&[u8], &[u8]) {
    match raw.iter().position(|byte| *byte == b':') {
        Some(index) => (&raw[..index], &raw[index + 1..]),
        None => (&[], raw),
    }
}

fn local_name(raw: &[u8]) -> &[u8] {
    split_qname(raw).1
}

/// The state of the pass.
struct Scanner<'a> {
    declaration: &'a OdmDeclaration,
    datasets: &'a DatasetItems,
    counts: OdmCounts,
    records: BTreeMap<String, BTreeSet<Vec<u8>>>,
    item_groups_by_dataset: BTreeMap<String, u64>,
    namespaces: BTreeMap<String, String>,
    default_namespace: String,
    record_id_namespace: String,
    /// The structural element the current `ItemData`/`Signature` is inside:
    /// `(local name, is an extension element)`.
    stack: Vec<(String, bool)>,
    /// Item OIDs of the `ItemGroupData` being read.
    current_items: BTreeSet<String>,
    current_item_group_oid: Option<String>,
    current_record_id: Option<Vec<u8>>,
    current_item_has_audit: bool,
    /// The `SubjectKey` of the `SubjectData` being read.
    current_subject: Option<String>,
    /// Every subject that carries a `Signature`.
    signed_subjects: BTreeSet<String>,
    root_seen: bool,
}

impl Scanner<'_> {
    fn level(&self) -> String {
        self.stack
            .iter()
            .rev()
            .filter(|(name, extension)| {
                !extension
                    && matches!(
                        name.as_str(),
                        "SubjectData" | "StudyEventData" | "FormData" | "ItemGroupData"
                    )
            })
            .map(|(name, _)| name.clone())
            .next()
            .unwrap_or_else(|| "unknown".to_string())
    }

    fn open(&mut self, element: &BytesStart<'_>) -> Result<()> {
        let raw = element.name();
        let raw = raw.as_ref();
        let (prefix, local) = split_qname(raw);
        let local_text = String::from_utf8_lossy(local).into_owned();
        if !self.root_seen {
            self.root_seen = true;
            if local != b"ODM" {
                return Err(malformed("the root element is not ODM"));
            }
            self.read_root(element)?;
            if self.default_namespace != ODM_NAMESPACE {
                return Err(malformed("the default namespace is not CDISC ODM 1.3"));
            }
            self.stack.push(("ODM".to_string(), false));
            return Ok(());
        }
        let namespace = if prefix.is_empty() {
            self.default_namespace.clone()
        } else {
            let prefix_text = String::from_utf8_lossy(prefix).into_owned();
            match self.namespaces.get(&prefix_text) {
                Some(uri) => uri.clone(),
                None => {
                    return Err(malformed(
                        "an element uses a prefix that the document does not declare",
                    ))
                }
            }
        };
        if namespace != ODM_NAMESPACE {
            self.counts.extension_elements += 1;
            self.stack.push((local_text, true));
            return Ok(());
        }
        self.stack.push((local_text.clone(), false));
        match local_text.as_str() {
            "ClinicalData" => {
                self.counts.study_oid = attribute(element, b"StudyOID")?.unwrap_or_default();
                self.counts.metadata_version_oid =
                    attribute(element, b"MetaDataVersionOID")?.unwrap_or_default();
            }
            "User" => self.counts.users += 1,
            "Location" => self.counts.locations += 1,
            "SignatureDef" => self.counts.signature_defs += 1,
            "SubjectData" => {
                self.counts.subjects += 1;
                self.current_subject = attribute(element, b"SubjectKey")?;
            }
            "StudyEventData" => self.counts.study_events += 1,
            "FormData" => self.counts.forms += 1,
            "Signature" => {
                let level = self.level();
                *self.counts.signatures_by_level.entry(level).or_insert(0) += 1;
                if let Some(subject) = &self.current_subject {
                    self.signed_subjects.insert(subject.clone());
                }
            }
            "Annotation" => self.counts.annotations += 1,
            "ItemGroupData" => {
                self.counts.item_groups += 1;
                self.current_items.clear();
                self.current_item_group_oid = attribute(element, b"ItemGroupOID")?;
                self.current_record_id = self.read_record_id(element)?;
            }
            "ItemData" => {
                if !self
                    .stack
                    .iter()
                    .any(|(name, extension)| !extension && name == "ItemGroupData")
                {
                    return Err(malformed("an ItemData outside an ItemGroupData"));
                }
                self.counts.item_data += 1;
                self.current_item_has_audit = false;
                let item_oid = attribute(element, b"ItemOID")?
                    .ok_or_else(|| malformed("an ItemData without an ItemOID"))?;
                self.current_items.insert(item_oid);
                // ODM 1.3.2 requires `TransactionType` in a transactional
                // file only; a snapshot states the current values and may
                // leave it out (an InForm-like export does).
                let transaction = attribute(element, b"TransactionType")?.unwrap_or_default();
                if transaction.is_empty() {
                    if self.counts.file_type != "Snapshot" {
                        return Err(malformed("an ItemData without a TransactionType"));
                    }
                } else {
                    *self.counts.by_transaction.entry(transaction).or_insert(0) += 1;
                }
                if attribute(element, b"IsNull")?.as_deref() == Some("Yes") {
                    self.counts.item_data_null += 1;
                }
            }
            "AuditRecord" => {
                self.counts.audit_records += 1;
                self.current_item_has_audit = true;
            }
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self, raw_name: &[u8]) -> Result<()> {
        let local = String::from_utf8_lossy(local_name(raw_name)).into_owned();
        let Some((opened, extension)) = self.stack.pop() else {
            return Err(malformed("a closing tag without an element it opened"));
        };
        if opened != local {
            return Err(malformed(
                "a closing tag does not match the element it opened",
            ));
        }
        if extension {
            return Ok(());
        }
        match local.as_str() {
            "ItemData" => {
                if !self.current_item_has_audit {
                    self.counts.item_data_without_audit_record += 1;
                }
            }
            "ItemGroupData" => {
                let dataset = self.dataset_of()?;
                *self
                    .item_groups_by_dataset
                    .entry(dataset.clone())
                    .or_insert(0) += 1;
                if let Some(record_id) = self.current_record_id.take() {
                    self.records.entry(dataset).or_default().insert(record_id);
                }
                self.current_items.clear();
                self.current_item_group_oid = None;
            }
            _ => {}
        }
        Ok(())
    }

    /// The dataset an `ItemGroupData` belongs to.
    ///
    /// The rule uses what the profile declares, never a naming convention: the
    /// item OIDs of the group must belong to exactly one declared dataset. An
    /// item group with no item at all falls back to the declared name of the
    /// `ItemGroupOID` (IMPLEMENTATION_NOTES.md D-29).
    fn dataset_of(&self) -> Result<String> {
        if self.current_items.is_empty() {
            // An item group with no item: the declared name of its
            // `ItemGroupOID` is the only thing that can attribute it.
            if let Some(oid) = &self.current_item_group_oid {
                if self.datasets.declares(oid) {
                    return Ok(oid.clone());
                }
            }
            return Err(malformed(
                "an ItemGroupData with no ItemData cannot be attributed to a dataset",
            ));
        }
        let mut candidates: Vec<&String> = Vec::new();
        for (dataset, items) in &self.datasets.items {
            if items.iter().any(|item| self.current_items.contains(item)) {
                candidates.push(dataset);
            }
        }
        match candidates.len() {
            1 => Ok(candidates[0].clone()),
            0 => Err(malformed(
                "an ItemGroupData whose items belong to no declared dataset",
            )),
            _ => Err(malformed(
                "an ItemGroupData whose items belong to several declared datasets",
            )),
        }
    }

    fn read_root(&mut self, element: &BytesStart<'_>) -> Result<()> {
        self.counts.odm_version = attribute(element, b"ODMVersion")?.unwrap_or_default();
        if self.counts.odm_version != ODM_VERSION {
            return Err(malformed("the ODM version is not 1.3.2"));
        }
        self.counts.file_type = attribute(element, b"FileType")?.unwrap_or_default();
        if !matches!(self.counts.file_type.as_str(), "Transactional" | "Snapshot") {
            return Err(malformed(
                "the FileType is neither Transactional nor Snapshot",
            ));
        }
        self.counts.file_oid = attribute(element, b"FileOID")?.unwrap_or_default();
        for attr in element.attributes() {
            let attr = attr.map_err(|_| malformed("an attribute is not well formed"))?;
            let key = attr.key.as_ref();
            if key == b"xmlns" {
                self.default_namespace = attr
                    .unescape_value()
                    .map_err(|_| malformed("the default namespace is not well formed"))?
                    .into_owned();
            } else if let Some(prefix) = key.strip_prefix(b"xmlns:") {
                let prefix = String::from_utf8_lossy(prefix).into_owned();
                let uri = attr
                    .unescape_value()
                    .map_err(|_| malformed("a namespace declaration is not well formed"))?
                    .into_owned();
                self.namespaces.insert(prefix, uri);
            }
        }
        Ok(())
    }

    fn read_record_id(&mut self, element: &BytesStart<'_>) -> Result<Option<Vec<u8>>> {
        for attr in element.attributes() {
            let attr = attr.map_err(|_| malformed("an attribute is not well formed"))?;
            let key = attr.key.as_ref();
            let (prefix, local) = split_qname(key);
            if prefix.is_empty() {
                continue;
            }
            let prefix_text = String::from_utf8_lossy(prefix).into_owned();
            let Some(uri) = self.namespaces.get(&prefix_text) else {
                return Err(malformed(
                    "an attribute uses a prefix that the document does not declare",
                ));
            };
            let local_text = String::from_utf8_lossy(local).into_owned();
            if *uri == self.declaration.record_id.namespace
                && local_text == self.declaration.record_id.local_name
            {
                self.record_id_namespace = uri.clone();
                let value = attr
                    .unescape_value()
                    .map_err(|_| malformed("the record id is not well formed"))?
                    .into_owned();
                return Ok(Some(value.into_bytes()));
            }
            self.counts.other_extension_attributes += 1;
        }
        Ok(None)
    }
}

fn attribute(element: &BytesStart<'_>, name: &[u8]) -> Result<Option<String>> {
    for attr in element.attributes() {
        let attr = attr.map_err(|_| malformed("an attribute is not well formed"))?;
        if attr.key.as_ref() == name {
            let value = attr
                .unescape_value()
                .map_err(|_| malformed("an attribute value is not well formed"))?
                .into_owned();
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// Streams the ODM file once and returns what GATE 1 needs.
pub fn scan<R: BufRead>(
    reader: R,
    declaration: &OdmDeclaration,
    datasets: &DatasetItems,
) -> Result<OdmScan> {
    let mut xml = Reader::from_reader(reader);
    xml.config_mut().check_end_names = true;
    xml.config_mut().allow_unmatched_ends = false;
    xml.config_mut().trim_text_start = false;
    xml.config_mut().trim_text_end = false;
    xml.config_mut().expand_empty_elements = false;

    let mut scanner = Scanner {
        declaration,
        datasets,
        counts: OdmCounts::default(),
        records: BTreeMap::new(),
        item_groups_by_dataset: BTreeMap::new(),
        namespaces: BTreeMap::new(),
        default_namespace: String::new(),
        record_id_namespace: String::new(),
        stack: Vec::new(),
        current_items: BTreeSet::new(),
        current_item_group_oid: None,
        current_record_id: None,
        current_item_has_audit: false,
        current_subject: None,
        signed_subjects: BTreeSet::new(),
        root_seen: false,
    };

    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match xml.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => scanner.open(&element)?,
            Ok(Event::Empty(element)) => {
                scanner.open(&element)?;
                let name = element.name();
                let name = name.as_ref().to_vec();
                scanner.close(&name)?;
            }
            Ok(Event::End(element)) => {
                let name = element.name();
                let name = name.as_ref().to_vec();
                scanner.close(&name)?;
            }
            Ok(Event::Decl(decl)) => {
                if let Some(encoding) = decl.encoding() {
                    let encoding = encoding
                        .map_err(|_| malformed("the XML declaration is not well formed"))?;
                    if !encoding.eq_ignore_ascii_case(b"UTF-8") {
                        return Err(malformed(
                            "the XML declaration is not UTF-8: only UTF-8 ODM files are read",
                        ));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(malformed("the XML is not well formed")),
        }
    }
    if !scanner.root_seen {
        return Err(malformed("the file has no ODM element"));
    }
    if !scanner.stack.is_empty() {
        return Err(malformed("the file ends inside an element"));
    }
    Ok(OdmScan {
        counts: scanner.counts,
        signed_subjects: scanner.signed_subjects,
        records: scanner.records,
        item_groups_by_dataset: scanner.item_groups_by_dataset,
        record_id_namespace: scanner.record_id_namespace,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration() -> OdmDeclaration {
        OdmDeclaration {
            record_id: ExtensionAttribute {
                namespace: "urn:crucible:testdata:legacy".to_string(),
                local_name: "RecordID".to_string(),
            },
        }
    }

    fn datasets() -> DatasetItems {
        let mut items = DatasetItems::default();
        items.declare("VS", ["SYSBP".to_string(), "WEIGHT".to_string()]);
        items.declare("DM", ["BRTHDAT".to_string()]);
        items
    }

    const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ODM xmlns="http://www.cdisc.org/ns/odm/v1.3" xmlns:xcr="urn:crucible:testdata:legacy"
     ODMVersion="1.3.2" FileType="Transactional" Granularity="All"
     FileOID="ODM.T.1" CreationDateTime="2026-01-01T00:00:00Z" SourceSystem="T">
  <AdminData>
    <User OID="USR.1"><LoginName>a</LoginName></User>
    <Location OID="LOC.1" Name="Site 1" LocationType="Site"/>
    <SignatureDef OID="SD.PI" Methodology="Electronic"><Meaning>m</Meaning></SignatureDef>
  </AdminData>
  <ClinicalData StudyOID="XP-301" MetaDataVersionOID="MDV.1">
"#;

    const TAIL: &str = r#"  </ClinicalData>
</ODM>
"#;

    fn document(body: &str) -> String {
        format!("{HEAD}{body}{TAIL}")
    }

    fn scan_text(text: &str) -> Result<OdmScan> {
        scan(text.as_bytes(), &declaration(), &datasets())
    }

    #[test]
    fn a_document_is_counted_and_its_records_collected() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <SiteRef LocationOID="LOC.1"/>
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="DM" FormRepeatKey="1">
          <Signature>
            <UserRef UserOID="USR.1"/>
            <DateTimeStamp>2025-01-01T00:00:00Z</DateTimeStamp>
          </Signature>
          <ItemGroupData ItemGroupOID="DM" ItemGroupRepeatKey="1" xcr:RecordID="DM-1">
            <ItemData ItemOID="BRTHDAT" TransactionType="Insert" Value="03 OCT 2024">
              <AuditRecord><UserRef UserOID="USR.1"/><SourceID>DM-1</SourceID></AuditRecord>
            </ItemData>
          </ItemGroupData>
        </FormData>
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="VS" ItemGroupRepeatKey="1" xcr:RecordID="VS-1">
            <ItemData ItemOID="SYSBP" TransactionType="Insert" Value="120">
              <AuditRecord><UserRef UserOID="USR.1"/><SourceID>VS-1</SourceID></AuditRecord>
            </ItemData>
            <ItemData ItemOID="WEIGHT" TransactionType="Update" Value="70">
              <AuditRecord><UserRef UserOID="USR.1"/><SourceID>VS-1</SourceID></AuditRecord>
            </ItemData>
            <ItemData ItemOID="SYSBP" TransactionType="Update" Value="125"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let scan = scan_text(&document(body)).unwrap();
        assert_eq!(scan.counts.odm_version, "1.3.2");
        assert_eq!(scan.counts.file_type, "Transactional");
        assert_eq!(scan.counts.file_oid, "ODM.T.1");
        assert_eq!(scan.counts.study_oid, "XP-301");
        assert_eq!(scan.counts.metadata_version_oid, "MDV.1");
        assert_eq!(scan.counts.users, 1);
        assert_eq!(scan.counts.locations, 1);
        assert_eq!(scan.counts.signature_defs, 1);
        assert_eq!(scan.counts.subjects, 1);
        assert_eq!(scan.counts.study_events, 1);
        assert_eq!(scan.counts.forms, 2);
        assert_eq!(scan.counts.item_groups, 2);
        assert_eq!(scan.counts.item_data, 4);
        assert_eq!(scan.counts.audit_records, 3);
        assert_eq!(scan.counts.signatures(), 1);
        assert_eq!(scan.counts.signatures_by_level.get("FormData"), Some(&1));
        assert_eq!(scan.counts.item_data_without_audit_record, 1);
        assert_eq!(scan.counts.by_transaction.get("Insert"), Some(&2));
        assert_eq!(scan.counts.by_transaction.get("Update"), Some(&2));
        assert_eq!(scan.counts.annotations, 0);
        assert_eq!(scan.record_id_namespace, "urn:crucible:testdata:legacy");
        assert_eq!(scan.item_groups("DM"), 1);
        assert_eq!(scan.item_groups("VS"), 1);
        assert_eq!(scan.item_groups("LB"), 0);
        let records = scan.record_ids("VS").unwrap();
        assert_eq!(records.len(), 1);
        assert!(records.contains(b"VS-1".as_slice()));
    }

    #[test]
    fn an_item_group_of_no_declared_dataset_is_refused() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="AE" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="AE" ItemGroupRepeatKey="1" xcr:RecordID="AE-1">
            <ItemData ItemOID="AETERM" TransactionType="Insert" Value="x"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let err = scan_text(&document(body)).unwrap_err();
        assert!(err.address.unwrap().contains("no declared dataset"));
    }

    #[test]
    fn an_item_group_of_two_declared_datasets_is_refused() {
        let mut items = datasets();
        items.declare("OTHER", ["SYSBP".to_string()]);
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="VS" ItemGroupRepeatKey="1" xcr:RecordID="VS-1">
            <ItemData ItemOID="SYSBP" TransactionType="Insert" Value="120"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let err = scan(document(body).as_bytes(), &declaration(), &items).unwrap_err();
        assert!(err.address.unwrap().contains("several declared datasets"));
    }

    #[test]
    fn a_wrong_version_or_namespace_is_refused() {
        let text = document("").replace("1.3.2", "1.3.1");
        assert!(scan_text(&text).is_err());
        let text = document("").replace("http://www.cdisc.org/ns/odm/v1.3", "urn:other");
        let err = scan_text(&text).unwrap_err();
        assert!(err.address.unwrap().contains("namespace"));
    }

    #[test]
    fn a_non_utf8_declaration_is_refused() {
        let text = document("").replace("UTF-8", "ISO-8859-1");
        let err = scan_text(&text).unwrap_err();
        assert!(err.address.unwrap().contains("UTF-8"));
    }

    #[test]
    fn an_unterminated_document_is_refused() {
        let text = document("").replace("  </ClinicalData>\n</ODM>\n", "");
        let err = scan_text(&text).unwrap_err();
        assert_eq!(
            err.reason_code,
            Some(crucible_core::taxonomy::ReasonCode::ExtractAborted)
        );
    }

    #[test]
    fn an_item_data_outside_an_item_group_is_refused() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemData ItemOID="SYSBP" TransactionType="Insert" Value="120"/>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let err = scan_text(&document(body)).unwrap_err();
        assert!(err.address.unwrap().contains("outside an ItemGroupData"));
    }

    #[test]
    fn an_item_data_without_a_transaction_type_is_refused() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="VS" ItemGroupRepeatKey="1" xcr:RecordID="VS-1">
            <ItemData ItemOID="SYSBP" Value="120"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let err = scan_text(&document(body)).unwrap_err();
        assert!(err.address.unwrap().contains("TransactionType"));
        // A snapshot states current values: the attribute may be absent.
        let snapshot =
            document(body).replace(r#"FileType="Transactional""#, r#"FileType="Snapshot""#);
        let scan = scan_text(&snapshot).unwrap();
        assert_eq!(scan.counts.file_type, "Snapshot");
        assert_eq!(scan.counts.item_data, 1);
        assert!(scan.counts.by_transaction.is_empty());
    }

    #[test]
    fn an_escaped_record_id_is_unescaped() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="VS" ItemGroupRepeatKey="1" xcr:RecordID="VS&amp;1">
            <ItemData ItemOID="SYSBP" TransactionType="Insert" Value="120"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let scan = scan_text(&document(body)).unwrap();
        let records = scan.record_ids("VS").unwrap();
        assert!(records.contains(b"VS&1".as_slice()));
    }

    #[test]
    fn extension_elements_are_counted_and_ignored() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="VS" ItemGroupRepeatKey="1" xcr:RecordID="VS-1">
            <xcr:Query OID="Q1"/>
            <ItemData ItemOID="SYSBP" TransactionType="Insert" Value="120"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let scan = scan_text(&document(body)).unwrap();
        assert_eq!(scan.counts.extension_elements, 1);
        assert_eq!(scan.counts.item_data, 1);
        assert_eq!(scan.item_groups("VS"), 1);
    }

    #[test]
    fn a_null_item_is_counted_and_stays_a_null() {
        let body = r#"    <SubjectData SubjectKey="S1">
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="VS" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="VS" ItemGroupRepeatKey="1" xcr:RecordID="VS-1">
            <ItemData ItemOID="SYSBP" TransactionType="Insert" IsNull="Yes"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
"#;
        let scan = scan_text(&document(body)).unwrap();
        assert_eq!(scan.counts.item_data_null, 1);
    }
}
