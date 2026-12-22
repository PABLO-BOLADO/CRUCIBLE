//! The `rave` source profile: a Medidata Rave ODM export as the data supplier
//! (docs/04 §1.8, docs/02 §B.11, IMPLEMENTATION_NOTES.md Q-37).
//!
//! In `generic_odm` the XPT files supply the data and the ODM is read for the
//! side streams only. A Rave study arrives as **one ODM 1.3.2 file with the
//! Medidata `mdsol:` extensions**, and that file is the supplier: this module
//! is the "ODM supplies" path docs/04 §1.8 describes.
//!
//! **What a source object is** (docs/02 §B.11): one per `ItemGroupOID`, one row
//! per `ItemGroupData` element. The columns are first the eight key columns of
//! [`KEY_COLUMNS`], from the ODM context, then one column per `ItemOID`, in the
//! `ItemRef` order of the `ItemGroupDef` when the file carries metadata, and by
//! OID bytes otherwise (an item the metadata does not list follows, by OID
//! bytes). The physical position `__phys` is the element path with its keys.
//!
//! **What a cell is.** ODM values are XML text and are captured as
//! [`RawValue::Text`], as written; `IsNull="Yes"`, `TransactionType="Remove"`
//! and an absent `ItemData` are [`RawValue::Null`] (the audit archive keeps the
//! original XML, so the distinction survives there). The Rave
//! `mdsol:SpecifyValue` ("if other, specify") is data the site typed: it gets
//! its own column, `<ItemOID>__SPECIFY`, right after its item, so it is never
//! lost (D16).
//!
//! **Final state.** A Rave snapshot may carry several transactions of one item
//! inside its `ItemGroupData` (`Insert`, then `Update` with a reason): the row
//! holds the **last one in document order**, which is the order of the audit
//! trail; every version stays in the archive. This reading is the declaration
//! of the `rave` profile (docs/02 §B.11: "declared, never guessed"). A
//! `Transactional` file, where one item group is spread over several
//! elements, needs a merge by key that is not written: it is refused.
//!
//! **Side streams** (docs/04 §1.9), in the headers of the package format:
//!
//! * `mdsol:Query` on an `ItemData` → `queries.csv`, one message for the query
//!   text (`Value`) and one for the site's `Response` when present; the thread
//!   identifier is the item's element path and its `QueryRepeatKey`;
//! * `mdsol:Verify`, `mdsol:Freeze` and `mdsol:Lock` on an `ItemData` →
//!   `attributes.csv` rows `SDV`, `FREEZE` and `LOCK` at `ITEM` level;
//! * every ODM `Signature` → an `ESIG` row at the level it signs, with its
//!   signer and time; the subject joins the signed subjects.
//!
//! **Unverified.** The `mdsol:` shapes follow Medidata's public, open-source
//! `rwslib` builders (`rwslib/builders/clinicaldata.py`: `ItemData`
//! `mdsol:SpecifyValue/Lock/Freeze/Verify`, `MdsolQuery` with `Value`,
//! `QueryRepeatKey`, `Recipient`, `Status`, `RequiresResponse`, `Response`,
//! ODM `Signature` and `AuditRecord`). They are ⚠️ unverified against a
//! customer export (docs/04 §1.8): a migration checks them on its first real
//! file, and an attribute this reader does not know is counted, never dropped
//! from the archive.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use crucible_core::canonical::RawValue;
use crucible_core::config::SourceDecl;
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::PlainHasher;
use crucible_core::source::{
    CellFinding, RowStream, SourceAdapter, SourceColumn, SourceObject, SourceRow,
};
use crucible_core::taxonomy::{ReasonCode, SourceProfile};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::Deserialize;

use super::odm::{OdmCounts, ODM_NAMESPACE, ODM_VERSION};
use super::profile::{AttributeCounts, PackageFile, QueryCounts, SideStreamRows, SideStreams};

/// The `format` of a Rave source package (`package.json`).
pub const RAVE_PACKAGE_FORMAT: &str = "crucible.rave_like_odm.v1";
/// The namespace of the Medidata ODM extensions.
pub const MDSOL_NAMESPACE: &str = "http://www.mdsol.com/ns/odm/metadata";
/// The key columns every Rave source object starts with (docs/02 §B.11).
pub const KEY_COLUMNS: [&str; 8] = [
    "LocationOID",
    "SubjectKey",
    "StudyEventOID",
    "StudyEventRepeatKey",
    "FormOID",
    "FormRepeatKey",
    "ItemGroupOID",
    "ItemGroupRepeatKey",
];
/// The suffix of the column that carries an item's `mdsol:SpecifyValue`.
pub const SPECIFY_SUFFIX: &str = "__SPECIFY";

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("rave source: {what}"))
}

/// `package.json` of a Rave source package.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RavePackage {
    /// Always [`RAVE_PACKAGE_FORMAT`].
    pub format: String,
    /// Always `rave`.
    pub source_profile: String,
    /// The legacy study identifier.
    pub study: String,
    /// The ODM file, relative to the package directory.
    pub odm: String,
    /// The extension namespace the file declares.
    pub namespace: String,
    /// The package is synthetic test data.
    #[serde(default)]
    pub synthetic: bool,
    /// The shapes were not checked against a real export.
    #[serde(default)]
    pub unverified_against_real_export: bool,
    /// A file of citations for the shapes, when the package has one.
    #[serde(default)]
    pub citations: Option<String>,
    /// Every file of the package.
    pub files: Vec<String>,
}

impl RavePackage {
    /// Reads and checks `package.json`.
    pub fn read(directory: &Path) -> Result<RavePackage> {
        let bytes = std::fs::read(directory.join("package.json"))
            .map_err(|_| refused("package.json cannot be read"))?;
        let package: RavePackage = serde_json::from_slice(&bytes)
            .map_err(|_| refused("package.json is not a Rave package declaration"))?;
        if package.format != RAVE_PACKAGE_FORMAT {
            return Err(refused("package.json declares another format"));
        }
        if package.source_profile != SourceProfile::Rave.as_str() {
            return Err(refused("package.json declares another source profile"));
        }
        if package.namespace != MDSOL_NAMESPACE {
            return Err(refused(
                "package.json declares an extension namespace that is not Medidata's",
            ));
        }
        if !package.files.iter().any(|file| file == &package.odm) {
            return Err(refused(
                "the ODM file is not among the files of the package",
            ));
        }
        for file in &package.files {
            if file.contains("..") || file.starts_with(['/', '\\']) || file.contains(':') {
                return Err(refused("a file of the package is outside the package"));
            }
        }
        Ok(package)
    }
}

/// What one source object (one `ItemGroupOID`) holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Group {
    /// `ItemGroupData` elements.
    rows: u64,
    /// Every `ItemOID` seen in the group.
    items: BTreeSet<String>,
    /// The items that carry a `mdsol:SpecifyValue` somewhere.
    specified: BTreeSet<String>,
}

/// The facts of the first pass over the file.
#[derive(Debug, Clone, Default)]
pub struct RaveSurvey {
    /// The counts of the ODM, as in `generic_odm`.
    pub counts: OdmCounts,
    /// Every subject that carries a `Signature`.
    pub signed_subjects: BTreeSet<String>,
    /// The rows of the side streams.
    pub side_stream_rows: SideStreamRows,
    /// The record ids (`mdsol:RecordId`) per item group, for the archive's
    /// join index; counted, never a cell.
    pub record_ids: BTreeMap<String, u64>,
    groups: BTreeMap<String, Group>,
    /// `ItemGroupDef` OID → its `ItemRef` OIDs in order, when the file carries
    /// metadata.
    metadata: BTreeMap<String, Vec<String>>,
}

impl RaveSurvey {
    /// The columns of one source object, in `col_ordinal` order.
    fn columns(&self, group: &str) -> Vec<String> {
        let mut names: Vec<String> = KEY_COLUMNS.iter().map(|name| name.to_string()).collect();
        let Some(facts) = self.groups.get(group) else {
            return names;
        };
        let mut ordered: Vec<String> = Vec::new();
        if let Some(refs) = self.metadata.get(group) {
            for item in refs {
                if facts.items.contains(item) && !ordered.contains(item) {
                    ordered.push(item.clone());
                }
            }
        }
        for item in &facts.items {
            if !ordered.contains(item) {
                ordered.push(item.clone());
            }
        }
        for item in ordered {
            let specified = facts.specified.contains(&item);
            names.push(item.clone());
            if specified {
                names.push(format!("{item}{SPECIFY_SUFFIX}"));
            }
        }
        names
    }
}

/// One step of an element path: element, OID attribute, OID, repeat-key
/// attribute, repeat key.
type Step<'a> = (
    &'a str,
    &'a str,
    &'a Option<String>,
    &'a str,
    &'a Option<String>,
);

/// The ODM context of the element being read.
#[derive(Debug, Clone, Default)]
struct Context {
    study: String,
    location: Option<String>,
    subject: Option<String>,
    event: Option<String>,
    event_repeat: Option<String>,
    form: Option<String>,
    form_repeat: Option<String>,
    group: Option<String>,
    group_repeat: Option<String>,
    item: Option<String>,
}

impl Context {
    fn path(&self, up_to_group: bool) -> String {
        let mut path = format!("odm.xml#/ODM/ClinicalData[@StudyOID=\"{}\"]", self.study);
        let steps: [Step<'_>; 4] = [
            ("SubjectData", "SubjectKey", &self.subject, "", &None),
            (
                "StudyEventData",
                "StudyEventOID",
                &self.event,
                "StudyEventRepeatKey",
                &self.event_repeat,
            ),
            (
                "FormData",
                "FormOID",
                &self.form,
                "FormRepeatKey",
                &self.form_repeat,
            ),
            (
                "ItemGroupData",
                "ItemGroupOID",
                &self.group,
                "ItemGroupRepeatKey",
                &self.group_repeat,
            ),
        ];
        for (index, (element, oid_attr, oid, rk_attr, rk)) in steps.into_iter().enumerate() {
            if index == 3 && !up_to_group {
                break;
            }
            let Some(oid) = oid else { break };
            path.push_str(&format!("/{element}[@{oid_attr}=\"{oid}\"]"));
            if let Some(rk) = rk {
                path.push_str(&format!("[@{rk_attr}=\"{rk}\"]"));
            }
        }
        path
    }

    /// The level of the innermost structural element.
    fn level(&self) -> &'static str {
        if self.item.is_some() {
            "ITEM"
        } else if self.group.is_some() {
            "ITEMGROUP"
        } else if self.form.is_some() {
            "FORM"
        } else if self.event.is_some() {
            "EVENT"
        } else {
            "SUBJECT"
        }
    }

    fn key_cells(&self) -> [String; 9] {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        [
            text(&self.location),
            text(&self.subject),
            text(&self.event),
            text(&self.event_repeat),
            text(&self.form),
            text(&self.form_repeat),
            text(&self.group),
            text(&self.group_repeat),
            text(&self.item),
        ]
    }
}

/// Splits `prefix:local`.
fn split_qname(raw: &[u8]) -> (&[u8], &[u8]) {
    match raw.iter().position(|byte| *byte == b':') {
        Some(index) => (&raw[..index], &raw[index + 1..]),
        None => (&[], raw),
    }
}

fn text_of(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}

/// The attributes of an element, keyed by `(namespace, local name)`; an
/// unprefixed attribute has no namespace (XML Namespaces §6.2).
fn attributes(
    element: &BytesStart<'_>,
    namespaces: &BTreeMap<String, String>,
) -> Result<BTreeMap<(String, String), String>> {
    let mut out = BTreeMap::new();
    for attr in element.attributes() {
        let attr = attr.map_err(|_| refused("an attribute is not well formed"))?;
        let key = attr.key.as_ref();
        if key == b"xmlns" || key.starts_with(b"xmlns:") {
            continue;
        }
        let (prefix, local) = split_qname(key);
        let namespace = if prefix.is_empty() {
            String::new()
        } else {
            namespaces
                .get(&text_of(prefix))
                .cloned()
                .ok_or_else(|| refused("an attribute uses an undeclared prefix"))?
        };
        let value = attr
            .unescape_value()
            .map_err(|_| refused("an attribute value is not well formed"))?
            .into_owned();
        out.insert((namespace, text_of(local)), value);
    }
    Ok(out)
}

fn plain(attrs: &BTreeMap<(String, String), String>, name: &str) -> Option<String> {
    attrs.get(&(String::new(), name.to_string())).cloned()
}

fn mdsol(attrs: &BTreeMap<(String, String), String>, name: &str) -> Option<String> {
    attrs
        .get(&(MDSOL_NAMESPACE.to_string(), name.to_string()))
        .cloned()
}

/// What the reader is doing with the file.
enum Mode {
    /// The first pass: counts, columns, side streams.
    Survey,
    /// A rows pass for one item group.
    Rows { group: String, columns: Vec<String> },
}

/// The item being read: its OID, its value and its transaction.
#[derive(Debug, Clone)]
struct ItemState {
    has_audit: bool,
}

/// One streaming reader over the ODM file, for either pass.
struct OdmWalk<R: BufRead> {
    xml: Reader<R>,
    buffer: Vec<u8>,
    namespaces: BTreeMap<String, String>,
    default_namespace: String,
    root_seen: bool,
    /// `(namespace, local name)` of every open element.
    stack: Vec<(String, String)>,
    context: Context,
    item: Option<ItemState>,
    /// The values of the item group being read: OID → final value.
    values: BTreeMap<String, Option<String>>,
    specify: BTreeMap<String, Option<String>>,
    /// The `ItemGroupDef` being read, when the file carries metadata.
    metadata_group: Option<String>,
    /// The signature being read: `(level, path keys, user, time)`.
    signature: Option<(String, [String; 9], String, String)>,
    in_signature_child: Option<String>,
}

impl<R: BufRead> OdmWalk<R> {
    fn new(reader: R) -> OdmWalk<R> {
        let mut xml = Reader::from_reader(reader);
        xml.config_mut().check_end_names = true;
        xml.config_mut().allow_unmatched_ends = false;
        xml.config_mut().trim_text_start = false;
        xml.config_mut().trim_text_end = false;
        xml.config_mut().expand_empty_elements = false;
        OdmWalk {
            xml,
            buffer: Vec::new(),
            namespaces: BTreeMap::new(),
            default_namespace: String::new(),
            root_seen: false,
            stack: Vec::new(),
            context: Context::default(),
            item: None,
            values: BTreeMap::new(),
            specify: BTreeMap::new(),
            metadata_group: None,
            signature: None,
            in_signature_child: None,
        }
    }

    fn namespace_of(&self, raw: &[u8]) -> Result<(String, String)> {
        let (prefix, local) = split_qname(raw);
        let namespace = if prefix.is_empty() {
            self.default_namespace.clone()
        } else {
            self.namespaces
                .get(&text_of(prefix))
                .cloned()
                .ok_or_else(|| refused("an element uses an undeclared prefix"))?
        };
        Ok((namespace, text_of(local)))
    }

    fn read_root(&mut self, element: &BytesStart<'_>, counts: &mut OdmCounts) -> Result<()> {
        for attr in element.attributes() {
            let attr = attr.map_err(|_| refused("an attribute of ODM is not well formed"))?;
            let key = attr.key.as_ref();
            let value = attr
                .unescape_value()
                .map_err(|_| refused("an attribute of ODM is not well formed"))?
                .into_owned();
            if key == b"xmlns" {
                self.default_namespace = value;
            } else if let Some(prefix) = key.strip_prefix(b"xmlns:") {
                self.namespaces.insert(text_of(prefix), value);
            } else {
                match key {
                    b"ODMVersion" => counts.odm_version = value,
                    b"FileType" => counts.file_type = value,
                    b"FileOID" => counts.file_oid = value,
                    _ => {}
                }
            }
        }
        if self.default_namespace != ODM_NAMESPACE {
            return Err(refused("the default namespace is not CDISC ODM 1.3"));
        }
        if counts.odm_version != ODM_VERSION {
            return Err(refused("the ODM version is not 1.3.2"));
        }
        match counts.file_type.as_str() {
            "Snapshot" => Ok(()),
            "Transactional" => Err(refused(
                "a Transactional export spreads an item group over several elements; \
                 its merge by key is not written (export a Snapshot)",
            )),
            _ => Err(refused(
                "the FileType is neither Snapshot nor Transactional",
            )),
        }
    }
}

/// Reads the whole file once: counts, columns and side streams.
pub fn survey<R: BufRead>(reader: R) -> Result<RaveSurvey> {
    let mut walk = OdmWalk::new(reader);
    let mut survey = RaveSurvey::default();
    let mut mode = Mode::Survey;
    let mut sink = |_: SourceRow| {};
    while drive(&mut walk, &mut mode, &mut survey, &mut sink)? {}
    Ok(survey)
}

/// Advances the walk by one XML event. Returns `false` at the end of the file.
///
/// In [`Mode::Rows`] a finished row of the requested group is handed to `emit`.
fn drive<R: BufRead>(
    walk: &mut OdmWalk<R>,
    mode: &mut Mode,
    survey: &mut RaveSurvey,
    emit: &mut dyn FnMut(SourceRow),
) -> Result<bool> {
    walk.buffer.clear();
    let event = walk
        .xml
        .read_event_into(&mut walk.buffer)
        .map_err(|_| refused("the XML is not well formed"))?
        .into_owned();
    match event {
        Event::Decl(decl) => {
            if let Some(encoding) = decl.encoding() {
                let encoding =
                    encoding.map_err(|_| refused("the XML declaration is not well formed"))?;
                if !encoding.eq_ignore_ascii_case(b"UTF-8") {
                    return Err(refused("only UTF-8 ODM files are read"));
                }
            }
        }
        Event::Start(element) => open(walk, mode, survey, &element)?,
        Event::Empty(element) => {
            open(walk, mode, survey, &element)?;
            let name = element.name().as_ref().to_vec();
            close(walk, mode, survey, &name, emit)?;
        }
        Event::End(element) => {
            let name = element.name().as_ref().to_vec();
            close(walk, mode, survey, &name, emit)?;
        }
        Event::Text(text) => {
            if let Some(child) = &walk.in_signature_child {
                let value = String::from_utf8_lossy(text.as_ref()).into_owned();
                if child == "DateTimeStamp" {
                    if let Some(signature) = &mut walk.signature {
                        signature.3.push_str(&value);
                    }
                }
            }
        }
        Event::Eof => {
            if !walk.root_seen {
                return Err(refused("the file has no ODM element"));
            }
            if !walk.stack.is_empty() {
                return Err(refused("the file ends inside an element"));
            }
            return Ok(false);
        }
        _ => {}
    }
    Ok(true)
}

fn open<R: BufRead>(
    walk: &mut OdmWalk<R>,
    mode: &Mode,
    survey: &mut RaveSurvey,
    element: &BytesStart<'_>,
) -> Result<()> {
    let surveying = matches!(mode, Mode::Survey);
    if !walk.root_seen {
        walk.root_seen = true;
        if split_qname(element.name().as_ref()).1 != b"ODM" {
            return Err(refused("the root element is not ODM"));
        }
        let mut counts = OdmCounts::default();
        walk.read_root(element, &mut counts)?;
        if surveying {
            survey.counts.odm_version = counts.odm_version;
            survey.counts.file_type = counts.file_type;
            survey.counts.file_oid = counts.file_oid;
        }
        walk.stack
            .push((ODM_NAMESPACE.to_string(), "ODM".to_string()));
        return Ok(());
    }
    let (namespace, local) = walk.namespace_of(element.name().as_ref())?;
    let attrs = attributes(element, &walk.namespaces)?;
    walk.stack.push((namespace.clone(), local.clone()));

    if namespace == MDSOL_NAMESPACE {
        if local == "Query" && walk.item.is_some() {
            if surveying {
                query(walk, survey, &attrs);
            }
        } else if surveying {
            survey.counts.extension_elements += 1;
        }
        return Ok(());
    }
    if namespace != ODM_NAMESPACE {
        if surveying {
            survey.counts.extension_elements += 1;
        }
        return Ok(());
    }

    match local.as_str() {
        "ItemGroupDef" => {
            walk.metadata_group = plain(&attrs, "OID");
        }
        "ItemRef" => {
            if let (Some(group), Some(item)) = (&walk.metadata_group, plain(&attrs, "ItemOID")) {
                if surveying {
                    survey.metadata.entry(group.clone()).or_default().push(item);
                }
            }
        }
        "ClinicalData" => {
            walk.context.study = plain(&attrs, "StudyOID").unwrap_or_default();
            if surveying {
                survey.counts.study_oid = walk.context.study.clone();
                survey.counts.metadata_version_oid =
                    plain(&attrs, "MetaDataVersionOID").unwrap_or_default();
            }
        }
        "User" if surveying => survey.counts.users += 1,
        "Location" if surveying => survey.counts.locations += 1,
        "SignatureDef" if surveying => survey.counts.signature_defs += 1,
        "SubjectData" => {
            walk.context = Context {
                study: walk.context.study.clone(),
                subject: Some(
                    plain(&attrs, "SubjectKey")
                        .ok_or_else(|| refused("a SubjectData without a SubjectKey"))?,
                ),
                ..Context::default()
            };
            if surveying {
                survey.counts.subjects += 1;
            }
        }
        "SiteRef" => {
            walk.context.location = plain(&attrs, "LocationOID");
        }
        "StudyEventData" => {
            walk.context.event = Some(
                plain(&attrs, "StudyEventOID")
                    .ok_or_else(|| refused("a StudyEventData without a StudyEventOID"))?,
            );
            walk.context.event_repeat = plain(&attrs, "StudyEventRepeatKey");
            if surveying {
                survey.counts.study_events += 1;
            }
        }
        "FormData" => {
            walk.context.form = Some(
                plain(&attrs, "FormOID").ok_or_else(|| refused("a FormData without a FormOID"))?,
            );
            walk.context.form_repeat = plain(&attrs, "FormRepeatKey");
            if surveying {
                survey.counts.forms += 1;
            }
        }
        "ItemGroupData" => {
            let group = plain(&attrs, "ItemGroupOID")
                .ok_or_else(|| refused("an ItemGroupData without an ItemGroupOID"))?;
            if walk.context.form.is_none() {
                return Err(refused("an ItemGroupData outside a FormData"));
            }
            walk.context.group = Some(group.clone());
            walk.context.group_repeat = plain(&attrs, "ItemGroupRepeatKey");
            walk.values.clear();
            walk.specify.clear();
            if surveying {
                survey.counts.item_groups += 1;
                survey.groups.entry(group.clone()).or_default().rows += 1;
                if mdsol(&attrs, "RecordId").is_some() {
                    *survey.record_ids.entry(group).or_insert(0) += 1;
                }
            }
        }
        "ItemData" => {
            if walk.context.group.is_none() {
                return Err(refused("an ItemData outside an ItemGroupData"));
            }
            let oid = plain(&attrs, "ItemOID")
                .ok_or_else(|| refused("an ItemData without an ItemOID"))?;
            let transaction = plain(&attrs, "TransactionType").unwrap_or_default();
            if transaction.is_empty() {
                return Err(refused("an ItemData without a TransactionType"));
            }
            let is_null = plain(&attrs, "IsNull").as_deref() == Some("Yes");
            let value = match transaction.as_str() {
                "Remove" => None,
                _ if is_null => None,
                _ => Some(plain(&attrs, "Value").unwrap_or_default()),
            };
            let specify = mdsol(&attrs, "SpecifyValue");
            walk.context.item = Some(oid.clone());
            // `Context` restates an item for context and does not change it.
            if transaction != "Context" || !walk.values.contains_key(&oid) {
                walk.values.insert(oid.clone(), value.clone());
                if specify.is_some() || walk.specify.contains_key(&oid) {
                    walk.specify.insert(oid.clone(), specify.clone());
                }
            }
            if surveying {
                survey.counts.item_data += 1;
                if is_null {
                    survey.counts.item_data_null += 1;
                }
                *survey.counts.by_transaction.entry(transaction).or_insert(0) += 1;
                let group = walk.context.group.clone().unwrap_or_default();
                let facts = survey.groups.entry(group).or_default();
                facts.items.insert(oid.clone());
                if specify.is_some() {
                    facts.specified.insert(oid.clone());
                }
                for (flag, attribute) in [("Verify", "SDV"), ("Freeze", "FREEZE"), ("Lock", "LOCK")]
                {
                    if let Some(value) = mdsol(&attrs, flag) {
                        attribute_row(walk, survey, "ITEM", attribute, &value, "", "");
                    }
                }
            }
            walk.item = Some(ItemState { has_audit: false });
        }
        "AuditRecord" => {
            if let Some(item) = &mut walk.item {
                item.has_audit = true;
            }
            if surveying {
                survey.counts.audit_records += 1;
            }
        }
        "Annotation" if surveying => survey.counts.annotations += 1,
        "Signature" => {
            if surveying {
                let level = walk.context.level().to_string();
                let element_level = match level.as_str() {
                    "SUBJECT" => "SubjectData",
                    "EVENT" => "StudyEventData",
                    "FORM" => "FormData",
                    "ITEMGROUP" => "ItemGroupData",
                    _ => "ItemData",
                };
                *survey
                    .counts
                    .signatures_by_level
                    .entry(element_level.to_string())
                    .or_insert(0) += 1;
                if let Some(subject) = &walk.context.subject {
                    survey.signed_subjects.insert(subject.clone());
                }
                walk.signature = Some((
                    level,
                    walk.context.key_cells(),
                    String::new(),
                    String::new(),
                ));
            }
        }
        "UserRef" => {
            if let Some(signature) = &mut walk.signature {
                signature.2 = plain(&attrs, "UserOID").unwrap_or_default();
            }
        }
        "DateTimeStamp" if walk.signature.is_some() => {
            walk.in_signature_child = Some("DateTimeStamp".to_string());
        }
        _ => {}
    }
    Ok(())
}

fn close<R: BufRead>(
    walk: &mut OdmWalk<R>,
    mode: &Mode,
    survey: &mut RaveSurvey,
    raw_name: &[u8],
    emit: &mut dyn FnMut(SourceRow),
) -> Result<()> {
    let (namespace, local) = walk.namespace_of(raw_name)?;
    let Some(opened) = walk.stack.pop() else {
        return Err(refused("a closing tag without an element it opened"));
    };
    if opened != (namespace.clone(), local.clone()) {
        return Err(refused(
            "a closing tag does not match the element it opened",
        ));
    }
    if namespace != ODM_NAMESPACE {
        return Ok(());
    }
    let surveying = matches!(mode, Mode::Survey);
    match local.as_str() {
        "ItemGroupDef" => walk.metadata_group = None,
        "DateTimeStamp" => walk.in_signature_child = None,
        "Signature" => {
            if let Some((level, keys, user, time)) = walk.signature.take() {
                if surveying {
                    let mut record = signature_record(&keys, &level);
                    record[10] = "ESIG".to_string();
                    record[11] = "Y".to_string();
                    record[13] = user;
                    record[14] = time.trim().to_string();
                    survey.side_stream_rows.attributes.push(record);
                }
            }
        }
        "ItemData" => {
            if let Some(item) = walk.item.take() {
                if surveying && !item.has_audit {
                    survey.counts.item_data_without_audit_record += 1;
                }
            }
            walk.context.item = None;
        }
        "ItemGroupData" => {
            if let Mode::Rows { group, columns } = mode {
                if walk.context.group.as_deref() == Some(group.as_str()) {
                    emit(row_of(walk, columns));
                }
            }
            walk.context.group = None;
            walk.context.group_repeat = None;
            walk.values.clear();
            walk.specify.clear();
        }
        "FormData" => {
            walk.context.form = None;
            walk.context.form_repeat = None;
        }
        "StudyEventData" => {
            walk.context.event = None;
            walk.context.event_repeat = None;
        }
        "SubjectData" => {
            walk.context.subject = None;
            walk.context.location = None;
        }
        _ => {}
    }
    Ok(())
}

/// The keys of an attribute row (`SITEID` … `LEVEL`) at a level.
fn signature_record(keys: &[String; 9], level: &str) -> Vec<String> {
    let mut record = vec![String::new(); 15];
    for (index, key) in keys.iter().enumerate() {
        record[index] = key.clone();
    }
    record[9] = level.to_string();
    record
}

fn attribute_row<R: BufRead>(
    walk: &OdmWalk<R>,
    survey: &mut RaveSurvey,
    level: &str,
    attribute: &str,
    value: &str,
    user: &str,
    time: &str,
) {
    let mut record = signature_record(&walk.context.key_cells(), level);
    record[10] = attribute.to_string();
    record[11] = match value {
        "Yes" => "Y".to_string(),
        "No" => "N".to_string(),
        other => other.to_string(),
    };
    record[13] = user.to_string();
    record[14] = time.to_string();
    survey.side_stream_rows.attributes.push(record);
}

/// One `mdsol:Query` → one or two messages of `queries.csv`.
fn query<R: BufRead>(
    walk: &OdmWalk<R>,
    survey: &mut RaveSurvey,
    attrs: &BTreeMap<(String, String), String>,
) {
    // The attributes of an `mdsol:Query` are unprefixed (rwslib `MdsolQuery`).
    let key = plain(attrs, "QueryRepeatKey").unwrap_or_default();
    let keys = walk.context.key_cells();
    let thread = format!(
        "{}/{}#{}",
        walk.context.path(true),
        walk.context.item.clone().unwrap_or_default(),
        key
    );
    let status = plain(attrs, "Status").unwrap_or_default();
    let mut message = |seq: &str, text: String| {
        let mut record = vec![String::new(); 17];
        record[0] = thread.clone();
        for (index, cell) in keys.iter().enumerate() {
            record[index + 1] = cell.clone();
        }
        record[10] = "ITEM".to_string();
        record[11] = seq.to_string();
        record[12] = status.clone();
        record[13] = text;
        survey.side_stream_rows.queries.push(record);
    };
    message("1", plain(attrs, "Value").unwrap_or_default());
    if let Some(response) = plain(attrs, "Response") {
        message("2", response);
    }
}

fn row_of<R: BufRead>(walk: &OdmWalk<R>, columns: &[String]) -> SourceRow {
    let context = &walk.context;
    let key = |value: &Option<String>| match value {
        Some(text) => RawValue::Text(text.clone()),
        None => RawValue::Null,
    };
    let mut cells = vec![
        key(&context.location),
        key(&context.subject),
        key(&context.event),
        key(&context.event_repeat),
        key(&context.form),
        key(&context.form_repeat),
        key(&context.group),
        key(&context.group_repeat),
    ];
    for column in &columns[KEY_COLUMNS.len()..] {
        let value = match column.strip_suffix(SPECIFY_SUFFIX) {
            Some(item) if !walk.values.contains_key(column) => {
                walk.specify.get(item).cloned().flatten()
            }
            _ => walk.values.get(column).cloned().flatten(),
        };
        cells.push(match value {
            Some(text) => RawValue::Text(text),
            None => RawValue::Null,
        });
    }
    SourceRow {
        read_seq: 0,
        phys: context.path(true),
        cells,
    }
}

/// A Rave package opened as a source.
#[derive(Debug)]
pub struct RaveSource {
    directory: PathBuf,
    package: RavePackage,
    survey: RaveSurvey,
}

impl RaveSource {
    /// Opens a package directory with the declared source and reads the ODM
    /// file once (the survey).
    pub fn open(directory: &Path, declaration: &SourceDecl) -> Result<RaveSource> {
        declaration.validate()?;
        if let Some(connector) = &declaration.connector {
            if connector != super::Connector::Odm132.as_str() {
                return Err(refused(
                    "the declaration names a connector other than odm-1.3.2",
                ));
            }
        }
        let encoding = Encoding::parse(&declaration.encoding)?;
        if encoding != Encoding::Utf8 {
            return Err(refused(
                "the declaration names an encoding other than UTF-8: only UTF-8 ODM files are read",
            ));
        }
        let package = RavePackage::read(directory)?;
        let file = File::open(directory.join(&package.odm))
            .map_err(|_| refused("the ODM file cannot be opened"))?;
        let survey = survey(BufReader::new(file))?;
        if survey.counts.study_oid != package.study {
            return Err(refused(
                "the StudyOID of the ODM is not the study the package declares",
            ));
        }
        Ok(RaveSource {
            directory: directory.to_path_buf(),
            package,
            survey,
        })
    }

    /// The package declaration.
    pub fn package(&self) -> &RavePackage {
        &self.package
    }

    /// The facts of the survey.
    pub fn survey(&self) -> &RaveSurvey {
        &self.survey
    }

    /// The counts of both side streams.
    pub fn side_streams(&self) -> SideStreams {
        let rows = &self.survey.side_stream_rows;
        let mut queries = QueryCounts::default();
        let mut threads = BTreeSet::new();
        for record in &rows.queries {
            queries.messages += 1;
            threads.insert(record[0].clone());
            *queries.by_status.entry(record[12].clone()).or_insert(0) += 1;
            *queries.by_level.entry(record[10].clone()).or_insert(0) += 1;
        }
        queries.threads = threads.len() as u64;
        let mut attributes = AttributeCounts::default();
        for record in &rows.attributes {
            attributes.rows += 1;
            *attributes
                .by_attribute
                .entry(record[10].clone())
                .or_insert(0) += 1;
        }
        SideStreams {
            queries,
            attributes,
        }
    }

    /// Every file of the package, with its digest (docs/04 §1.8).
    pub fn package_files(&self) -> Result<Vec<PackageFile>> {
        let mut files = Vec::with_capacity(self.package.files.len());
        for name in &self.package.files {
            let mut file = File::open(self.directory.join(name))
                .map_err(|_| refused("a file of the package cannot be read"))?;
            let mut hasher = PlainHasher::new();
            let mut bytes = 0u64;
            let mut buffer = vec![0u8; 1 << 16];
            loop {
                let read = file
                    .read(&mut buffer)
                    .map_err(|_| refused("a file of the package cannot be read"))?;
                if read == 0 {
                    break;
                }
                bytes += read as u64;
                hasher.update(&buffer[..read]);
            }
            files.push(PackageFile {
                name: name.clone(),
                bytes,
                digest: hasher.finish(),
            });
        }
        files.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(files)
    }

    /// The columns of an object, or `None` if the file has no such group.
    fn object_columns(&self, object: &str) -> Option<Vec<String>> {
        self.survey
            .groups
            .contains_key(object)
            .then(|| self.survey.columns(object))
    }
}

/// The column names of one object as Rave's own clinical views name them: the
/// field OID, the `ItemOID` after its last `.` (`DM.SEX` → `SEX`,
/// `AE.AETERM__SPECIFY` → `AETERM__SPECIFY`). The engine addresses a column as
/// `<object>.<column>`, so a column name never carries a `.`; the full
/// `ItemOID` stays in the element path of every cell. Two items of one group
/// with the same field OID would be one column: refused, never merged.
fn field_names(group: &str, columns: &[String]) -> Result<Vec<String>> {
    let mut names: Vec<String> = Vec::with_capacity(columns.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for column in columns {
        let field = column.rsplit('.').next().unwrap_or(column).to_string();
        if field.is_empty() {
            return Err(refused(&format!(
                "the item {column} of the item group {group} has an empty field OID"
            )));
        }
        if !seen.insert(field.clone()) {
            return Err(refused(&format!(
                "two items of the item group {group} have the field OID {field}"
            )));
        }
        names.push(field);
    }
    Ok(names)
}

impl SourceAdapter for RaveSource {
    fn profile(&self) -> SourceProfile {
        SourceProfile::Rave
    }

    fn objects(&self) -> Result<Vec<SourceObject>> {
        let mut objects = Vec::with_capacity(self.survey.groups.len());
        for (name, facts) in &self.survey.groups {
            let columns = field_names(name, &self.survey.columns(name))?;
            if columns.len() > u16::MAX as usize {
                return Err(refused(
                    "an item group has more columns than a source object holds",
                ));
            }
            objects.push(SourceObject {
                name: name.clone(),
                columns: columns
                    .into_iter()
                    .enumerate()
                    .map(|(ordinal, name)| SourceColumn {
                        ordinal: ordinal as u16,
                        name,
                    })
                    .collect(),
                declared_rows: Some(facts.rows),
            });
        }
        Ok(objects)
    }

    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>> {
        let columns = self.object_columns(object).ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound).with_address(format!("source object {object}"))
        })?;
        let file = File::open(self.directory.join(&self.package.odm))
            .map_err(|_| refused("the ODM file cannot be reopened"))?;
        Ok(Box::new(RaveRowStream {
            walk: OdmWalk::new(BufReader::new(file)),
            mode: Mode::Rows {
                group: object.to_string(),
                columns,
            },
            scratch: RaveSurvey::default(),
            pending: Vec::new(),
            read_seq: 0,
            done: false,
        }))
    }
}

/// The rows of one item group, streamed from the ODM file.
struct RaveRowStream<R: BufRead> {
    walk: OdmWalk<R>,
    mode: Mode,
    /// The rows pass collects nothing: a scratch survey it never reads.
    scratch: RaveSurvey,
    pending: Vec<SourceRow>,
    read_seq: u64,
    done: bool,
}

impl<R: BufRead> RowStream for RaveRowStream<R> {
    fn next_row(&mut self, _findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        loop {
            if let Some(mut row) = self.pending.pop() {
                row.read_seq = self.read_seq;
                self.read_seq += 1;
                return Ok(Some(row));
            }
            if self.done {
                return Ok(None);
            }
            let pending = &mut self.pending;
            let mut emit = |row: SourceRow| pending.push(row);
            if !drive(&mut self.walk, &mut self.mode, &mut self.scratch, &mut emit)? {
                self.done = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::source::read_object;

    /// A Rave snapshot in the shape of Medidata's `rwslib` builders: two
    /// subjects, a DM form with an update carrying a reason, an `IsNull`, a
    /// "specify other", the SDV/freeze/lock flags, a query with a response and
    /// a casebook signature.
    const ODM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ODM xmlns="http://www.cdisc.org/ns/odm/v1.3" xmlns:mdsol="http://www.mdsol.com/ns/odm/metadata"
     ODMVersion="1.3.2" FileType="Snapshot" FileOID="F1" CreationDateTime="2026-01-01T00:00:00Z">
  <Study OID="S1"><MetaDataVersion OID="MDV1" Name="v1">
    <ItemGroupDef OID="DM" Name="DM" Repeating="No">
      <ItemRef ItemOID="DM.SEX" Mandatory="No"/><ItemRef ItemOID="DM.AGE" Mandatory="No"/><ItemRef ItemOID="DM.RACE" Mandatory="No"/>
    </ItemGroupDef>
  </MetaDataVersion></Study>
  <AdminData><User OID="u1"/><Location OID="SITE.101"/><SignatureDef OID="SD1"/></AdminData>
  <ClinicalData StudyOID="S1" MetaDataVersionOID="MDV1">
    <SubjectData SubjectKey="101-001" mdsol:SubjectKeyType="SubjectName">
      <SiteRef LocationOID="SITE.101"/>
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="DM" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="DM" ItemGroupRepeatKey="1" mdsol:RecordId="R1">
            <ItemData ItemOID="DM.AGE" Value="47" TransactionType="Insert">
              <AuditRecord><UserRef UserOID="u1"/><LocationRef LocationOID="SITE.101"/><DateTimeStamp>2024-03-01T09:00:00Z</DateTimeStamp></AuditRecord>
            </ItemData>
            <ItemData ItemOID="DM.AGE" Value="49" TransactionType="Update" mdsol:Verify="Yes" mdsol:Freeze="Yes">
              <AuditRecord><UserRef UserOID="u1"/><LocationRef LocationOID="SITE.101"/><DateTimeStamp>2024-03-01T09:30:00Z</DateTimeStamp><ReasonForChange>Transcription error</ReasonForChange></AuditRecord>
              <mdsol:Query Value="Age changed after SDV, please confirm" QueryRepeatKey="1" Recipient="Site from System" Status="Answered" Response="Confirmed against the source"/>
            </ItemData>
            <ItemData ItemOID="DM.SEX" Value="F" TransactionType="Insert" mdsol:Lock="Yes">
              <AuditRecord><UserRef UserOID="u1"/><LocationRef LocationOID="SITE.101"/><DateTimeStamp>2024-03-01T09:01:00Z</DateTimeStamp></AuditRecord>
            </ItemData>
            <ItemData ItemOID="DM.RACE" Value="OTHER" mdsol:SpecifyValue="Pacific islander, Tonga" TransactionType="Insert">
              <AuditRecord><UserRef UserOID="u1"/><LocationRef LocationOID="SITE.101"/><DateTimeStamp>2024-03-01T09:02:00Z</DateTimeStamp></AuditRecord>
            </ItemData>
          </ItemGroupData>
          <Signature><UserRef UserOID="u1"/><LocationRef LocationOID="SITE.101"/><SignatureRef SignatureOID="SD1"/><DateTimeStamp>2024-03-02T10:00:00Z</DateTimeStamp></Signature>
        </FormData>
      </StudyEventData>
    </SubjectData>
    <SubjectData SubjectKey="101-002">
      <SiteRef LocationOID="SITE.101"/>
      <StudyEventData StudyEventOID="SCR" StudyEventRepeatKey="1">
        <FormData FormOID="DM" FormRepeatKey="1">
          <ItemGroupData ItemGroupOID="DM" ItemGroupRepeatKey="1">
            <ItemData ItemOID="DM.AGE" IsNull="Yes" TransactionType="Insert"/>
            <ItemData ItemOID="DM.SEX" Value="M" TransactionType="Insert"/>
          </ItemGroupData>
        </FormData>
      </StudyEventData>
    </SubjectData>
  </ClinicalData>
</ODM>
"#;

    fn package(dir: &Path, odm: &str) {
        std::fs::write(dir.join("odm.xml"), odm).unwrap();
        std::fs::write(
            dir.join("package.json"),
            format!(
                r#"{{"format":"{RAVE_PACKAGE_FORMAT}","source_profile":"rave","study":"S1","odm":"odm.xml","namespace":"{MDSOL_NAMESPACE}","synthetic":true,"files":["odm.xml"]}}"#
            ),
        )
        .unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crucible-rave-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn declaration() -> SourceDecl {
        SourceDecl {
            encoding: "utf-8".to_string(),
            ..SourceDecl::default()
        }
    }

    #[test]
    fn one_object_per_item_group_with_the_key_columns_then_the_metadata_order() {
        let dir = scratch("columns");
        package(&dir, ODM);
        let source = RaveSource::open(&dir, &declaration()).unwrap();
        let objects = source.objects().unwrap();
        assert_eq!(objects.len(), 1);
        let names: Vec<&str> = objects[0].columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "LocationOID",
                "SubjectKey",
                "StudyEventOID",
                "StudyEventRepeatKey",
                "FormOID",
                "FormRepeatKey",
                "ItemGroupOID",
                "ItemGroupRepeatKey",
                "SEX",
                "AGE",
                "RACE",
                "RACE__SPECIFY",
            ]
        );
        assert_eq!(objects[0].declared_rows, Some(2));
    }

    #[test]
    fn the_row_holds_the_final_state_and_nulls_stay_null() {
        let dir = scratch("rows");
        package(&dir, ODM);
        let source = RaveSource::open(&dir, &declaration()).unwrap();
        let (rows, findings) = read_object(&source, "DM").unwrap();
        assert!(findings.is_empty());
        assert_eq!(rows.len(), 2);
        let text = |s: &str| RawValue::Text(s.to_string());
        assert_eq!(rows[0].read_seq, 0);
        assert_eq!(rows[0].cells[1], text("101-001"));
        assert_eq!(rows[0].cells[0], text("SITE.101"));
        assert_eq!(rows[0].cells[8], text("F"));
        assert_eq!(
            rows[0].cells[9],
            text("49"),
            "the Update is the final state"
        );
        assert_eq!(rows[0].cells[10], text("OTHER"));
        assert_eq!(rows[0].cells[11], text("Pacific islander, Tonga"));
        assert_eq!(rows[1].cells[9], RawValue::Null, "IsNull is RAW_NULL");
        assert_eq!(
            rows[1].cells[10],
            RawValue::Null,
            "an absent ItemData is RAW_NULL"
        );
        assert!(rows[0].phys.contains("[@ItemGroupRepeatKey=\"1\"]"));
        assert!(rows[0].phys.starts_with(
            "odm.xml#/ODM/ClinicalData[@StudyOID=\"S1\"]/SubjectData[@SubjectKey=\"101-001\"]"
        ));
    }

    #[test]
    fn counts_and_side_streams_come_from_the_same_read() {
        let dir = scratch("side");
        package(&dir, ODM);
        let source = RaveSource::open(&dir, &declaration()).unwrap();
        let counts = &source.survey().counts;
        assert_eq!(counts.subjects, 2);
        assert_eq!(counts.item_data, 6);
        assert_eq!(counts.audit_records, 4);
        assert_eq!(counts.item_data_without_audit_record, 2);
        assert_eq!(counts.by_transaction.get("Update"), Some(&1));
        assert_eq!(counts.signatures(), 1);
        assert_eq!(source.survey().signed_subjects.len(), 1);
        let streams = source.side_streams();
        assert_eq!(streams.queries.threads, 1);
        assert_eq!(
            streams.queries.messages, 2,
            "the query and the site's response"
        );
        assert_eq!(streams.attributes.by_attribute.get("SDV"), Some(&1));
        assert_eq!(streams.attributes.by_attribute.get("FREEZE"), Some(&1));
        assert_eq!(streams.attributes.by_attribute.get("LOCK"), Some(&1));
        assert_eq!(streams.attributes.by_attribute.get("ESIG"), Some(&1));
        let esig = source
            .survey()
            .side_stream_rows
            .attributes
            .iter()
            .find(|row| row[10] == "ESIG")
            .unwrap();
        assert_eq!(esig[9], "FORM");
        assert_eq!(esig[13], "u1");
        assert_eq!(esig[14], "2024-03-02T10:00:00Z");
    }

    #[test]
    fn a_transactional_file_is_refused() {
        let dir = scratch("transactional");
        package(
            &dir,
            &ODM.replace("FileType=\"Snapshot\"", "FileType=\"Transactional\""),
        );
        let err = RaveSource::open(&dir, &declaration()).unwrap_err();
        assert!(format!("{err:?}").contains("Transactional"));
    }

    #[test]
    fn another_study_or_format_is_refused() {
        let dir = scratch("study");
        package(
            &dir,
            &ODM.replace(
                "StudyOID=\"S1\" MetaDataVersionOID",
                "StudyOID=\"S2\" MetaDataVersionOID",
            ),
        );
        assert!(RaveSource::open(&dir, &declaration()).is_err());
        let dir = scratch("format");
        package(&dir, ODM);
        let text = std::fs::read_to_string(dir.join("package.json")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            text.replace(RAVE_PACKAGE_FORMAT, "other"),
        )
        .unwrap();
        assert!(RaveSource::open(&dir, &declaration()).is_err());
    }
}
