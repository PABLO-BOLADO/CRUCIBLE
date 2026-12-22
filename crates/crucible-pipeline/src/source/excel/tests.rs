//! Tests of the Excel adapter (docs/15 test 38: Excel with 1900 and 1904
//! serials, and docs/02 §A.3.1 rules 4 and 6).
//!
//! The workbook is built here, byte by byte, as a **stored** (uncompressed)
//! ZIP archive: no writer crate enters the graph and the fixture is
//! deterministic.

use super::*;

use std::path::PathBuf;

/// A minimal stored ZIP archive.
struct StoredZip {
    entries: Vec<(String, Vec<u8>)>,
}

impl StoredZip {
    fn new() -> StoredZip {
        StoredZip {
            entries: Vec::new(),
        }
    }

    fn add(&mut self, name: &str, data: &str) {
        self.entries
            .push((name.to_string(), data.as_bytes().to_vec()));
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut offsets: Vec<u32> = Vec::new();
        for (name, data) in &self.entries {
            offsets.push(out.len() as u32);
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // stored
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x21u16.to_le_bytes()); // 1980-01-01
            out.extend_from_slice(&crc32(data).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
        }
        let start = out.len() as u32;
        for (index, (name, data)) in self.entries.iter().enumerate() {
            out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x21u16.to_le_bytes());
            out.extend_from_slice(&crc32(data).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&offsets[index].to_le_bytes());
            out.extend_from_slice(name.as_bytes());
        }
        let size = out.len() as u32 - start;
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&start.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = if crc & 1 == 1 { 0xEDB8_8320 } else { 0 };
            crc = (crc >> 1) ^ mask;
        }
    }
    !crc
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
</Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

const WORKBOOK: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Hoja1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;

const WORKBOOK_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

/// Style 1 is a date format, so the reader may classify `C2` as a date; the
/// adapter captures the serial either way (docs/02 §A.3.1 rule 4).
const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy\-mm\-dd"/></numFmts>
  <fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
  <fills count="1"><fill><patternFill patternType="none"/></fill></fills>
  <borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
  <cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
  <cellXfs count="2">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
    <xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>
  </cellXfs>
</styleSheet>"#;

const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="inlineStr"><is><t>USUBJID</t></is></c>
      <c r="B1" t="inlineStr"><is><t>VISIT</t></is></c>
      <c r="C1" t="inlineStr"><is><t>VSDTC</t></is></c>
      <c r="D1" t="inlineStr"><is><t>FLAG</t></is></c>
      <c r="E1" t="inlineStr"><is><t>NOTE</t></is></c>
      <c r="F1" t="inlineStr"><is><t>ISO</t></is></c>
    </row>
    <row r="2">
      <c r="A2" t="inlineStr"><is><t>S1</t></is></c>
      <c r="B2"><v>1</v></c>
      <c r="C2" s="1"><v>44197</v></c>
      <c r="D2" t="b"><v>1</v></c>
      <c r="E2" t="inlineStr"><is><t></t></is></c>
      <c r="F2" t="d"><v>2024-01-31</v></c>
    </row>
    <row r="3">
      <c r="A3" t="inlineStr"><is><t>S2</t></is></c>
      <c r="B3"><v>2.5</v></c>
      <c r="D3" t="b"><v>0</v></c>
      <c r="E3" t="e"><v>#N/A</v></c>
      <c r="F3" t="inlineStr"><is><t>2024-02-01</t></is></c>
    </row>
  </sheetData>
</worksheet>"#;

/// A sheet whose first header cell is a number.
const SHEET_HEADER_NUMBER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1"><v>2024</v></c></row>
    <row r="2"><c r="A2"><v>1</v></c></row>
  </sheetData>
</worksheet>"#;

/// A sheet whose only row is the header.
const SHEET_HEADER_ONLY: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>USUBJID</t></is></c></row>
  </sheetData>
</worksheet>"#;

fn write_workbook(name: &str, sheet: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-pipeline-excel-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut zip = StoredZip::new();
    zip.add("[Content_Types].xml", CONTENT_TYPES);
    zip.add("_rels/.rels", ROOT_RELS);
    zip.add("xl/workbook.xml", WORKBOOK);
    zip.add("xl/_rels/workbook.xml.rels", WORKBOOK_RELS);
    zip.add("xl/styles.xml", STYLES);
    zip.add("xl/worksheets/sheet1.xml", sheet);
    let path = dir.join("vs.xlsx");
    std::fs::write(&path, zip.to_bytes()).unwrap();
    path
}

fn open(name: &str, declaration: &str, system: ExcelDateSystem) -> Result<ExcelSource> {
    let path = write_workbook(name, SHEET);
    let range = ExcelRange::parse(declaration)?;
    ExcelSource::open(&path, &range, system, Encoding::Utf8)
}

#[test]
fn the_declared_range_is_parsed_and_nothing_else() {
    let range = ExcelRange::parse("Hoja1!A1:AZ*").unwrap();
    assert_eq!(range.sheet, "Hoja1");
    assert_eq!(range.first_col, 0);
    assert_eq!(range.first_row, 0);
    assert_eq!(range.last_col, 51);
    assert_eq!(range.last_row, None);

    let range = ExcelRange::parse("Hoja1!B2:D10").unwrap();
    assert_eq!(range.first_col, 1);
    assert_eq!(range.first_row, 1);
    assert_eq!(range.last_col, 3);
    assert_eq!(range.last_row, Some(10));

    // A single column is a declaration like any other.
    let range = ExcelRange::parse("Hoja1!A1:A*").unwrap();
    assert_eq!(range.last_col, 0);

    for declaration in [
        "A1:AZ*",      // no sheet
        "Hoja1!A1",    // no range
        "!A1:B*",      // empty sheet
        "Hoja1!A0:B*", // rows are 1-based
        "Hoja1!A1:0*", // not a column
        "Hoja1!B1:A*", // last column before the first
        "Hoja1!A1:B1", // no data row
    ] {
        let err = ExcelRange::parse(declaration).unwrap_err();
        assert_eq!(
            err.code,
            ErrorCode::InvalidArgument,
            "{declaration} must be refused"
        );
    }
}

#[test]
fn a_workbook_is_read_as_declared() {
    let source = open("declared", "Hoja1!A1:F*", ExcelDateSystem::Excel1900).unwrap();
    assert_eq!(source.sheet(), "Hoja1");
    assert_eq!(source.file_name(), "vs.xlsx");
    assert_eq!(
        source
            .columns()
            .iter()
            .map(|column| column.name.clone())
            .collect::<Vec<_>>(),
        vec!["USUBJID", "VISIT", "VSDTC", "FLAG", "NOTE", "ISO"]
    );
    assert_eq!(source.rows(), 2);

    let mut findings = Vec::new();
    let mut stream = source.stream();
    let first = stream.next_row(&mut findings).unwrap().unwrap();
    assert_eq!(first.read_seq, 0);
    assert_eq!(first.phys, "Hoja1!A2:F2");
    assert_eq!(
        first.cells,
        vec![
            RawValue::Text("S1".to_string()),
            RawValue::Float(1.0),
            // The serial of 2021-01-01 in the 1900 system, never a date.
            RawValue::Float(44197.0),
            RawValue::Bool(true),
            // A text of length 0 is not a null (docs/02 §A.3.1 rule 4e).
            RawValue::Text(String::new()),
            RawValue::Text("2024-01-31".to_string()),
        ]
    );

    let second = stream.next_row(&mut findings).unwrap().unwrap();
    assert_eq!(second.read_seq, 1);
    assert_eq!(second.phys, "Hoja1!A3:F3");
    assert_eq!(
        second.cells,
        vec![
            RawValue::Text("S2".to_string()),
            RawValue::Float(2.5),
            // A cell that holds no value at all.
            RawValue::Null,
            RawValue::Bool(false),
            // An error cell exists with its literal (docs/02 §A.3.1 rule 6).
            RawValue::Error {
                code: RawErrorCode::Other.code(),
                bytes: b"#N/A".to_vec(),
            },
            RawValue::Text("2024-02-01".to_string()),
        ]
    );

    assert!(stream.next_row(&mut findings).unwrap().is_none());
    assert!(findings.is_empty(), "no finding was expected");
}

#[test]
fn the_date_system_is_recorded_and_never_applied() {
    let source = open("1904", "Hoja1!A1:F*", ExcelDateSystem::Excel1904).unwrap();
    assert_eq!(source.date_system(), ExcelDateSystem::Excel1904);
    let mut findings = Vec::new();
    let mut stream = source.stream();
    let first = stream.next_row(&mut findings).unwrap().unwrap();
    // The same serial, whatever the declaration: converting it is a plan
    // operation.
    assert_eq!(first.cells[2], RawValue::Float(44197.0));
}

#[test]
fn the_source_is_opened_from_the_declaration() {
    let path = write_workbook("declared-source", SHEET);
    let declaration = SourceDecl {
        excel: Some(crucible_core::config::ExcelDecl {
            range: "Hoja1!A1:F*".to_string(),
            date_system: "1904".to_string(),
        }),
        ..SourceDecl::default()
    };
    let source = ExcelSource::open_declared(&path, &declaration).unwrap();
    assert_eq!(source.sheet(), "Hoja1");
    assert_eq!(source.date_system(), ExcelDateSystem::Excel1904);
    assert_eq!(source.rows(), 2);

    // A declaration without `source.excel` opens nothing.
    let err = ExcelSource::open_declared(&path, &SourceDecl::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn a_declaration_that_is_not_utf8_is_refused() {
    let path = write_workbook("encoding", SHEET);
    let range = ExcelRange::parse("Hoja1!A1:F*").unwrap();
    let err = ExcelSource::open(
        &path,
        &range,
        ExcelDateSystem::Excel1900,
        Encoding::Windows1252,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn a_sheet_that_is_not_in_the_workbook_is_refused() {
    let path = write_workbook("sheet", SHEET);
    let range = ExcelRange::parse("Otra!A1:F*").unwrap();
    let err =
        ExcelSource::open(&path, &range, ExcelDateSystem::Excel1900, Encoding::Utf8).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

#[test]
fn a_header_that_is_not_a_text_is_refused() {
    let path = write_workbook("header", SHEET_HEADER_NUMBER);
    let range = ExcelRange::parse("Hoja1!A1:A*").unwrap();
    let err =
        ExcelSource::open(&path, &range, ExcelDateSystem::Excel1900, Encoding::Utf8).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

#[test]
fn a_declaration_without_a_data_row_is_refused() {
    let path = write_workbook("no-data-row", SHEET_HEADER_ONLY);
    let range = ExcelRange::parse("Hoja1!A1:A*").unwrap();
    let err =
        ExcelSource::open(&path, &range, ExcelDateSystem::Excel1900, Encoding::Utf8).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

#[test]
fn a_workbook_that_cannot_be_read_is_refused() {
    let dir = std::env::temp_dir().join("crucible-pipeline-excel-broken");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("broken.xlsx");
    std::fs::write(&path, b"not a workbook").unwrap();
    let range = ExcelRange::parse("Hoja1!A1:F*").unwrap();
    let err =
        ExcelSource::open(&path, &range, ExcelDateSystem::Excel1900, Encoding::Utf8).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}
