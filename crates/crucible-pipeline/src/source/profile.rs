//! Source profiles: which adapter reads which file (docs/01 §3.3,
//! docs/03 §14.2, docs/04 §1.8).
//!
//! A profile bundles the adapter, the default rulepack and the mapping
//! template; here it is the adapter side. `generic_odm` reads a legacy-EDC
//! package: the XPT v5 files supply the source datasets, `odm.xml` is
//! streamed once for the side streams and the record sets, and
//! `queries.csv` / `attributes.csv` are side streams whose **counts** the MVP
//! carries (docs/04 §1.9).
//!
//! "Vendor layouts are configuration, never code": the mapping from XPT names
//! to ODM items, the side-stream dialect and the record-id extension all come
//! from the package declaration and the profile, never from a hard-coded
//! vendor layout.
//!
//! What the profile refuses, because a declaration is never guessed:
//!
//! * an encoding or a time zone that is `"auto"` (D12), or an encoding outside
//!   the closed set of `core::encoding`;
//! * a package whose declared encoding differs from the declaration's;
//! * a declared connector that is not the one the adapter uses;
//! * a dataset whose XPT variables are not the declared columns, in the same
//!   order — the column ordinal is the identity of a column (docs/02 §B.1);
//! * a file whose member name is not the dataset name.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use crucible_core::config::SourceDecl;
use crucible_core::csv::{parse_records, CsvDialect};
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{Hash, PlainHasher};
use crucible_core::source::{RowStream, SourceAdapter, SourceObject};
use crucible_core::taxonomy::{ReasonCode, SourceProfile};

use super::odm::{scan, DatasetItems, ExtensionAttribute, OdmDeclaration, OdmScan};
use super::sas::XptFile;
use crate::package::{PackageDeclaration, PACKAGE_PROFILE};

/// The namespace of the record-id extension of the `generic_odm` package
/// format (docs/25 §6.2).
pub const RECORD_ID_NAMESPACE: &str = "urn:crucible:testdata:legacy";
/// The local name of that attribute.
pub const RECORD_ID_LOCAL_NAME: &str = "RecordID";
/// The connector that reads the datasets of a `generic_odm` package.
pub const PACKAGE_CONNECTOR: &str = "xpt-v5";

/// The header of `queries.csv` (docs/25 §6.2), in order.
pub const QUERIES_HEADER: [&str; 17] = [
    "QUERYID",
    "SITEID",
    "SUBJID",
    "EVENTOID",
    "EVENTSEQ",
    "FORMOID",
    "FORMSEQ",
    "IGOID",
    "IGSEQ",
    "ITEMOID",
    "LEVEL",
    "MSGSEQ",
    "STATUS",
    "MSGTEXT",
    "USER",
    "DATETIME_LOCAL",
    "TZ",
];

/// The header of `attributes.csv` (docs/25 §6.2), in order.
pub const ATTRIBUTES_HEADER: [&str; 15] = [
    "SITEID",
    "SUBJID",
    "EVENTOID",
    "EVENTSEQ",
    "FORMOID",
    "FORMSEQ",
    "IGOID",
    "IGSEQ",
    "ITEMOID",
    "LEVEL",
    "ATTRIBUTE",
    "VALUE",
    "REASON",
    "USER",
    "DATETIME_LOCAL",
];

fn refused(path: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("source {path}: {what}"))
}

/// A `generic_odm` package opened as a source.
#[derive(Debug)]
pub struct GenericOdmSource {
    directory: PathBuf,
    package: PackageDeclaration,
    encoding: Encoding,
    datasets: BTreeMap<String, XptFile>,
}

impl GenericOdmSource {
    /// Opens a package directory with the declared source.
    pub fn open(directory: &Path, declaration: &SourceDecl) -> Result<GenericOdmSource> {
        declaration.validate().map_err(|err| {
            let address = address_of(&err);
            err.with_address(format!("source declaration: {address}"))
        })?;
        let encoding = Encoding::parse(&declaration.encoding)?;
        let package = PackageDeclaration::read(directory)?;
        let package_encoding = Encoding::parse(&package.encoding).map_err(|_| {
            refused(
                "package.json",
                "the encoding the package declares is not one this engine reads",
            )
        })?;
        if package_encoding != encoding {
            return Err(refused(
                "package.json",
                "the package declares an encoding that differs from the source declaration",
            ));
        }
        if let Some(connector) = &declaration.connector {
            if connector != PACKAGE_CONNECTOR {
                return Err(
                    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                    "source.connector: the package is read by {PACKAGE_CONNECTOR}, not {connector}"
                )),
                );
            }
        }
        for name in package.files() {
            if !stays_inside(&name) {
                return Err(refused(
                    &name,
                    "the package names a file outside its own directory",
                ));
            }
        }
        let mut datasets = BTreeMap::new();
        for dataset in &package.datasets {
            let path = directory.join(&dataset.file);
            let xpt = XptFile::open(&path, encoding)?;
            if xpt.dataset().name != dataset.name {
                return Err(refused(
                    &dataset.file,
                    "the member name of the file is not the dataset name",
                ));
            }
            let variables: Vec<&str> = xpt
                .dataset()
                .variables
                .iter()
                .map(|variable| variable.name.as_str())
                .collect();
            let declared: Vec<&str> = dataset
                .columns
                .iter()
                .map(|column| column.xpt.as_str())
                .collect();
            if variables != declared {
                return Err(refused(
                    &dataset.file,
                    "the variables of the file are not the declared columns in the declared order",
                ));
            }
            datasets.insert(dataset.name.clone(), xpt);
        }
        Ok(GenericOdmSource {
            directory: directory.to_path_buf(),
            package,
            encoding,
            datasets,
        })
    }

    /// The declaration of the package.
    pub fn package(&self) -> &PackageDeclaration {
        &self.package
    }

    /// The declared encoding.
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// The XPT file of a dataset.
    pub fn xpt(&self, dataset: &str) -> Option<&XptFile> {
        self.datasets.get(dataset)
    }

    /// The ODM declaration of the profile: where the legacy record id lives.
    pub fn odm_declaration(&self) -> OdmDeclaration {
        OdmDeclaration {
            record_id: ExtensionAttribute {
                namespace: RECORD_ID_NAMESPACE.to_string(),
                local_name: RECORD_ID_LOCAL_NAME.to_string(),
            },
        }
    }

    /// The datasets that also exist in the ODM, with their item OIDs.
    pub fn odm_datasets(&self) -> DatasetItems {
        self.package.odm_datasets()
    }

    /// Streams `odm.xml` once and returns what GATE 1 needs.
    pub fn scan_odm(&self) -> Result<OdmScan> {
        let path = self.directory.join(&self.package.odm);
        let file = File::open(&path)
            .map_err(|_| refused(&self.package.odm, "the file cannot be opened"))?;
        scan(
            BufReader::new(file),
            &self.odm_declaration(),
            &self.odm_datasets(),
        )
    }

    /// The rows of the two side streams, decoded in file order (docs/04 §1.9):
    /// the extract carries them, so the gates never read A again.
    pub fn side_stream_rows(&self) -> Result<SideStreamRows> {
        Ok(SideStreamRows {
            queries: self.decode_rows(&self.package.queries, &QUERIES_HEADER)?,
            attributes: self.decode_rows(&self.package.attributes, &ATTRIBUTES_HEADER)?,
        })
    }

    fn decode_rows(&self, name: &str, header: &[&str]) -> Result<Vec<Vec<String>>> {
        let rows = self.read_side_stream(name, header)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut record = Vec::with_capacity(row.len());
            for cell in row {
                record.push(
                    self.encoding
                        .decode(cell)
                        .map_err(|_| refused(name, "a cell does not decode"))?,
                );
            }
            out.push(record);
        }
        Ok(out)
    }

    /// Reads the two side streams and counts them (docs/04 §1.9).
    pub fn side_streams(&self) -> Result<SideStreams> {
        let queries = self.count_queries()?;
        let attributes = self.count_attributes()?;
        Ok(SideStreams {
            queries,
            attributes,
        })
    }

    fn read_side_stream(&self, name: &str, header: &[&str]) -> Result<Vec<Vec<Vec<u8>>>> {
        let path = self.directory.join(name);
        let bytes = std::fs::read(&path).map_err(|_| refused(name, "the file cannot be read"))?;
        let records = parse_records(&bytes, &CsvDialect::package_side_stream())
            .map_err(|_| refused(name, "the file is not CSV with the profile's dialect"))?;
        let mut records = records;
        let first = records
            .first()
            .ok_or_else(|| refused(name, "the file has no header"))?;
        let names: Vec<String> = first
            .fields
            .iter()
            .map(|field| {
                self.encoding
                    .decode(field)
                    .map_err(|_| refused(name, "a column name does not decode"))
            })
            .collect::<Result<Vec<String>>>()?;
        if names != header {
            return Err(refused(
                name,
                "the header is not the one the package format declares",
            ));
        }
        records.remove(0);
        let rows: Vec<Vec<Vec<u8>>> = records.into_iter().map(|record| record.fields).collect();
        for (index, row) in rows.iter().enumerate() {
            if row.len() != header.len() {
                return Err(refused(
                    name,
                    &format!(
                        "the record {} has {} fields and the header has {}",
                        index + 2,
                        row.len(),
                        header.len()
                    ),
                ));
            }
        }
        Ok(rows)
    }

    fn count_queries(&self) -> Result<QueryCounts> {
        let rows = self.read_side_stream(&self.package.queries, &QUERIES_HEADER)?;
        let mut counts = QueryCounts::default();
        let mut threads = std::collections::BTreeSet::new();
        for row in &rows {
            counts.messages += 1;
            threads.insert(self.text(row, 0, &self.package.queries)?);
            let level = self.text(row, 10, &self.package.queries)?;
            let status = self.text(row, 12, &self.package.queries)?;
            *counts.by_level.entry(level).or_insert(0) += 1;
            *counts.by_status.entry(status).or_insert(0) += 1;
        }
        counts.threads = threads.len() as u64;
        Ok(counts)
    }

    fn count_attributes(&self) -> Result<AttributeCounts> {
        let rows = self.read_side_stream(&self.package.attributes, &ATTRIBUTES_HEADER)?;
        let mut counts = AttributeCounts::default();
        for row in &rows {
            counts.rows += 1;
            let attribute = self.text(row, 10, &self.package.attributes)?;
            *counts.by_attribute.entry(attribute).or_insert(0) += 1;
        }
        Ok(counts)
    }

    fn text(&self, row: &[Vec<u8>], column: usize, file: &str) -> Result<String> {
        let bytes = row
            .get(column)
            .ok_or_else(|| refused(file, "a record is shorter than the header"))?;
        self.encoding.decode(bytes).map_err(|_| {
            refused(
                file,
                "a key column does not decode with the declared encoding",
            )
        })
    }

    /// Hashes every file of the package (docs/04 §1.8: "every package file is
    /// hashed into the extract manifest").
    pub fn package_files(&self) -> Result<Vec<PackageFile>> {
        let mut files = Vec::new();
        for name in self.package.files() {
            let path = self.directory.join(&name);
            let mut file = File::open(&path)
                .map_err(|_| refused(&name, "the file cannot be opened for hashing"))?;
            let mut hasher = PlainHasher::new();
            let mut buffer = vec![0u8; 1 << 20];
            let mut bytes = 0u64;
            loop {
                let read = file
                    .read(&mut buffer)
                    .map_err(|_| refused(&name, "the file cannot be read for hashing"))?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                bytes += read as u64;
            }
            files.push(PackageFile {
                name,
                bytes,
                digest: hasher.finish(),
            });
        }
        Ok(files)
    }
}

fn address_of(err: &CrucibleError) -> String {
    err.address
        .clone()
        .unwrap_or_else(|| "declaration".to_string())
}

impl SourceAdapter for GenericOdmSource {
    fn profile(&self) -> SourceProfile {
        SourceProfile::GenericOdm
    }

    fn objects(&self) -> Result<Vec<SourceObject>> {
        let mut objects = Vec::with_capacity(self.package.datasets.len());
        for dataset in &self.package.datasets {
            let xpt = self
                .datasets
                .get(&dataset.name)
                .ok_or_else(|| refused(&dataset.file, "the dataset was not opened"))?;
            objects.push(SourceObject {
                name: dataset.name.clone(),
                columns: xpt.dataset().columns(),
                declared_rows: Some(dataset.rows),
            });
        }
        Ok(objects)
    }

    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>> {
        let xpt = self.datasets.get(object).ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound).with_address(format!("source object {object}"))
        })?;
        Ok(Box::new(xpt.rows()?))
    }
}

/// The counts of `queries.csv`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryCounts {
    /// Rows: one per message.
    pub messages: u64,
    /// Distinct `QUERYID`: one per thread.
    pub threads: u64,
    /// Rows by `STATUS`.
    pub by_status: BTreeMap<String, u64>,
    /// Rows by `LEVEL`.
    pub by_level: BTreeMap<String, u64>,
}

/// The counts of `attributes.csv`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributeCounts {
    /// Rows.
    pub rows: u64,
    /// Rows by `ATTRIBUTE`.
    pub by_attribute: BTreeMap<String, u64>,
}

/// The counts of both side streams.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideStreams {
    /// `queries.csv`.
    pub queries: QueryCounts,
    /// `attributes.csv`.
    pub attributes: AttributeCounts,
}

/// The rows of both side streams, decoded, in file order and without the
/// header (docs/04 §1.9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideStreamRows {
    /// `queries.csv`: one record per message.
    pub queries: Vec<Vec<String>>,
    /// `attributes.csv`: one record per attribute.
    pub attributes: Vec<Vec<String>>,
}

/// One file of the package, with its size and its digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    /// The name, relative to the package directory.
    pub name: String,
    /// Its length in bytes.
    pub bytes: u64,
    /// Plain BLAKE3 of its bytes (docs/20 §10.3: file-level digests are not
    /// keyed; IMPLEMENTATION_NOTES.md D-32).
    pub digest: Hash,
}

/// `true` when the profile reads a `generic_odm` package.
pub fn is_package_profile(profile: SourceProfile) -> bool {
    profile.as_str() == PACKAGE_PROFILE
}

/// `true` when a name of the package stays in its directory: relative, with no
/// `..`, no root and no drive.
fn stays_inside(name: &str) -> bool {
    let path = std::path::Path::new(name);
    !name.contains(':')
        && path.components().count() > 0
        && path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::sas::XptDataset;

    /// A synthetic package: two datasets, an ODM and the two side streams.
    struct Fixture {
        dir: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn build(name: &str, rows: u64) -> Fixture {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-package-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("DM.xpt"),
            xpt_bytes(
                "DM",
                rows,
                &[
                    ("RECORDID", "Legacy record id", 8),
                    ("ITEM_DM", "An item", 1),
                ],
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("LB.xpt"),
            xpt_bytes("LB", rows, &[("RECORDID", "Legacy record id", 8)]),
        )
        .unwrap();
        std::fs::write(dir.join("odm.xml"), odm_bytes(rows)).unwrap();
        std::fs::write(dir.join("queries.csv"), queries_bytes()).unwrap();
        std::fs::write(dir.join("attributes.csv"), attributes_bytes()).unwrap();
        std::fs::write(dir.join("package.json"), package_json(rows)).unwrap();
        Fixture { dir }
    }

    fn xpt_bytes(dataset: &str, rows: u64, variables: &[(&str, &str, usize)]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&record(
            b"HEADER RECORD*******LIBRARY HEADER RECORD!!!!!!!",
            b"000000000000000000000000000000",
        ));
        out.extend_from_slice(&record(b"SAS     SAS     SASLIB  6.06    bsd4.2", b""));
        out.extend_from_slice(&record(b"01JAN26:00:00:00", b""));
        let mut member = b"HEADER RECORD*******MEMBER  HEADER RECORD!!!!!!!".to_vec();
        member.extend_from_slice(b"0000000000000000");
        member.extend_from_slice(b"0160");
        member.extend_from_slice(b"0000000140");
        member.resize(80, b' ');
        out.extend_from_slice(&member);
        out.extend_from_slice(&record(
            b"HEADER RECORD*******DSCRPTR HEADER RECORD!!!!!!!",
            b"000000000000000000000000000000",
        ));
        let mut descriptor = b"SAS     ".to_vec();
        descriptor.extend_from_slice(format!("{dataset:<8}").as_bytes());
        descriptor.extend_from_slice(b"SASDATA 6.06    bsd4.2  ");
        descriptor.resize(64, b' ');
        descriptor.extend_from_slice(b"01JAN26:00:00:00");
        out.extend_from_slice(&descriptor);
        let mut label = b"01JAN26:00:00:00".to_vec();
        label.resize(80, b' ');
        out.extend_from_slice(&label);
        let mut namestr_header = b"HEADER RECORD*******NAMESTR HEADER RECORD!!!!!!!".to_vec();
        namestr_header.extend_from_slice(format!("{:010}", variables.len()).as_bytes());
        namestr_header.extend_from_slice(&[b'0'; 20]);
        namestr_header.resize(80, b' ');
        out.extend_from_slice(&namestr_header);
        let mut position = 0usize;
        for (index, (name, variable_label, length)) in variables.iter().enumerate() {
            let mut record_bytes = vec![0u8; 140];
            record_bytes[0..2].copy_from_slice(&2u16.to_be_bytes());
            record_bytes[4..6].copy_from_slice(&(*length as u16).to_be_bytes());
            record_bytes[6..8].copy_from_slice(&((index + 1) as u16).to_be_bytes());
            record_bytes[8..16].copy_from_slice(format!("{name:<8}").as_bytes());
            record_bytes[16..56].copy_from_slice(format!("{variable_label:<40}").as_bytes());
            record_bytes[86..88].copy_from_slice(&(position as u16).to_be_bytes());
            out.extend_from_slice(&record_bytes);
            position += length;
        }
        let namestr_bytes = variables.len() * 140;
        out.extend(std::iter::repeat_n(b' ', (80 - namestr_bytes % 80) % 80));
        out.extend_from_slice(&record(
            b"HEADER RECORD*******OBS     HEADER RECORD!!!!!!!",
            b"000000000000000000000000000000",
        ));
        for index in 0..rows {
            for (name, _, length) in variables {
                let value = if *name == "RECORDID" {
                    format!("{dataset}-{index}")
                } else {
                    "v".to_string()
                };
                let mut cell = value.into_bytes();
                cell.resize(*length, b' ');
                out.extend_from_slice(&cell);
            }
        }
        let trailing = (80 - (out.len() % 80)) % 80;
        out.extend(std::iter::repeat_n(b' ', trailing));
        out
    }

    fn record(prefix: &[u8], filler: &[u8]) -> Vec<u8> {
        let mut out = prefix.to_vec();
        out.extend_from_slice(filler);
        out.resize(80, b' ');
        out
    }

    fn odm_bytes(rows: u64) -> String {
        let mut body = String::new();
        for index in 0..rows {
            body.push_str(&format!(
                "<SubjectData SubjectKey=\"S1\"><StudyEventData StudyEventOID=\"E\" StudyEventRepeatKey=\"1\"><FormData FormOID=\"DM\" FormRepeatKey=\"1\"><ItemGroupData ItemGroupOID=\"DM\" ItemGroupRepeatKey=\"1\" xcr:RecordID=\"DM-{index}\"><ItemData ItemOID=\"ITEM_DM\" TransactionType=\"Insert\" Value=\"v\"><AuditRecord><SourceID>DM-{index}</SourceID></AuditRecord></ItemData></ItemGroupData></FormData></StudyEventData></SubjectData>"
            ));
        }
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ODM xmlns="http://www.cdisc.org/ns/odm/v1.3" xmlns:xcr="urn:crucible:testdata:legacy" ODMVersion="1.3.2" FileType="Transactional" FileOID="F"><ClinicalData StudyOID="XP-301" MetaDataVersionOID="M">{body}</ClinicalData></ODM>"#
        )
    }

    fn queries_bytes() -> String {
        let mut text = String::from("QUERYID,SITEID,SUBJID,EVENTOID,EVENTSEQ,FORMOID,FORMSEQ,IGOID,IGSEQ,ITEMOID,LEVEL,MSGSEQ,STATUS,MSGTEXT,USER,DATETIME_LOCAL,TZ\n");
        text.push_str("Q1,001,S1,WK02,1,VS,1,VS,1,VSTIM,ITEM,1,OPEN,please confirm,dm.reviewer1,2025-04-17T16:24:00,America/New_York\n");
        text.push_str("Q1,001,S1,WK02,1,VS,1,VS,1,VSTIM,ITEM,2,CLOSED,closed,dm.reviewer1,2025-04-18T16:24:00,America/New_York\n");
        text.push_str("Q2,001,S1,WK12,1,,,,,,EVENT,1,OPEN,review,dm.reviewer1,2025-08-18T14:06:00,America/New_York\n");
        text
    }

    fn attributes_bytes() -> String {
        let mut text = String::from("SITEID,SUBJID,EVENTOID,EVENTSEQ,FORMOID,FORMSEQ,IGOID,IGSEQ,ITEMOID,LEVEL,ATTRIBUTE,VALUE,REASON,USER,DATETIME_LOCAL\n");
        text.push_str("001,S1,FU,1,VS,1,,,,FORM,LOCK,Y,,dm.reviewer1,2025-05-28T12:20:00\n");
        text.push_str("001,S1,SCR,1,DM,1,,,,FORM,SDV,Y,,cra.monitor1,2024-11-02T11:00:00\n");
        text
    }

    fn package_json(rows: u64) -> String {
        format!(
            r#"{{
  "format": "crucible-generic-odm-package",
  "format_version": 1,
  "profile": "generic_odm",
  "study": "XP-301",
  "source_system": "T",
  "encoding": "UTF-8",
  "datasets": [
    {{
      "name": "DM",
      "file": "DM.xpt",
      "kind": "crf",
      "rows": {rows},
      "in_odm": true,
      "columns": [
        {{ "xpt": "RECORDID", "item_oid": null, "label": "Legacy record id", "role": "structural" }},
        {{ "xpt": "ITEM_DM", "item_oid": "ITEM_DM", "label": "An item", "role": "item" }}
      ]
    }},
    {{
      "name": "LB",
      "file": "LB.xpt",
      "kind": "lab_transfer",
      "rows": {rows},
      "in_odm": false,
      "columns": [
        {{ "xpt": "RECORDID", "item_oid": null, "label": "Legacy record id", "role": "structural" }}
      ]
    }}
  ],
  "odm": "odm.xml",
  "queries": "queries.csv",
  "attributes": "attributes.csv"
}}"#
        )
    }

    fn declaration() -> SourceDecl {
        SourceDecl {
            encoding: "utf-8".to_string(),
            ..SourceDecl::default()
        }
    }

    #[test]
    fn a_package_is_opened_with_its_datasets_and_objects() {
        let fixture = build("open", 3);
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        assert_eq!(source.package().datasets.len(), 2);
        let objects = source.objects().unwrap();
        assert_eq!(objects.len(), 2);
        assert_eq!(objects[0].name, "DM");
        assert_eq!(objects[0].declared_rows, Some(3));
        assert_eq!(objects[0].columns.len(), 2);
        assert_eq!(objects[0].columns[0].name, "RECORDID");
        assert_eq!(objects[0].columns[1].name, "ITEM_DM");
        let (rows, findings) = crucible_core::source::read_object(&source, "DM").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].phys, "observation 1 of DM.xpt");
        assert!(findings.is_empty());
    }

    #[test]
    fn the_odm_is_streamed_once_and_its_records_are_collected() {
        let fixture = build("odm", 3);
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        let scan = source.scan_odm().unwrap();
        assert_eq!(scan.counts.item_groups, 3);
        assert_eq!(scan.counts.item_data, 3);
        assert_eq!(scan.counts.audit_records, 3);
        assert_eq!(scan.item_groups("DM"), 3);
        assert_eq!(scan.item_groups("LB"), 0);
        assert_eq!(scan.record_ids("DM").unwrap().len(), 3);
    }

    #[test]
    fn the_side_streams_are_counted() {
        let fixture = build("side", 1);
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        let side = source.side_streams().unwrap();
        assert_eq!(side.queries.messages, 3);
        assert_eq!(side.queries.threads, 2);
        assert_eq!(side.queries.by_status.get("OPEN"), Some(&2));
        assert_eq!(side.queries.by_status.get("CLOSED"), Some(&1));
        assert_eq!(side.queries.by_level.get("ITEM"), Some(&2));
        assert_eq!(side.queries.by_level.get("EVENT"), Some(&1));
        assert_eq!(side.attributes.rows, 2);
        assert_eq!(side.attributes.by_attribute.get("LOCK"), Some(&1));
        assert_eq!(side.attributes.by_attribute.get("SDV"), Some(&1));
    }

    #[test]
    fn every_package_file_is_hashed() {
        let fixture = build("files", 2);
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        let files = source.package_files().unwrap();
        let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "package.json",
                "DM.xpt",
                "LB.xpt",
                "odm.xml",
                "queries.csv",
                "attributes.csv"
            ]
        );
        assert!(files.iter().all(|file| file.bytes > 0));
        // The same file gives the same digest on a second pass.
        let again = source.package_files().unwrap();
        assert_eq!(files, again);
    }

    #[test]
    fn a_declared_encoding_that_differs_from_the_package_is_refused() {
        let fixture = build("encoding", 1);
        let mut declaration = declaration();
        declaration.encoding = "windows-1252".to_string();
        let err = GenericOdmSource::open(&fixture.dir, &declaration).unwrap_err();
        assert!(err.address.unwrap().contains("differs"));
    }

    #[test]
    fn an_auto_encoding_is_refused() {
        let fixture = build("auto", 1);
        let mut declaration = declaration();
        declaration.encoding = "auto".to_string();
        assert!(GenericOdmSource::open(&fixture.dir, &declaration).is_err());
    }

    #[test]
    fn a_declared_connector_that_is_not_the_package_connector_is_refused() {
        let fixture = build("connector", 1);
        let mut declaration = declaration();
        declaration.connector = Some("sqlite".to_string());
        let err = GenericOdmSource::open(&fixture.dir, &declaration).unwrap_err();
        assert!(err.address.unwrap().contains("xpt-v5"));
    }

    #[test]
    fn a_file_whose_variables_are_not_the_declared_columns_is_refused() {
        let fixture = build("columns", 1);
        let text = std::fs::read_to_string(fixture.dir.join("package.json")).unwrap();
        let broken = text.replace(
            "{ \"xpt\": \"ITEM_DM\", \"item_oid\": \"ITEM_DM\", \"label\": \"An item\", \"role\": \"item\" }",
            "{ \"xpt\": \"OTHER\", \"item_oid\": \"ITEM_DM\", \"label\": \"An item\", \"role\": \"item\" }",
        );
        std::fs::write(fixture.dir.join("package.json"), broken).unwrap();
        let err = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap_err();
        assert!(err.address.unwrap().contains("declared columns"));
    }

    #[test]
    fn a_side_stream_with_another_header_is_refused() {
        let fixture = build("header", 1);
        std::fs::write(fixture.dir.join("queries.csv"), "QUERYID,LEVEL\nQ1,ITEM\n").unwrap();
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        let err = source.side_streams().unwrap_err();
        assert!(err.address.unwrap().contains("header"));
    }

    #[test]
    fn a_ragged_side_stream_record_is_refused() {
        let fixture = build("ragged", 1);
        let mut text = String::from("QUERYID,SITEID,SUBJID,EVENTOID,EVENTSEQ,FORMOID,FORMSEQ,IGOID,IGSEQ,ITEMOID,LEVEL,MSGSEQ,STATUS,MSGTEXT,USER,DATETIME_LOCAL,TZ\n");
        text.push_str("Q1,001,S1\n");
        std::fs::write(fixture.dir.join("queries.csv"), text).unwrap();
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        let err = source.side_streams().unwrap_err();
        assert!(err.address.unwrap().contains("fields"));
    }

    #[test]
    fn an_object_that_does_not_exist_is_not_found() {
        let fixture = build("missing", 1);
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        let err = match source.open("NOPE") {
            Ok(_) => panic!("an object that does not exist must not open"),
            Err(err) => err,
        };
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn the_profile_is_generic_odm() {
        let fixture = build("profile", 1);
        let source = GenericOdmSource::open(&fixture.dir, &declaration()).unwrap();
        assert_eq!(source.profile(), SourceProfile::GenericOdm);
        assert!(is_package_profile(SourceProfile::GenericOdm));
        assert!(!is_package_profile(SourceProfile::GenericCsv));
    }

    #[test]
    fn a_dataset_header_is_parsed_as_declared() {
        // The fixture writer and the reader must agree on the header.
        let bytes = xpt_bytes("DM", 2, &[("RECORDID", "Legacy record id", 8)]);
        let mut cursor = std::io::Cursor::new(bytes);
        let dataset: XptDataset =
            crate::source::sas::parse_header(&mut cursor, "DM.xpt", Encoding::Utf8).unwrap();
        assert_eq!(dataset.name, "DM");
        assert_eq!(dataset.rows, 2);
        assert_eq!(dataset.variables.len(), 1);
    }

    #[test]
    fn a_package_never_names_a_file_outside_its_directory() {
        for name in ["DM.xpt", "source/DM.xpt"] {
            assert!(stays_inside(name), "{name}");
        }
        for name in [
            "../DM.xpt",
            "a/../../DM.xpt",
            "/DM.xpt",
            "C:/DM.xpt",
            "C:DM.xpt",
            "",
        ] {
            assert!(!stays_inside(name), "{name}");
        }
    }
}
