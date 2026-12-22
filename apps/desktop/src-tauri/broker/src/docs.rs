//! Document understanding for files inside granted folders: plain text,
//! Markdown, CSV, logs and JSON; PDF (text per page); Word (.docx);
//! Excel (.xlsx, per sheet); PowerPoint (.pptx, per slide).
//!
//! Reading is in memory only, size-limited and never runs anything inside a
//! document (no macros, scripts, links or embedded objects). Encrypted PDFs
//! are refused (ZENO never asks for a document password). Results carry page
//! (or sheet / slide) numbers so answers can say where something is.

use regex::Regex;
use serde::Serialize;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

/// Largest file read (bytes).
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Largest text kept per document (characters).
pub const MAX_TEXT: usize = 2_000_000;
/// Largest uncompressed XML part read from an Office file.
const MAX_PART: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Doc {
    /// pdf, docx, xlsx, pptx, text
    pub kind: String,
    pub name: String,
    /// One entry per page / sheet / slide (one entry for flat text).
    pub pages: Vec<String>,
    /// "page", "sheet" or "slide".
    pub unit: String,
    /// Sheet names for spreadsheets.
    pub labels: Vec<String>,
}

impl Doc {
    pub fn text(&self) -> String {
        self.pages.join("\n\n")
    }
    pub fn words(&self) -> usize {
        self.pages.iter().map(|p| p.split_whitespace().count()).sum()
    }
    /// "page 3" / "sheet Totals" / "slide 2".
    pub fn place(&self, i: usize) -> String {
        match self.unit.as_str() {
            "sheet" => format!("sheet {}", self.labels.get(i).cloned().unwrap_or_else(|| (i + 1).to_string())),
            u => format!("{u} {}", i + 1),
        }
    }
}

pub const READABLE: &[&str] = &["txt", "md", "markdown", "csv", "tsv", "log", "json", "xml", "ini", "pdf", "docx", "xlsx", "pptx"];

pub fn readable(p: &Path) -> bool {
    p.extension().map(|e| READABLE.contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

/// Read a document. Errors are user-facing sentences.
pub fn read(p: &Path) -> Result<Doc, String> {
    let meta = std::fs::metadata(p).map_err(|e| format!("I can't open it: {e}"))?;
    if meta.len() > MAX_FILE {
        return Err(format!("it's {} MB; I read documents up to {} MB", meta.len() / 1_048_576, MAX_FILE / 1_048_576));
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut d = match ext.as_str() {
        "pdf" => read_pdf(p)?,
        "docx" => read_docx(p)?,
        "xlsx" => read_xlsx(p)?,
        "pptx" => read_pptx(p)?,
        "txt" | "md" | "markdown" | "csv" | "tsv" | "log" | "json" | "xml" | "ini" => {
            let bytes = std::fs::read(p).map_err(|e| format!("I can't read it: {e}"))?;
            Doc { kind: "text".into(), name: String::new(), pages: vec![decode_text(&bytes)], unit: "page".into(), labels: vec![] }
        }
        "doc" | "xls" | "ppt" => return Err("that's an old Office format; save it as .docx/.xlsx/.pptx (or PDF) and I can read it".into()),
        _ => return Err("I can read text, PDF, Word, Excel and PowerPoint files".into()),
    };
    d.name = name;
    let mut total = 0usize;
    for pg in d.pages.iter_mut() {
        if total >= MAX_TEXT {
            pg.clear();
            continue;
        }
        if pg.chars().count() + total > MAX_TEXT {
            *pg = pg.chars().take(MAX_TEXT - total).collect();
        }
        total += pg.chars().count();
    }
    Ok(d)
}

/// UTF-8 (with or without BOM) or UTF-16 LE/BE; otherwise lossy UTF-8.
pub fn decode_text(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let le = b[0] == 0xFF;
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return String::from_utf16_lossy(&u);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    String::from_utf8_lossy(b).to_string()
}

fn read_pdf(p: &Path) -> Result<Doc, String> {
    let doc = lopdf::Document::load(p).map_err(|e| format!("this PDF can't be read ({e})"))?;
    if doc.is_encrypted() {
        return Err("this PDF is password-protected; open it yourself (ZENO never asks for document passwords)".into());
    }
    let pages = doc.get_pages();
    let mut out = Vec::with_capacity(pages.len());
    for (n, _) in pages.iter() {
        let t = doc.extract_text(&[*n]).unwrap_or_default();
        out.push(tidy(&t));
    }
    if out.iter().all(|p| p.trim().is_empty()) && !out.is_empty() {
        return Err("this PDF has no text layer (it's scanned images); ask me to read the screen while it's open instead".into());
    }
    Ok(Doc { kind: "pdf".into(), name: String::new(), pages: out, unit: "page".into(), labels: vec![] })
}

fn zip_part(z: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<String> {
    let f = z.by_name(name).ok()?;
    if f.size() > MAX_PART {
        return None;
    }
    let mut s = String::new();
    f.take(MAX_PART).read_to_string(&mut s).ok()?;
    Some(s)
}

fn open_zip(p: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let f = std::fs::File::open(p).map_err(|e| format!("I can't open it: {e}"))?;
    zip::ZipArchive::new(f).map_err(|_| "it isn't a valid Office file (it may be password-protected or damaged)".to_string())
}

fn read_docx(p: &Path) -> Result<Doc, String> {
    let mut z = open_zip(p)?;
    let xml = zip_part(&mut z, "word/document.xml").ok_or("it has no document body")?;
    Ok(Doc { kind: "docx".into(), name: String::new(), pages: vec![tidy(&ooxml_text(&xml, "w"))], unit: "page".into(), labels: vec![] })
}

fn read_pptx(p: &Path) -> Result<Doc, String> {
    let mut z = open_zip(p)?;
    let mut slides: Vec<(usize, String)> = z
        .file_names()
        .filter_map(|n| n.strip_prefix("ppt/slides/slide").and_then(|r| r.strip_suffix(".xml")).and_then(|d| d.parse::<usize>().ok()).map(|i| (i, n.to_string())))
        .collect();
    slides.sort();
    let pages: Vec<String> = slides.iter().filter_map(|(_, n)| zip_part(&mut z, n)).map(|x| tidy(&ooxml_text(&x, "a"))).collect();
    if pages.is_empty() {
        return Err("it has no slides".into());
    }
    Ok(Doc { kind: "pptx".into(), name: String::new(), pages, unit: "slide".into(), labels: vec![] })
}

fn read_xlsx(p: &Path) -> Result<Doc, String> {
    let mut z = open_zip(p)?;
    let shared: Vec<String> = zip_part(&mut z, "xl/sharedStrings.xml")
        .map(|x| {
            SI.captures_iter(&x).map(|c| unescape(&T_TAG.captures_iter(&c[1]).map(|t| t[1].to_string()).collect::<String>())).collect()
        })
        .unwrap_or_default();
    let wb = zip_part(&mut z, "xl/workbook.xml").unwrap_or_default();
    let names: Vec<String> = SHEET.captures_iter(&wb).map(|c| unescape(&c[1])).collect();
    let mut sheets: Vec<(usize, String)> = z
        .file_names()
        .filter_map(|n| n.strip_prefix("xl/worksheets/sheet").and_then(|r| r.strip_suffix(".xml")).and_then(|d| d.parse::<usize>().ok()).map(|i| (i, n.to_string())))
        .collect();
    sheets.sort();
    let mut pages = Vec::new();
    let mut labels = Vec::new();
    for (i, n) in &sheets {
        let Some(x) = zip_part(&mut z, n) else { continue };
        let mut rows: Vec<String> = Vec::new();
        for r in ROW.captures_iter(&x) {
            let cells: Vec<String> = CELL
                .captures_iter(&r[1])
                .map(|c| {
                    let attrs = c.get(1).map(|m| m.as_str()).unwrap_or("");
                    let body = c.get(2).map(|m| m.as_str()).unwrap_or("");
                    let v = V_TAG.captures(body).map(|v| v[1].to_string()).unwrap_or_default();
                    if attrs.contains("t=\"s\"") {
                        v.parse::<usize>().ok().and_then(|k| shared.get(k).cloned()).unwrap_or_default()
                    } else if attrs.contains("t=\"inlineStr\"") {
                        unescape(&T_TAG.captures_iter(body).map(|t| t[1].to_string()).collect::<String>())
                    } else {
                        unescape(&v)
                    }
                })
                .collect();
            if cells.iter().any(|c| !c.is_empty()) {
                rows.push(cells.join("\t"));
            }
        }
        labels.push(names.get(i - 1).cloned().unwrap_or_else(|| format!("Sheet{i}")));
        pages.push(rows.join("\n"));
    }
    if pages.is_empty() {
        return Err("it has no worksheets".into());
    }
    Ok(Doc { kind: "xlsx".into(), name: String::new(), pages, unit: "sheet".into(), labels })
}

static SI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<si>(.*?)</si>").unwrap());
static T_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<t(?:\s[^>]*)?>(.*?)</t>").unwrap());
static V_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<v>(.*?)</v>").unwrap());
static SHEET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<sheet\s[^>]*name="([^"]*)""#).unwrap());
static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<row[^>]*>(.*?)</row>").unwrap());
static CELL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<c(\s[^>]*?)?(?:/>|>(.*?)</c>)").unwrap());

/// Text of an OOXML part: `<prefix:t>` runs, paragraph ends and tabs/breaks.
pub fn ooxml_text(xml: &str, prefix: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<(/?)([a-zA-Z0-9]+):([a-zA-Z]+)[^>]*?(/?)>").unwrap());
    let mut out = String::new();
    let mut in_t = false;
    let mut last = 0;
    for m in TAG.captures_iter(xml) {
        let all = m.get(0).unwrap();
        if in_t {
            out.push_str(&unescape(&xml[last..all.start()]));
        }
        last = all.end();
        let (close, ns, tag, empty) = (&m[1] == "/", &m[2], &m[3], &m[4] == "/");
        if ns != prefix {
            continue;
        }
        match (tag, close, empty) {
            ("t", false, false) => in_t = true,
            ("t", true, _) => in_t = false,
            ("p", true, _) => out.push('\n'),
            ("tab", _, _) => out.push('\t'),
            ("br" | "cr", _, _) => out.push('\n'),
            _ => {}
        }
    }
    out
}

pub fn unescape(s: &str) -> String {
    static ENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#x[0-9a-fA-F]+|#[0-9]+|amp|lt|gt|quot|apos);").unwrap());
    ENT.replace_all(s, |c: &regex::Captures| {
        let e = &c[1];
        match e {
            "amp" => "&".to_string(),
            "lt" => "<".into(),
            "gt" => ">".into(),
            "quot" => "\"".into(),
            "apos" => "'".into(),
            _ => {
                let n = if let Some(h) = e.strip_prefix("#x") { u32::from_str_radix(h, 16).ok() } else { e[1..].parse().ok() };
                n.and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()
            }
        }
    })
    .to_string()
}

/// Collapse runs of spaces and blank lines.
fn tidy(s: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in s.lines() {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() && out.last().map(|x| x.is_empty()).unwrap_or(true) {
            continue;
        }
        out.push(l);
    }
    out.join("\n").trim().to_string()
}

// ------------------------------------------------------------------ understanding

/// Sentences of a text (simple, language-neutral split).
pub fn sentences(t: &str) -> Vec<String> {
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:[.!?।]+[\s]+|\n{1,})").unwrap());
    SPLIT.split(t).map(|s| s.trim().to_string()).filter(|s| s.split_whitespace().count() >= 3).collect()
}

const STOP: &[&str] = &[
    "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "is", "are", "was", "were", "be", "been", "it", "this", "that", "with", "as", "at", "by",
    "from", "we", "you", "i", "he", "she", "they", "our", "your", "their", "will", "can", "not", "but", "if", "so", "do", "does", "has", "have", "had",
];

/// Extractive summary: the `n` sentences that best cover the document's
/// frequent words, in document order. Used when no AI model is set up.
pub fn summarize(d: &Doc, n: usize) -> Vec<(usize, String)> {
    // Addresses and links say little about the topic: not scored.
    static NOISE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}|\+?\d[\d\s-]{7,}").unwrap());
    let words_of = |s: &str| -> Vec<String> { NOISE.replace_all(s, " ").split(|c: char| !c.is_alphanumeric()).map(|w| w.to_lowercase()).filter(|w| !w.is_empty()).collect() };
    let mut freq: std::collections::HashMap<String, f64> = Default::default();
    let mut all: Vec<(usize, usize, String)> = Vec::new(); // (page, order, sentence)
    for (pi, p) in d.pages.iter().enumerate() {
        for s in sentences(p) {
            for w in words_of(&s).into_iter().filter(|w| w.chars().count() > 2 && !STOP.contains(&w.as_str())) {
                *freq.entry(w).or_default() += 1.0;
            }
            let order = all.len();
            all.push((pi, order, s));
        }
    }
    let max = freq.values().cloned().fold(1.0, f64::max);
    let mut scored: Vec<(f64, usize, usize, String)> = all
        .into_iter()
        .map(|(pi, ord, s)| {
            let ws = words_of(&s);
            let score: f64 = if ws.is_empty() { 0.0 } else { ws.iter().filter_map(|w| freq.get(w)).map(|f| f / max).sum::<f64>() / (ws.len() as f64).sqrt().max(1.0) };
            // Earlier sentences carry the topic a little more.
            (score * (1.0 + 0.3 / (1.0 + ord as f64 / 5.0)), pi, ord, s)
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut top: Vec<(usize, usize, String)> = scored.into_iter().take(n).map(|(_, p, o, s)| (p, o, s)).collect();
    top.sort_by_key(|(_, o, _)| *o);
    top.into_iter().map(|(p, _, s)| (p, s.chars().take(400).collect())).collect()
}

/// Spreadsheet overview: per sheet its size, header row and the totals of
/// numeric columns ("Budget: 2 rows × 2 columns (Item, Cost); Cost total 18500").
pub fn sheet_overview(d: &Doc) -> String {
    let mut parts = Vec::new();
    for (i, p) in d.pages.iter().enumerate() {
        let rows: Vec<Vec<&str>> = p.lines().map(|l| l.split('\t').collect()).collect();
        let label = d.labels.get(i).cloned().unwrap_or_else(|| format!("Sheet {}", i + 1));
        if rows.is_empty() {
            parts.push(format!("{label} is empty"));
            continue;
        }
        let header = &rows[0];
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let data = &rows[1..];
        let mut totals = Vec::new();
        for c in 0..cols {
            let nums: Vec<f64> = data.iter().filter_map(|r| r.get(c)).filter_map(|v| v.replace(',', "").trim().parse::<f64>().ok()).collect();
            if !nums.is_empty() && nums.len() * 2 >= data.len().max(1) {
                let sum: f64 = nums.iter().sum();
                let name = header.get(c).filter(|h| h.parse::<f64>().is_err() && !h.is_empty()).map(|h| h.to_string()).unwrap_or_else(|| format!("column {}", c + 1));
                let sum_s = if sum.fract() == 0.0 { format!("{}", sum as i64) } else { format!("{sum:.2}") };
                totals.push(format!("{name} total {sum_s}"));
            }
        }
        let hdr: Vec<&str> = header.iter().copied().filter(|h| !h.is_empty()).take(8).collect();
        parts.push(format!(
            "{label}: {} data row(s) × {cols} column(s){}{}",
            data.len(),
            if hdr.is_empty() { String::new() } else { format!(" ({})", hdr.join(", ")) },
            if totals.is_empty() { String::new() } else { format!("; {}", totals.join(", ")) }
        ));
    }
    format!("{} has {} sheet(s). {}.", d.name, d.pages.len(), parts.join(". "))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hit {
    pub page: usize,
    pub snippet: String,
}

/// Case-insensitive search; every word of the query must appear in the line.
pub fn search(d: &Doc, query: &str, max: usize) -> Vec<Hit> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    for (pi, p) in d.pages.iter().enumerate() {
        for l in p.lines() {
            let ll = l.to_lowercase();
            if words.iter().all(|w| ll.contains(w.as_str())) {
                out.push(Hit { page: pi, snippet: l.trim().chars().take(240).collect() });
                if out.len() >= max {
                    return out;
                }
            }
        }
    }
    out
}

/// Structured items found in the text: emails, phone numbers, dates,
/// amounts, links. (page, value), de-duplicated.
pub fn extract(d: &Doc, what: &str) -> Vec<(usize, String)> {
    static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
    static PHONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\+\d{1,3}[\s-]?)?(?:\(?\d{2,5}\)?[\s-]?)?\d{3,5}[\s-]?\d{4,6}").unwrap());
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:\d{1,2}[/.-]\d{1,2}[/.-]\d{2,4}|\d{4}-\d{2}-\d{2}|\d{1,2}\s+(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.?,?\s+\d{2,4}|(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.?\s+\d{1,2},?\s+\d{2,4})\b").unwrap()
    });
    static AMOUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:₹|rs\.?|inr|\$|usd|€|eur|£)\s?\d[\d,]*(?:\.\d+)?|\b\d[\d,]*(?:\.\d+)?\s?(?:₹|rs|inr|usd|dollars|rupees|eur|euros)\b").unwrap());
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://[^\s<>()]+").unwrap());
    let re: &Regex = match what {
        "emails" => &EMAIL,
        "phones" => &PHONE,
        "dates" => &DATE,
        "amounts" => &AMOUNT,
        "links" => &LINK,
        _ => return vec![],
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (pi, p) in d.pages.iter().enumerate() {
        for m in re.find_iter(p) {
            let v = m.as_str().trim().trim_end_matches(['.', ',']).to_string();
            if what == "phones" && v.chars().filter(|c| c.is_ascii_digit()).count() < 8 {
                continue;
            }
            if seen.insert(v.to_lowercase()) {
                out.push((pi, v));
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Comparison {
    pub only_a: Vec<String>,
    pub only_b: Vec<String>,
    pub common: usize,
}

/// Line-level comparison (order-insensitive, whitespace-normalised).
pub fn compare(a: &Doc, b: &Doc) -> Comparison {
    let norm = |d: &Doc| -> Vec<String> {
        d.pages.iter().flat_map(|p| p.lines()).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect()
    };
    let (la, lb) = (norm(a), norm(b));
    let sa: std::collections::HashSet<&String> = la.iter().collect();
    let sb: std::collections::HashSet<&String> = lb.iter().collect();
    let mut c = Comparison::default();
    for l in &la {
        if !sb.contains(l) && !c.only_a.contains(l) {
            c.only_a.push(l.clone());
        }
    }
    for l in &lb {
        if !sa.contains(l) && !c.only_b.contains(l) {
            c.only_b.push(l.clone());
        }
    }
    c.common = sa.intersection(&sb).count();
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("zeno-docs-{}", crate::ids::new_id("t")));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    fn office(path: &Path, parts: &[(&str, &str)]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        for (n, c) in parts {
            z.start_file(*n, o).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn word_text_with_paragraphs_tabs_and_entities() {
        let p = tmp("a.docx");
        office(&p, &[("word/document.xml", r#"<w:document><w:body><w:p><w:r><w:t>Invoice &amp; receipt</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Total:</w:t><w:tab/><w:t>₹4,500</w:t></w:r></w:p></w:body></w:document>"#)]);
        let d = read(&p).unwrap();
        assert_eq!(d.kind, "docx");
        assert_eq!(d.pages[0], "Invoice & receipt\nTotal: ₹4,500");
        assert_eq!(extract(&d, "amounts"), vec![(0, "₹4,500".to_string())]);
    }

    #[test]
    fn excel_sheets_with_shared_and_inline_strings() {
        let p = tmp("b.xlsx");
        office(
            &p,
            &[
                ("xl/workbook.xml", r#"<workbook><sheets><sheet name="Budget" sheetId="1"/><sheet name="Notes" sheetId="2"/></sheets></workbook>"#),
                ("xl/sharedStrings.xml", r#"<sst><si><t>Item</t></si><si><t>Rent</t></si></sst>"#),
                ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>Cost</t></is></c></row><row r="2"><c r="A2" t="s"><v>1</v></c><c><v>12000</v></c></row></sheetData></worksheet>"#),
                ("xl/worksheets/sheet2.xml", r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Paid on 05/01/2026</t></is></c></row></sheetData></worksheet>"#),
            ],
        );
        let d = read(&p).unwrap();
        assert_eq!(d.unit, "sheet");
        assert_eq!(d.labels, vec!["Budget", "Notes"]);
        assert_eq!(d.pages[0], "Item\tCost\nRent\t12000");
        assert_eq!(d.place(1), "sheet Notes");
        let o = sheet_overview(&Doc { name: "b.xlsx".into(), ..d.clone() });
        assert!(o.contains("Budget: 1 data row(s) × 2 column(s) (Item, Cost); Cost total 12000"), "{o}");
        assert_eq!(search(&d, "rent", 10), vec![Hit { page: 0, snippet: "Rent\t12000".into() }]);
        assert_eq!(extract(&d, "dates")[0], (1, "05/01/2026".to_string()));
    }

    #[test]
    fn powerpoint_slides_in_order() {
        let p = tmp("c.pptx");
        office(&p, &[("ppt/slides/slide2.xml", "<p:sld><a:p><a:r><a:t>Second</a:t></a:r></a:p></p:sld>"), ("ppt/slides/slide1.xml", "<p:sld><a:p><a:r><a:t>First</a:t></a:r></a:p></p:sld>")]);
        let d = read(&p).unwrap();
        assert_eq!(d.pages, vec!["First", "Second"]);
        assert_eq!(d.place(1), "slide 2");
    }

    #[test]
    fn pdf_text_per_page() {
        use lopdf::content::{Content, Operation};
        use lopdf::{dictionary, Object, Stream};
        let mut doc = lopdf::Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let resources_id = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font_id } });
        let mut kids = vec![];
        for text in ["Quarterly report for the north region", "Revenue grew by twelve percent this quarter"] {
            let content = Content { operations: vec![Operation::new("BT", vec![]), Operation::new("Tf", vec!["F1".into(), 12.into()]), Operation::new("Td", vec![50.into(), 700.into()]), Operation::new("Tj", vec![Object::string_literal(text)]), Operation::new("ET", vec![])] };
            let cid = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let pid = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => cid });
            kids.push(pid.into());
        }
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => 2, "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()] }));
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        let p = tmp("r.pdf");
        doc.save(&p).unwrap();
        let d = read(&p).unwrap();
        assert_eq!(d.kind, "pdf");
        assert_eq!(d.pages.len(), 2);
        assert!(d.pages[1].contains("Revenue grew"), "{:?}", d.pages);
        let h = search(&d, "revenue", 10);
        assert_eq!(h[0].page, 1);
        assert_eq!(d.place(h[0].page), "page 2");
    }

    #[test]
    fn text_encodings_and_limits() {
        assert_eq!(decode_text(&[0xEF, 0xBB, 0xBF, b'h', b'i']), "hi");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
        let p = tmp("x.doc");
        std::fs::write(&p, b"old").unwrap();
        assert!(read(&p).unwrap_err().contains("old Office format"));
        let p = tmp("bad.docx");
        std::fs::write(&p, b"not a zip").unwrap();
        assert!(read(&p).is_err());
    }

    #[test]
    fn summary_search_extract_and_compare() {
        let t = "ZENO is a Windows assistant. ZENO controls apps with permission. The weather was nice. \
                 Every action ZENO takes is verified on the screen. Contact help@example.test or +91 98765 43210. \
                 Read more at https://example.test/docs.";
        let d = Doc { kind: "text".into(), name: "a.txt".into(), pages: vec![t.into()], unit: "page".into(), labels: vec![] };
        let s = summarize(&d, 2);
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|(_, x)| x.contains("ZENO")), "{s:?}");
        assert_eq!(extract(&d, "emails"), vec![(0, "help@example.test".to_string())]);
        assert_eq!(extract(&d, "phones").len(), 1);
        assert_eq!(extract(&d, "links"), vec![(0, "https://example.test/docs".to_string())]);
        let a = Doc { pages: vec!["one\ntwo\nthree".into()], ..d.clone() };
        let b = Doc { pages: vec!["two\nthree\nfour".into()], ..d };
        let c = compare(&a, &b);
        assert_eq!((c.only_a, c.only_b, c.common), (vec!["one".to_string()], vec!["four".to_string()], 2));
    }
}
