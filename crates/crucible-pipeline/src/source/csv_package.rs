//! Two readers of tabular sources, for GATE 1 from the engine host
//! (docs/04 §1.8, docs/03 §14.2).
//!
//! * [`InformSource`], profile `inform`: an Oracle InForm-style export, as the
//!   synthetic set `I_inform` lays it out (docs/25 §5C): a `package.json`
//!   naming one CSV per form, a data dictionary, codelists and an ODM 1.3.2
//!   file. **The shape is unverified against a real InForm export**: the
//!   reader follows the package file of the set, which cites every element.
//!   The CSV files supply the rows. Before a row is read, each CSV header is
//!   checked against the dictionary (same variables, same order), and the ODM
//!   file is read once to count its `ItemGroupData` per form: a CSV whose row
//!   count differs from the ODM is refused.
//! * [`CsvPackageSource`], profile `generic_csv`: a CSV file, a directory of
//!   CSV files (one object per file, named after the file), or the declared
//!   range of a workbook (`[source.excel]`, one object). Nothing is sniffed:
//!   the dialect, the encoding and the range come from the declaration.
//!
//! Both deliver RAW cells and decide nothing about the data (docs/02 §A.3).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use crucible_core::csv::CsvDialect;
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::PlainHasher;
use crucible_core::source::{RowStream, SourceAdapter, SourceDecl, SourceObject};
use crucible_core::taxonomy::{ReasonCode, SourceProfile};
use serde::Deserialize;

use super::csv_export::CsvSource;
use super::excel::ExcelSource;
use super::odm::{scan, DatasetItems, ExtensionAttribute, OdmDeclaration, OdmScan};
use super::profile::PackageFile;

/// The package format of the InForm-style export (docs/25 §5C).
pub const INFORM_PACKAGE_FORMAT: &str = "crucible.inform_like_export.v1";

/// The key columns every InForm-style form file starts with (docs/25 §5C):
/// they place the row in the hierarchy and are not ODM items.
pub const INFORM_KEY_COLUMNS: [&str; 9] = [
    "SITE", "SUBJECT", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ", "RECORDID",
];

fn refused(file: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("{file}: {what}"))
}

/// Hashes the files of a package, sorted by name (docs/04 §1.8).
pub fn hash_files(directory: &Path, names: &[String]) -> Result<Vec<PackageFile>> {
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let mut file = File::open(directory.join(name))
            .map_err(|_| refused(name, "the file of the package cannot be read"))?;
        let mut hasher = PlainHasher::new();
        let mut bytes = 0u64;
        let mut buffer = vec![0u8; 1 << 16];
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|_| refused(name, "the file of the package cannot be read"))?;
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

fn dialect_of(declaration: &SourceDecl) -> CsvDialect {
    declaration.csv_dialect.clone().unwrap_or_default()
}

/// `package.json` of the InForm-style export.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct InformPackage {
    /// [`INFORM_PACKAGE_FORMAT`].
    pub format: String,
    /// `inform`.
    pub source_profile: String,
    /// The study the export declares.
    pub study: String,
    /// The ODM file.
    pub odm: String,
    /// Form → its CSV file.
    pub tables: BTreeMap<String, String>,
    /// The data dictionary.
    pub dictionary: String,
    /// The codelists.
    pub codelists: String,
    /// Other keys of the set (`synthetic`, `citations`, …) are recorded by the
    /// package hash and not read.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// An InForm-style export opened for GATE 1.
#[derive(Debug)]
pub struct InformSource {
    directory: PathBuf,
    package: InformPackage,
    tables: BTreeMap<String, CsvSource>,
    scan: OdmScan,
}

impl InformSource {
    /// Opens the export: reads `package.json`, checks every form file against
    /// the dictionary, and reads the ODM file once for its counts.
    pub fn open(directory: &Path, declaration: &SourceDecl) -> Result<InformSource> {
        declaration.validate()?;
        let text = std::fs::read(directory.join("package.json"))
            .map_err(|_| refused("package.json", "the file cannot be read"))?;
        let package: InformPackage = serde_json::from_slice(&text)
            .map_err(|_| refused("package.json", "it is not the package of an InForm export"))?;
        if package.format != INFORM_PACKAGE_FORMAT || package.source_profile != "inform" {
            return Err(refused(
                "package.json",
                "it does not declare the InForm-style export format",
            ));
        }
        if package.tables.is_empty() {
            return Err(refused("package.json", "it names no form file"));
        }
        let encoding = Encoding::parse(&declaration.encoding)?;
        let dialect = dialect_of(declaration);
        let dictionary = read_dictionary(&directory.join(&package.dictionary), &dialect, encoding)
            .map_err(|_| refused(&package.dictionary, "the data dictionary cannot be read"))?;
        let mut tables = BTreeMap::new();
        let mut items = DatasetItems::default();
        for (form, file) in &package.tables {
            let source = CsvSource::open(&directory.join(file), &dialect, encoding)?;
            let header: Vec<String> = source.columns().into_iter().map(|c| c.name).collect();
            let declared = dictionary.get(form).cloned().unwrap_or_default();
            if header != declared {
                return Err(refused(
                    file,
                    "its columns are not the variables the data dictionary declares for the form, in order",
                ));
            }
            if header.len() < INFORM_KEY_COLUMNS.len()
                || header[..INFORM_KEY_COLUMNS.len()] != INFORM_KEY_COLUMNS
            {
                return Err(refused(
                    file,
                    "it does not start with the key columns of the export",
                ));
            }
            items.declare(form, header[INFORM_KEY_COLUMNS.len()..].iter().cloned());
            tables.insert(form.clone(), source);
        }
        let odm = File::open(directory.join(&package.odm))
            .map_err(|_| refused(&package.odm, "the file cannot be opened"))?;
        // The export carries no record-id attribute on `ItemGroupData`: the
        // declared extension is one it does not use, so none is collected.
        let declaration_odm = OdmDeclaration {
            record_id: ExtensionAttribute {
                namespace: "urn:crucible:inform:none".to_string(),
                local_name: "RecordID".to_string(),
            },
        };
        let scan = scan(BufReader::new(odm), &declaration_odm, &items)?;
        if scan.counts.study_oid != package.study {
            return Err(refused(
                &package.odm,
                "its StudyOID is not the study the package declares",
            ));
        }
        for (form, source) in &tables {
            if scan.item_groups(form) != source.rows() as u64 {
                return Err(refused(
                    &package.tables[form],
                    "its rows differ from the ItemGroupData of the form in the ODM file",
                ));
            }
        }
        Ok(InformSource {
            directory: directory.to_path_buf(),
            package,
            tables,
            scan,
        })
    }

    /// The package file.
    pub fn package(&self) -> &InformPackage {
        &self.package
    }

    /// The counts of the ODM pass.
    pub fn scan(&self) -> &OdmScan {
        &self.scan
    }

    /// Every file of the package, hashed.
    pub fn package_files(&self) -> Result<Vec<PackageFile>> {
        let mut names: Vec<String> = vec![
            "package.json".to_string(),
            self.package.odm.clone(),
            self.package.dictionary.clone(),
            self.package.codelists.clone(),
        ];
        names.extend(self.package.tables.values().cloned());
        if let Some(citations) = self.package.other.get("citations").and_then(|v| v.as_str()) {
            names.push(citations.to_string());
        }
        names.sort();
        names.dedup();
        hash_files(&self.directory, &names)
    }
}

/// The data dictionary: form → its variables, in file order.
fn read_dictionary(
    path: &Path,
    dialect: &CsvDialect,
    encoding: Encoding,
) -> Result<BTreeMap<String, Vec<String>>> {
    let source = CsvSource::open(path, dialect, encoding)?;
    let columns: Vec<String> = source.columns().into_iter().map(|c| c.name).collect();
    let position = |name: &str| columns.iter().position(|column| column == name);
    let (Some(dataset), Some(variable)) = (position("dataset"), position("variable")) else {
        return Err(refused(
            "dictionary",
            "it has no dataset and variable columns",
        ));
    };
    let (rows, _) = crucible_core::source::read_object(&OneCsv(&source), "dictionary")?;
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in rows {
        let text = |index: usize| match row.cells.get(index) {
            Some(crucible_core::canonical::RawValue::Text(text)) => Ok(text.clone()),
            _ => Err(refused(
                "dictionary",
                "a dataset or variable cell is not text",
            )),
        };
        out.entry(text(dataset)?).or_default().push(text(variable)?);
    }
    Ok(out)
}

/// One CSV file seen as an adapter, to read the dictionary with the same
/// decoder as the data.
struct OneCsv<'a>(&'a CsvSource);

impl SourceAdapter for OneCsv<'_> {
    fn profile(&self) -> SourceProfile {
        SourceProfile::Inform
    }
    fn objects(&self) -> Result<Vec<SourceObject>> {
        Ok(Vec::new())
    }
    fn open(&self, _object: &str) -> Result<Box<dyn RowStream + '_>> {
        Ok(Box::new(self.0.stream()))
    }
}

impl SourceAdapter for InformSource {
    fn profile(&self) -> SourceProfile {
        SourceProfile::Inform
    }

    fn objects(&self) -> Result<Vec<SourceObject>> {
        Ok(self
            .tables
            .iter()
            .map(|(form, source)| SourceObject {
                name: form.clone(),
                columns: source.columns(),
                declared_rows: Some(self.scan.item_groups(form)),
            })
            .collect())
    }

    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>> {
        let source = self.tables.get(object).ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound).with_address(format!("source object {object}"))
        })?;
        Ok(Box::new(source.stream()))
    }
}

/// One object of a `generic_csv` source.
#[derive(Debug)]
enum Table {
    Csv(CsvSource),
    Excel(ExcelSource),
}

/// A `generic_csv` source: CSV files or the declared range of a workbook.
#[derive(Debug)]
pub struct CsvPackageSource {
    directory: PathBuf,
    files: Vec<String>,
    tables: BTreeMap<String, Table>,
}

impl CsvPackageSource {
    /// Opens the source at `path`: a `.csv` file, a directory of `.csv` files,
    /// or, with `[source.excel]`, a workbook.
    pub fn open(path: &Path, declaration: &SourceDecl) -> Result<CsvPackageSource> {
        declaration.validate()?;
        let encoding = Encoding::parse(&declaration.encoding)?;
        let dialect = dialect_of(declaration);
        let name_of = |file: &Path| {
            file.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let mut tables = BTreeMap::new();
        let mut files = Vec::new();
        let directory;
        if declaration.excel.is_some() {
            if !path.is_file() {
                return Err(refused(
                    &path.to_string_lossy(),
                    "[source.excel] names a workbook and the path is not a file",
                ));
            }
            directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let source = ExcelSource::open_declared(path, declaration)?;
            files.push(source.file_name().to_string());
            tables.insert(source.sheet().to_string(), Table::Excel(source));
        } else if path.is_file() {
            directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let source = CsvSource::open(path, &dialect, encoding)?;
            files.push(source.file_name().to_string());
            tables.insert(name_of(path), Table::Csv(source));
        } else if path.is_dir() {
            directory = path.to_path_buf();
            let mut paths: Vec<PathBuf> = std::fs::read_dir(path)
                .map_err(|_| refused(&path.to_string_lossy(), "the directory cannot be read"))?
                .flatten()
                .map(|entry| entry.path())
                .filter(|file| {
                    file.is_file()
                        && file
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
                })
                .collect();
            paths.sort();
            if paths.is_empty() {
                return Err(refused(
                    &path.to_string_lossy(),
                    "the directory holds no .csv file",
                ));
            }
            for file in paths {
                let source = CsvSource::open(&file, &dialect, encoding)?;
                files.push(source.file_name().to_string());
                if tables.insert(name_of(&file), Table::Csv(source)).is_some() {
                    return Err(refused(
                        &file.to_string_lossy(),
                        "two files give the same object name",
                    ));
                }
            }
        } else {
            return Err(refused(
                &path.to_string_lossy(),
                "the source path does not exist",
            ));
        }
        Ok(CsvPackageSource {
            directory,
            files,
            tables,
        })
    }

    /// The file that supplies each object.
    pub fn files_by_object(&self) -> BTreeMap<String, String> {
        self.tables
            .iter()
            .map(|(name, table)| {
                let file = match table {
                    Table::Csv(source) => source.file_name().to_string(),
                    Table::Excel(source) => source.file_name().to_string(),
                };
                (name.clone(), file)
            })
            .collect()
    }

    /// `true` when the source is a workbook.
    pub fn is_excel(&self) -> bool {
        self.tables
            .values()
            .any(|table| matches!(table, Table::Excel(_)))
    }

    /// Every file read, hashed.
    pub fn package_files(&self) -> Result<Vec<PackageFile>> {
        hash_files(&self.directory, &self.files)
    }
}

impl SourceAdapter for CsvPackageSource {
    fn profile(&self) -> SourceProfile {
        SourceProfile::GenericCsv
    }

    fn objects(&self) -> Result<Vec<SourceObject>> {
        Ok(self
            .tables
            .iter()
            .map(|(name, table)| {
                let (columns, rows) = match table {
                    Table::Csv(source) => (source.columns(), source.rows()),
                    Table::Excel(source) => (source.columns(), source.rows()),
                };
                SourceObject {
                    name: name.clone(),
                    columns,
                    declared_rows: Some(rows as u64),
                }
            })
            .collect())
    }

    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>> {
        match self.tables.get(object) {
            Some(Table::Csv(source)) => Ok(Box::new(source.stream())),
            Some(Table::Excel(source)) => Ok(Box::new(source.stream())),
            None => Err(CrucibleError::new(ErrorCode::NotFound)
                .with_address(format!("source object {object}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration() -> SourceDecl {
        SourceDecl::default()
    }

    fn inform_set() -> Option<PathBuf> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("testdata")
            .join("I_inform")
            .join("source");
        path.join("package.json").exists().then_some(path)
    }

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("crucible-csv-package-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn the_inform_set_reads_its_three_forms_with_the_odm_counts() {
        let Some(directory) = inform_set() else {
            return;
        };
        let source = InformSource::open(&directory, &declaration()).expect("the set opens");
        let objects = source.objects().unwrap();
        let rows: BTreeMap<String, Option<u64>> = objects
            .iter()
            .map(|object| (object.name.clone(), object.declared_rows))
            .collect();
        assert_eq!(rows["AE"], Some(10));
        assert_eq!(rows["DM"], Some(10));
        assert_eq!(rows["VS"], Some(20));
        let (read, findings) = crucible_core::source::read_object(&source, "VS").unwrap();
        assert_eq!(read.len(), 20);
        assert!(findings.is_empty());
        assert_eq!(source.scan().counts.study_oid, "XP-INFORM-SYN-01");
        assert!(source.package_files().unwrap().len() >= 7);
    }

    #[test]
    fn an_inform_form_that_disagrees_with_its_dictionary_or_odm_is_refused() {
        let Some(original) = inform_set() else {
            return;
        };
        let copy = |name: &str| {
            let directory = scratch(name);
            for entry in walk(&original) {
                let relative = entry.strip_prefix(&original).unwrap();
                let target = directory.join(relative);
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::copy(&entry, &target).unwrap();
            }
            directory
        };
        // A column renamed: the dictionary does not declare it.
        let renamed = copy("renamed");
        let path = renamed.join("data").join("DM.csv");
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replacen("AGE", "AGEX", 1);
        std::fs::write(&path, text).unwrap();
        assert!(InformSource::open(&renamed, &declaration()).is_err());
        // A row dropped: the ODM still has it.
        let short = copy("short");
        let path = short.join("data").join("VS.csv");
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.pop();
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        assert!(InformSource::open(&short, &declaration()).is_err());
    }

    fn walk(directory: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(directory).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else {
                out.push(path);
            }
        }
        out
    }

    #[test]
    fn a_directory_of_csv_files_is_one_object_per_file() {
        let directory = scratch("dir");
        std::fs::write(directory.join("dm.csv"), "USUBJID,AGE\nS1,30\nS2,41\n").unwrap();
        std::fs::write(directory.join("vs.csv"), "USUBJID,SYSBP\nS1,120\n").unwrap();
        std::fs::write(directory.join("notes.txt"), "not read").unwrap();
        let source = CsvPackageSource::open(&directory, &declaration()).unwrap();
        let objects = source.objects().unwrap();
        assert_eq!(
            objects.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
            ["dm", "vs"]
        );
        assert_eq!(objects[0].declared_rows, Some(2));
        let (rows, _) = crucible_core::source::read_object(&source, "vs").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(source.package_files().unwrap().len(), 2);
        // An empty directory and a missing path are refused.
        let empty = scratch("empty");
        assert!(CsvPackageSource::open(&empty, &declaration()).is_err());
        assert!(CsvPackageSource::open(&empty.join("none"), &declaration()).is_err());
    }
}
