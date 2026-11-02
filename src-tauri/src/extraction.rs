//! Deterministic, complete-or-fail local Office text. No rendering, network,
//! external relationships, temporary package files or executable content.
use crate::{attachments::limits, db::AppResult};
use calamine::{Data, Reader as WorkbookReader, SheetVisible, Xls, Xlsx};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    io::{Cursor, Read},
};

const MAX_ENTRIES: usize = 2048;
const MAX_ENTRY: u64 = 16 * 1024 * 1024;
const MAX_EXPANDED: u64 = 64 * 1024 * 1024;
const MAX_SHEETS: usize = 128;
const MAX_ROWS: u32 = 100_000;
const MAX_COLS: u32 = 1024;
const MAX_CELLS: u64 = 1_000_000;
const MAX_SLIDES: usize = 512;

#[derive(Debug)]
pub struct Extraction {
    pub extractor: &'static str,
    pub text: String,
    pub metadata: serde_json::Value,
}
struct Text(String);
impl Text {
    fn push(&mut self, value: &str) -> AppResult<()> {
        if self.0.len() + value.len() > limits().max_extraction_bytes {
            return Err("Office extraction exceeds Personal Chat's 2 MiB extracted-text limit. The original file was not partially sent.".into());
        }
        self.0.push_str(value);
        Ok(())
    }
}
fn invalid(error: impl std::fmt::Display) -> String {
    format!("Unreadable or unsupported Office file: {error}")
}

/// Read every entry with an actual byte cap as well as checking the directory.
/// This verifies CRC/declared sizes before a second parser can trust this ZIP.
fn package(bytes: &[u8]) -> AppResult<BTreeMap<String, Vec<u8>>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    if zip.len() > MAX_ENTRIES {
        return Err("Office package contains too many entries".into());
    }
    let mut total = 0u64;
    let mut files = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(invalid)?;
        let name = entry.name().map_err(invalid)?.into_owned();
        if name.starts_with('/')
            || name.contains(['\\', ':', '\0'])
            || name.split('/').any(|p| p == ".." || p == ".")
            || entry.enclosed_name().is_none()
            || entry.is_symlink()
        {
            return Err("Unsafe path in Office package".into());
        }
        if entry.encrypted()
            || entry.size() > MAX_ENTRY
            || total.saturating_add(entry.size()) > MAX_EXPANDED
        {
            return Err("Office package is encrypted or exceeds archive expansion limits".into());
        }
        let mut data = Vec::new();
        entry
            .by_ref()
            .take(MAX_ENTRY + 1)
            .read_to_end(&mut data)
            .map_err(invalid)?;
        if data.len() as u64 != entry.size() {
            return Err("Office package entry exceeds its declared bounds".into());
        }
        total += data.len() as u64;
        if total > MAX_EXPANDED {
            return Err("Office package exceeds archive expansion limits".into());
        }
        if name.ends_with(".xml") || name.ends_with(".rels") {
            validate_xml(&data)?;
        }
        if files.insert(name, data).is_some() {
            return Err("Duplicate Office package entry".into());
        }
    }
    let content_types = files
        .get("[Content_Types].xml")
        .ok_or("Office package has no content types")?;
    ensure_root(content_types, "Types")?;
    let content_types = std::str::from_utf8(content_types).map_err(invalid)?;
    if content_types.contains("macroEnabled")
        || files
            .keys()
            .any(|name| name.to_ascii_lowercase().ends_with("vbaproject.bin"))
    {
        return Err("Macro-enabled Office packages are not supported".into());
    }
    Ok(files)
}

fn ensure_root(bytes: &[u8], expected: &str) -> AppResult<()> {
    let mut reader = Reader::from_reader(bytes);
    loop {
        match reader.read_event().map_err(invalid)? {
            Event::Start(e) | Event::Empty(e) => {
                return if e.local_name().as_ref() == expected {
                    Ok(())
                } else {
                    Err(format!("Unsupported Office XML root; expected {expected}"))
                }
            }
            Event::Eof => return Err("Missing Office XML root".into()),
            _ => {}
        }
    }
}

fn validate_xml(bytes: &[u8]) -> AppResult<()> {
    let text = std::str::from_utf8(bytes).map_err(invalid)?;
    if text
        .chars()
        .any(|character| !valid_xml_character(character))
    {
        return Err("Invalid character in Office XML".into());
    }
    let mut reader = Reader::from_reader(bytes);
    let mut depth = 0usize;
    let mut roots = 0usize;
    loop {
        match reader.read_event().map_err(invalid)? {
            Event::Start(e) => {
                check_xml_counts(&e)?;
                if depth == 0 {
                    roots += 1;
                }
                depth += 1;
                if depth > 128 {
                    return Err("Office XML nesting exceeds limit".into());
                }
                attributes(&e)?;
            }
            Event::Empty(e) => {
                check_xml_counts(&e)?;
                if depth == 0 {
                    roots += 1;
                }
                attributes(&e)?;
            }
            Event::End(_) => {
                depth = depth.checked_sub(1).ok_or("Malformed Office XML")?;
            }
            Event::DocType(_) => {
                return Err("Office XML document types/entities are not supported".into())
            }
            Event::GeneralRef(e) => {
                decode_reference(e.as_ref())?;
            }
            Event::Text(e) if depth == 0 && !e.as_ref().trim().is_empty() => {
                return Err("Text outside Office XML root".into())
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 || roots != 1 {
        return Err("Malformed Office XML document".into());
    }
    Ok(())
}
fn check_xml_counts(e: &BytesStart<'_>) -> AppResult<()> {
    if e.local_name().as_ref() == "sst" {
        let a = attributes(e)?;
        for key in ["count", "uniqueCount"] {
            if a.get(key)
                .is_some_and(|n| n.parse::<u64>().map_or(true, |n| n > MAX_CELLS))
            {
                return Err("Workbook shared-string count exceeds limit".into());
            }
        }
    }
    Ok(())
}

fn attributes(e: &BytesStart<'_>) -> AppResult<BTreeMap<String, String>> {
    e.attributes()
        .map(|a| {
            let a = a.map_err(invalid)?;
            Ok((
                a.key.as_ref().to_owned(),
                a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .map_err(invalid)?
                    .into_owned(),
            ))
        })
        .collect()
}
fn valid_xml_character(character: char) -> bool {
    !matches!(character as u32,0..=8|11..=12|14..=31|0xfffe|0xffff)
}
fn decode_reference(name: &str) -> AppResult<String> {
    let decoded = quick_xml::escape::unescape(&format!("&{name};"))
        .map_err(invalid)?
        .into_owned();
    if decoded
        .chars()
        .any(|character| !valid_xml_character(character))
    {
        return Err("Invalid character reference in Office XML".into());
    }
    Ok(decoded)
}
fn xml_text(bytes: &[u8], docx: bool, out: &mut Text) -> AppResult<()> {
    let mut reader = Reader::from_reader(bytes);
    let mut in_text = false;
    let mut paragraph = Text(String::new());
    let mut heading = None;
    let mut in_table = false;
    let mut first_cell = true;
    loop {
        match reader.read_event().map_err(invalid)? {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name();
                match name.as_ref() {
                    "t" => in_text = true,
                    "tbl" if docx => {
                        in_table = true;
                        out.push("\n[Table]\n")?;
                    }
                    "tr" if docx => first_cell = true,
                    "tc" if docx => {
                        if !first_cell {
                            out.push(" | ")?;
                        }
                        first_cell = false;
                    }
                    "tab" => paragraph.push("\t")?,
                    "br" => paragraph.push("\n")?,
                    "pStyle" if docx => {
                        heading = attributes(&e)?
                            .iter()
                            .find(|(k, _)| k.rsplit(':').next() == Some("val"))
                            .map(|(_, v)| v)
                            .and_then(|v| {
                                v.to_lowercase().strip_prefix("heading").map(str::to_owned)
                            })
                            .and_then(|v| v.parse::<usize>().ok())
                            .filter(|v| (1..=6).contains(v));
                    }
                    _ => {}
                }
            }
            Event::Text(e) if in_text => paragraph.push(e.as_ref())?,
            Event::CData(e) if in_text => paragraph.push(e.as_ref())?,
            Event::GeneralRef(e) if in_text => paragraph.push(&decode_reference(e.as_ref())?)?,
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "p" => {
                    if let Some(level) = heading.take() {
                        out.push(&"#".repeat(level))?;
                        out.push(" ")?;
                    }
                    out.push(&paragraph.0)?;
                    paragraph.0.clear();
                    out.push(if in_table { " " } else { "\n\n" })?;
                }
                "tr" => out.push("\n")?,
                "tbl" => {
                    in_table = false;
                    out.push("\n")?;
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(())
}

fn relationships(bytes: &[u8], prefix: &str) -> AppResult<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    let mut reader = Reader::from_reader(bytes);
    loop {
        match reader.read_event().map_err(invalid)? {
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == "Relationship" => {
                let a = attributes(&e)?;
                if a.get("TargetMode").is_some_and(|v| v == "External") {
                    continue;
                }
                if let (Some(id), Some(target)) = (a.get("Id"), a.get("Target")) {
                    if target.contains([':', '\\']) || target.split('/').any(|v| v == "..") {
                        return Err("Unsafe Office relationship".into());
                    }
                    let path = if target.starts_with('/') {
                        target.trim_start_matches('/').into()
                    } else {
                        format!("{prefix}/{target}")
                    };
                    map.insert(id.clone(), path);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(map)
}
fn escaped(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}
fn dimensions(row: u32, col: u32) -> AppResult<()> {
    if row >= MAX_ROWS || col >= MAX_COLS || (row as u64 + 1) * (col as u64 + 1) > MAX_CELLS {
        return Err("Workbook worksheet dimensions exceed Personal Chat's cell limits".into());
    }
    Ok(())
}
/// Sparse cells are bounded before any rectangular representation is emitted.
/// Starting at A1 preserves leading blanks and absolute column/row positions.
fn sheet(
    out: &mut Text,
    name: &str,
    cells: BTreeMap<(u32, u32), String>,
    total: &mut u64,
) -> AppResult<()> {
    out.push(&format!("\n## Sheet: {}\n\n", escaped(name)))?;
    let max_row = cells.keys().map(|p| p.0).max();
    let max_col = cells.keys().map(|p| p.1).max().unwrap_or(0);
    if let Some(max_row) = max_row {
        dimensions(max_row, max_col)?;
        *total += (max_row as u64 + 1) * (max_col as u64 + 1);
        if *total > MAX_CELLS {
            return Err("Workbook exceeds Personal Chat's total cell limit".into());
        }
        for row in 0..=max_row {
            for col in 0..=max_col {
                if col > 0 {
                    out.push("\t")?;
                }
                if let Some(value) = cells.get(&(row, col)) {
                    out.push(&escaped(value))?;
                }
            }
            out.push("\n")?;
        }
    }
    Ok(())
}

fn xlsx(bytes: &[u8], out: &mut Text) -> AppResult<usize> {
    let mut book = Xlsx::new(Cursor::new(bytes)).map_err(invalid)?;
    let names: Vec<_> = book
        .sheets_metadata()
        .iter()
        .filter(|s| s.visible == SheetVisible::Visible)
        .map(|s| s.name.clone())
        .collect();
    if book.sheets_metadata().len() > MAX_SHEETS {
        return Err("Too many workbook worksheets".into());
    }
    let mut total = 0;
    for name in &names {
        let mut reader = book.worksheet_cells_reader(name).map_err(invalid)?;
        dimensions(reader.dimensions().end.0, reader.dimensions().end.1)?;
        let mut cells = BTreeMap::new();
        let mut count = 0;
        let mut value_bytes = 0;
        while let Some(cell) = reader.next_cell_with_formula().map_err(invalid)? {
            dimensions(cell.pos.0, cell.pos.1)?;
            count += 1;
            if count > MAX_CELLS {
                return Err("Too many workbook cells".into());
            }
            let value = Data::from(cell.value);
            let value = if value == Data::Empty {
                cell.formula.map(|f| format!("={f}")).unwrap_or_default()
            } else {
                value.to_string()
            };
            value_bytes += value.len();
            if value_bytes > limits().max_extraction_bytes {
                return Err("Workbook extraction exceeds Personal Chat's 2 MiB extracted-text limit. The original file was not partially sent.".into());
            }
            if cells.insert(cell.pos, value).is_some() {
                return Err("Duplicate workbook cell".into());
            }
        }
        sheet(out, name, cells, &mut total)?;
    }
    Ok(names.len())
}

/// Calamine eagerly allocates XLS rectangles from BIFF records. Check the
/// Workbook stream first, including declared dimensions and cell coordinates.
fn check_xls(bytes: &[u8]) -> AppResult<()> {
    let mut compound = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(invalid)?;
    let stream_path = if compound.exists("/Workbook") {
        "/Workbook"
    } else {
        "/Book"
    };
    let mut bytes = Vec::new();
    compound
        .open_stream(stream_path)
        .map_err(invalid)?
        .take(MAX_ENTRY + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() as u64 > MAX_ENTRY {
        return Err("XLS workbook stream exceeds limit".into());
    }
    let mut offset = 0;
    let mut records = 0u64;
    let mut sheets = 0;
    let mut max_row = 0;
    let mut max_col = 0;
    let mut rectangle_total = 0u64;
    while offset < bytes.len() {
        if offset + 4 > bytes.len() {
            return Err("Malformed XLS record".into());
        }
        let tag = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        let size = u16::from_le_bytes([bytes[offset + 2], bytes[offset + 3]]) as usize;
        offset += 4;
        let data = bytes
            .get(offset..offset + size)
            .ok_or("Malformed XLS record length")?;
        let u16at = |i| {
            data.get(i..i + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]) as u32)
                .ok_or("Malformed XLS cell")
        };
        let u32at = |i| {
            data.get(i..i + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or("Malformed XLS dimension")
        };
        match tag {
            0x0085 => {
                if size < 8 || u32at(0)? as usize >= bytes.len() {
                    return Err("Malformed XLS sheet offset".into());
                }
                sheets += 1;
                if sheets > MAX_SHEETS {
                    return Err("Too many workbook worksheets".into());
                }
            }
            0x0200 => {
                let (r0, r1, c0, c1) = if size == 10 {
                    (u16at(0)?, u16at(2)?, u16at(4)?, u16at(6)?)
                } else if matches!(size, 14 | 16) {
                    (u32at(0)?, u32at(4)?, u16at(8)?, u16at(10)?)
                } else {
                    return Err("Unsupported XLS dimensions".into());
                };
                if r1 < r0 || c1 < c0 {
                    return Err("Invalid XLS dimensions".into());
                }
                dimensions(r1.saturating_sub(1), c1.saturating_sub(1))?;
            }
            0x0201 | 0x0203 | 0x0204 | 0x00d6 | 0x0205 | 0x027e | 0x00fd | 0x0006 | 0x00bd
            | 0x00be => {
                let row = u16at(0)?;
                let mut col = u16at(2)?;
                if matches!(tag, 0x00bd | 0x00be) {
                    col = col.max(u16at(size.checked_sub(2).ok_or("Malformed XLS cell")?)?);
                }
                dimensions(row, col)?;
                max_row = max_row.max(row);
                max_col = max_col.max(col);
                dimensions(max_row, max_col)?;
            }
            0x000a => {
                rectangle_total += (max_row as u64 + 1) * (max_col as u64 + 1);
                if rectangle_total > MAX_CELLS {
                    return Err("Workbook exceeds total cell limit".into());
                }
                max_row = 0;
                max_col = 0;
            }
            // A corrupt shared-string count can also force eager allocation.
            0x00fc if u32at(4)? as u64 > MAX_CELLS => {
                return Err("Too many XLS shared strings".into())
            }
            _ => {}
        }
        records += 1;
        if records > MAX_CELLS {
            return Err("Too many XLS records".into());
        }
        offset += size;
    }
    Ok(())
}
fn xls(bytes: &[u8], out: &mut Text) -> AppResult<usize> {
    check_xls(bytes)?;
    let mut book = Xls::new(Cursor::new(bytes)).map_err(invalid)?;
    let names: Vec<_> = book
        .sheets_metadata()
        .iter()
        .filter(|s| s.visible == SheetVisible::Visible)
        .map(|s| s.name.clone())
        .collect();
    let mut total = 0;
    for name in &names {
        let values = book.worksheet_range(name).map_err(invalid)?;
        let formulas = book.worksheet_formula(name).map_err(invalid)?;
        let mut cells = BTreeMap::new();
        for (row, col, value) in values.cells() {
            let start = values.start().unwrap_or_default();
            cells.insert(
                (start.0 + row as u32, start.1 + col as u32),
                value.to_string(),
            );
        }
        for (row, col, f) in formulas.used_cells() {
            let start = formulas.start().unwrap_or_default();
            let cell = cells
                .entry((start.0 + row as u32, start.1 + col as u32))
                .or_default();
            if cell.is_empty() {
                *cell = format!("={f}");
            }
        }
        sheet(out, name, cells, &mut total)?;
    }
    Ok(names.len())
}

pub fn extract(name: &str, bytes: &[u8]) -> AppResult<Extraction> {
    // Third-party parsers may panic on malformed legacy records. Bounds above
    // protect allocations; this boundary prevents parser panics escaping IPC.
    std::panic::catch_unwind(|| extract_inner(name, bytes))
        .map_err(|_| "Malformed or unsupported Office file".to_string())?
}
fn extract_inner(name: &str, bytes: &[u8]) -> AppResult<Extraction> {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mut out = Text(String::new());
    let (extractor, count) = if extension == "xls" {
        out.push(&format!("# Workbook: {name}\n"))?;
        ("xls-calamine", xls(bytes, &mut out)?)
    } else {
        let files = package(bytes)?;
        let get = |path: &str| {
            files
                .get(path)
                .map(Vec::as_slice)
                .ok_or_else(|| format!("Office package is missing {path}"))
        };
        match extension.as_str() {
            "docx" => {
                out.push(&format!("# Document: {name}\n\n"))?;
                ensure_root(get("word/document.xml")?, "document")?;
                xml_text(get("word/document.xml")?, true, &mut out)?;
                ("docx-ooxml", 1)
            }
            "xlsx" => {
                ensure_root(get("xl/workbook.xml")?, "workbook")?;
                out.push(&format!("# Workbook: {name}\n"))?;
                ("xlsx-calamine", xlsx(bytes, &mut out)?)
            }
            "pptx" => {
                out.push(&format!("# Presentation: {name}\n"))?;
                ensure_root(get("ppt/presentation.xml")?, "presentation")?;
                ensure_root(get("ppt/_rels/presentation.xml.rels")?, "Relationships")?;
                let rels = relationships(get("ppt/_rels/presentation.xml.rels")?, "ppt")?;
                let mut reader = Reader::from_reader(get("ppt/presentation.xml")?);
                let mut count = 0;
                let mut seen = HashSet::new();
                loop {
                    match reader.read_event().map_err(invalid)? {
                        Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "sldId" => {
                            let a = attributes(&e)?;
                            let path = a
                                .iter()
                                .find(|(key, _)| key.ends_with(":id"))
                                .map(|(_, value)| value)
                                .and_then(|id| rels.get(id))
                                .ok_or("Missing slide relationship")?;
                            if !path.starts_with("ppt/slides/") || !seen.insert(path) {
                                return Err("Invalid slide relationship".into());
                            }
                            count += 1;
                            if count > MAX_SLIDES {
                                return Err("Too many presentation slides".into());
                            }
                            out.push(&format!("\n## Slide {count}\n\n"))?;
                            ensure_root(get(path)?, "sld")?;
                            xml_text(get(path)?, false, &mut out)?;
                        }
                        Event::Eof => break,
                        _ => {}
                    }
                }
                ("pptx-ooxml", count)
            }
            _ => return Err("Unsupported Office format".into()),
        }
    };
    Ok(Extraction {
        extractor,
        text: out.0,
        metadata: json!({"sections":count,"notesIncluded":false}),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    pub fn zip_files(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            writer
                .start_file(
                    *name,
                    zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Deflated),
                )
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }
    const TYPES: &str =
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#;
    pub fn docx(text: &str) -> Vec<u8> {
        zip_files(&[("[Content_Types].xml", TYPES), ("word/document.xml", text)])
    }
    pub fn sample_docx() -> Vec<u8> {
        docx(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Introduction</w:t></w:r></w:p><w:p><w:r><w:t>Exact &amp; café</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#,
        )
    }
    pub fn sample_xlsx(sheet1: &str) -> Vec<u8> {
        zip_files(&[
            ("[Content_Types].xml", TYPES),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="book" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Responses" sheetId="1" r:id="s1"/><sheet name="Summary" sheetId="2" r:id="s2"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="s1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="s2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#,
            ),
            ("xl/worksheets/sheet1.xml", sheet1),
            (
                "xl/worksheets/sheet2.xml",
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>8.75</v></c></row></sheetData></worksheet>"#,
            ),
        ])
    }
    pub const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="B1" t="inlineStr"><is><t>Name</t></is></c><c r="D1" t="b"><v>1</v></c></row><row r="2"><c r="B2" t="inlineStr"><is><t xml:space="preserve">Ana&#9;line&#10;back\slash&#13;</t></is></c><c r="C2"><f>1+2</f><v>3</v></c><c r="D2"><f>2+3</f></c></row></sheetData></worksheet>"#;
    pub fn pptx(first: &str) -> Vec<u8> {
        zip_files(&[
            ("[Content_Types].xml", TYPES),
            (
                "ppt/presentation.xml",
                r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="1" r:id="second"/><p:sldId id="2" r:id="first"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="first" Target="slides/slide1.xml"/><Relationship Id="second" Target="slides/slide2.xml"/></Relationships>"#,
            ),
            ("ppt/slides/slide2.xml", first),
            (
                "ppt/slides/slide1.xml",
                r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:p><a:r><a:t>Last slide</a:t></a:r></a:p></p:sld>"#,
            ),
        ])
    }
    pub const SLIDE: &str = r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:p><a:r><a:t>First slide</a:t></a:r></a:p><a:p><a:r><a:t>Bullet</a:t></a:r></a:p></p:sld>"#;
    fn record(out: &mut Vec<u8>, tag: u16, data: &[u8]) {
        out.extend(tag.to_le_bytes());
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(data);
    }
    pub fn sample_xls(rows: u32, cols: u16) -> Vec<u8> {
        let mut globals = Vec::new();
        record(&mut globals, 0x0809, &[0, 6, 5, 0]);
        let mut sheet = Vec::new();
        record(&mut sheet, 0x0809, &[0, 6, 16, 0]);
        let mut dims = vec![];
        dims.extend(0u32.to_le_bytes());
        dims.extend(rows.to_le_bytes());
        dims.extend(0u16.to_le_bytes());
        dims.extend(cols.to_le_bytes());
        dims.extend([0, 0]);
        record(&mut sheet, 0x0200, &dims);
        let mut number = vec![0, 0, 1, 0, 0, 0];
        number.extend(42.5f64.to_le_bytes());
        record(&mut sheet, 0x0203, &number);
        record(&mut sheet, 0x0205, &[1, 0, 0, 0, 0, 0, 1, 0]);
        record(&mut sheet, 0x000a, &[]);
        let mut bound = vec![];
        bound.extend(0u32.to_le_bytes());
        bound.extend([0, 0, 4, 0]);
        bound.extend(b"Data");
        let position = (globals.len() + bound.len() + 4 + 4) as u32;
        bound[0..4].copy_from_slice(&position.to_le_bytes());
        record(&mut globals, 0x0085, &bound);
        record(&mut globals, 0x000a, &[]);
        globals.extend(sheet);
        let mut compound = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
        compound
            .create_stream("/Workbook")
            .unwrap()
            .write_all(&globals)
            .unwrap();
        compound.into_inner().into_inner()
    }
    #[test]
    fn docx_preserves_headings_paragraphs_tables_and_ignores_external_relationships() {
        let bytes = sample_docx();
        let text = extract("report.DOCX", &bytes).unwrap().text;
        assert!(
            text.contains("## Introduction\n\nExact & café\n\n\n[Table]\nA  | B"),
            "{text}"
        );
        assert_eq!(text, extract("report.DOCX", &bytes).unwrap().text);
        let external = zip_files(&[
            ("[Content_Types].xml", TYPES),
            (
                "word/document.xml",
                r#"<document><p><hyperlink><t>Link text</t></hyperlink></p></document>"#,
            ),
            (
                "word/_rels/document.xml.rels",
                r#"<Relationships><Relationship Id="external" TargetMode="External" Target="https://127.0.0.1:9/never-fetch"/></Relationships>"#,
            ),
        ]);
        assert!(extract("link.docx", &external)
            .unwrap()
            .text
            .contains("Link text"));
    }
    #[test]
    fn workbook_preserves_sheets_positions_types_formulas_and_escapes() {
        let text = extract("survey.xlsx", &sample_xlsx(SHEET)).unwrap().text;
        assert!(
            text.contains("\tName\t\ttrue\n\tAna\\tline\\nback\\\\slash\\r\t3\t=2+3\n"),
            "{text}"
        );
        assert!(text.find("Responses").unwrap() < text.find("Summary").unwrap());
        assert!(text.contains("8.75"));
        let text = extract("survey.xls", &sample_xls(2, 2)).unwrap().text;
        assert!(text.contains("\t42.5\ntrue\t\n"), "{text}");
    }
    #[test]
    fn presentation_uses_relationship_slide_order_and_paragraph_boundaries() {
        let text = extract("deck.pptx", &pptx(SLIDE)).unwrap().text;
        assert!(
            text.contains("## Slide 1\n\nFirst slide\n\nBullet\n\n"),
            "{text}"
        );
        assert!(text.contains("## Slide 2\n\nLast slide"));
    }
    #[test]
    fn rejects_malformed_encrypted_macro_and_unsafe_packages() {
        for (name, bytes) in [
            ("x.docx", b"not zip".to_vec()),
            ("x.docx", docx("<unrelated/>")),
            (
                "x.docx",
                docx("<document><p><t>bad\0text</t></p></document>"),
            ),
            ("x.docx", docx("<document><p><t>&#0;</t></p></document>")),
            ("x.xlsx", sample_xlsx("<worksheet><a></worksheet>")),
            ("x.pptx", pptx("<bad>")),
            (
                "x.docx",
                docx("<!DOCTYPE a [<!ENTITY x SYSTEM 'file:///secret'>]><a/>"),
            ),
            ("x.xls", b"bad CFB".to_vec()),
        ] {
            assert!(extract(name, &bytes).is_err(), "{name}");
        }
        for path in [
            "../escape",
            "/absolute",
            "word/../escape",
            "C:/escape",
            "word\\escape",
        ] {
            let bytes = zip_files(&[("[Content_Types].xml", TYPES), (path, "bad")]);
            assert!(extract("x.docx", &bytes).is_err(), "{path}");
        }
        assert!(extract(
            "x.docx",
            &zip_files(&[
                ("[Content_Types].xml", TYPES),
                ("word/vbaProject.bin", "no execution")
            ])
        )
        .is_err());
    }
    #[test]
    fn rejects_archive_expansion_dimensions_and_extraction_overflow_without_prefixes() {
        let huge = "x".repeat(MAX_ENTRY as usize + 1);
        assert!(extract("x.docx", &docx(&huge))
            .unwrap_err()
            .contains("archive expansion"));
        let text = "x".repeat(limits().max_extraction_bytes);
        let xml = format!("<document><p><t>{text}</t></p></document>");
        assert!(extract("x.docx", &docx(&xml))
            .unwrap_err()
            .contains("2 MiB"));
        let xml = format!("<sld><p><t>{text}</t></p></sld>");
        assert!(extract("x.pptx", &pptx(&xml))
            .unwrap_err()
            .contains("2 MiB"));
        let xml=format!("<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>{text}</t></is></c></row></sheetData></worksheet>");
        assert!(extract("x.xlsx", &sample_xlsx(&xml))
            .unwrap_err()
            .contains("2 MiB"));
        assert!(extract("x.xls", &sample_xls(1_000_000, 1000))
            .unwrap_err()
            .contains("dimensions"));
        let xml = r#"<worksheet><dimension ref="A1:XFD1048576"/><sheetData><row r="1048576"><c r="XFD1048576"><v>1</v></c></row></sheetData></worksheet>"#;
        assert!(extract("x.xlsx", &sample_xlsx(xml))
            .unwrap_err()
            .contains("dimensions"));
        let entries: Vec<_> = (0..MAX_ENTRIES + 1).map(|i| format!("{i}.txt")).collect();
        let files: Vec<_> = entries.iter().map(|n| (n.as_str(), "")).collect();
        assert!(package(&zip_files(&files))
            .unwrap_err()
            .contains("too many"));
    }
    #[test]
    fn encrypted_zip_flags_and_declared_shared_string_allocation_are_rejected() {
        let mut encrypted = sample_docx();
        for index in 0..encrypted.len().saturating_sub(10) {
            if encrypted[index..].starts_with(b"PK\x03\x04") {
                encrypted[index + 6] |= 1;
            }
            if encrypted[index..].starts_with(b"PK\x01\x02") {
                encrypted[index + 8] |= 1;
            }
        }
        assert!(extract("encrypted.docx", &encrypted).is_err());
        let package = zip_files(&[
            ("[Content_Types].xml", TYPES),
            (
                "xl/sharedStrings.xml",
                r#"<sst uniqueCount="18446744073709551615"/>"#,
            ),
        ]);
        assert!(extract("oversized.xlsx", &package)
            .unwrap_err()
            .contains("shared-string"));
        assert_eq!(
            escaped("tab\tline\ncarriage\r\\"),
            r"tab\tline\ncarriage\r\\"
        );
    }
}
