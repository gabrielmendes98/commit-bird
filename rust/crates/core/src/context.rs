//! Reference context: the document library and shared notes
//! (`src/context-files.ts`) and document text extraction
//! (`src/context-extraction.ts`).
//!
//! The library keeps the original files: `context-files.json` (an array of
//! `{ id, name, path, size, addedAt, text?, error? }`, where `text` is the
//! snapshot taken at import) and `context-text.json` (a JSON string). Electron's
//! file picker is replaced by [`ContextLibrary::add_paths`].

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Cursor, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use quick_xml::NsReader;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::history::{iso_string, now_ms};
use crate::paths::{PreparedWrite, prepare_write, write_file_atomic};
use crate::text::{js_cmp, js_len, js_trim};

/// File types the library imports (`CONTEXT_EXTENSIONS`).
pub const CONTEXT_EXTENSIONS: &[&str] = &[
    "pdf", "docx", "pptx", "txt", "md", "csv", "json", "js", "jsx", "ts", "tsx", "py", "java", "c",
    "cpp", "h", "hpp", "cs", "go", "rs", "rb", "sh", "sql", "html", "css", "yaml", "yml", "xml",
    "swift", "kt",
];
/// Limit on one document's text and on everything sent as context (UTF-16 units).
pub const MAX_CONTEXT_CHARACTERS: usize = 120_000;
/// Limit on a document file, and on the expanded XML read from a DOCX or PPTX.
pub const MAX_DOCUMENT_BYTES: u64 = 20 * 1024 * 1024;

pub const CONTEXT_FILES_FILE: &str = "context-files.json";
pub const CONTEXT_TEXT_FILE: &str = "context-text.json";

/// The message of the `TypeError` thrown by `new TextDecoder("utf-8", { fatal: true })`.
const INVALID_UTF8: &str = "The encoded data was not valid for encoding utf-8";
const CONTEXT_LIMIT: &str = "Document exceeds the 120,000-character context limit.";
const NO_TEXT: &str = "No readable text found. Scanned PDFs need OCR before importing.";
/// pdf.js's message for a file it cannot parse.
const INVALID_PDF: &str = "Invalid PDF structure.";

const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const DRAWING_NS: [&str; 2] = [
    "http://schemas.openxmlformats.org/drawingml/2006/main",
    "http://purl.oclc.org/ooxml/drawingml/main",
];
const RELATIONSHIP_NS: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];
/// Deeper nesting is rejected instead of risking the stack (JS threw a RangeError).
const MAX_XML_DEPTH: usize = 256;

// ---------------------------------------------------------------------------
// Extraction

/// What a document is known by in the library: its absolute path.
pub fn document_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// The name a document with this key is listed under.
pub fn document_name(key: &str) -> String {
    Path::new(key)
        .file_name()
        .map_or_else(|| key.to_string(), |name| name.to_string_lossy().into_owned())
}

/// A document that was read and is not in the library yet, see [`ContextLibrary::add`].
#[derive(Debug)]
pub struct Document {
    key: String,
    /// Its text and size, or why it cannot be used.
    read: Result<(String, u64), String>,
}

impl Document {
    /// Reads the document with this key. It can take seconds and uses nothing of the library, so
    /// it can run on any thread.
    pub fn read(key: &str) -> Self {
        let read = extract_text(key).and_then(|text| {
            let size = fs::metadata(key).map_err(|error| error.to_string())?.len();
            Ok((text, size))
        });
        Self { key: key.to_string(), read }
    }

    /// One that could not even be tried.
    pub fn failed(key: &str, error: &str) -> Self {
        Self { key: key.to_string(), read: Err(error.to_string()) }
    }
}

/// `extractContextDocument`: the trimmed text of a PDF, DOCX, PPTX or UTF-8
/// text/code file, with the original's limits and messages.
pub fn extract_text(path: impl AsRef<Path>) -> Result<String, String> {
    let path = path.as_ref();
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !CONTEXT_EXTENSIONS.contains(&extension.as_str()) {
        return Err("Unsupported document format.".into());
    }
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("Choose a document file.".into());
    }
    if metadata.len() > MAX_DOCUMENT_BYTES {
        return Err("Documents must be 20 MB or smaller.".into());
    }
    let data = fs::read(path).map_err(|error| error.to_string())?;
    let text = match extension.as_str() {
        "pdf" => extract_pdf(&data)?,
        "docx" => extract_docx(&data)?,
        "pptx" => extract_pptx(&data)?,
        _ => {
            // Reject binary files masquerading as text instead of passing garbage to the agent.
            let text = decode_utf8(data)?;
            if text.contains('\0') {
                return Err("Use a UTF-8 text document.".into());
            }
            text
        }
    };
    let text = js_trim(&text);
    if text.is_empty() {
        return Err(NO_TEXT.into());
    }
    if js_len(text) > MAX_CONTEXT_CHARACTERS {
        return Err(CONTEXT_LIMIT.into());
    }
    Ok(text.to_string())
}

/// Strict UTF-8 like `TextDecoder("utf-8", { fatal: true })`, which also drops
/// a leading byte order mark.
fn decode_utf8(bytes: Vec<u8>) -> Result<String, String> {
    let mut text = String::from_utf8(bytes).map_err(|_| INVALID_UTF8.to_string())?;
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Ok(text)
}

/// PDF text via `pdf-extract`. Like pdf.js, a file whose cross-reference table
/// does not match its objects (common after line-ending conversion) is read
/// again with a table rebuilt from its `N G obj` markers.
fn extract_pdf(data: &[u8]) -> Result<String, String> {
    pdf_text(data)
        .or_else(|()| {
            rebuild_pdf_xref(data)
                .ok_or(())
                .and_then(|repaired| pdf_text(&repaired))
        })
        .map_err(|()| INVALID_PDF.to_string())
}

fn pdf_text(data: &[u8]) -> Result<String, ()> {
    // pdf-extract panics on some malformed files; that must not take the app down.
    match std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(data)) {
        Ok(Ok(text)) => Ok(text),
        _ => Err(()),
    }
}

/// Append a fresh cross-reference table and trailer listing every `N G obj`
/// found in the file (the last definition of a number wins, as in incremental
/// updates). `None` when there are no objects or no `/Root`.
fn rebuild_pdf_xref(data: &[u8]) -> Option<Vec<u8>> {
    static OBJECT: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new(r"(?-u)(?:^|[\x00\t\n\x0C\r ])(\d{1,10})[\x00\t\n\x0C\r ]+(\d{1,5})[\x00\t\n\x0C\r ]+obj\b").expect("valid expression")
    });
    static REFERENCE: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new(r"(?-u)/(Root|Info)[\x00\t\n\x0C\r ]*(\d{1,10})[\x00\t\n\x0C\r ]+(\d{1,5})[\x00\t\n\x0C\r ]+R\b").expect("valid expression")
    });
    let number = |bytes: &[u8]| std::str::from_utf8(bytes).ok()?.parse::<u32>().ok();
    let mut objects: BTreeMap<u32, (u32, usize)> = BTreeMap::new();
    for captures in OBJECT.captures_iter(data) {
        let (Some(id), Some(generation), Some(start)) =
            (number(&captures[1]), number(&captures[2]), captures.get(1))
        else {
            continue;
        };
        if generation <= 65_535 {
            objects.insert(id, (generation, start.start()));
        }
    }
    let mut trailer = String::new();
    for name in ["Root", "Info"] {
        if let Some(captures) = REFERENCE
            .captures_iter(data)
            .filter(|captures| &captures[1] == name.as_bytes())
            .last()
        {
            trailer.push_str(&format!(
                " /{name} {} {} R",
                number(&captures[2])?,
                number(&captures[3])?
            ));
        }
    }
    if !trailer.contains("/Root") {
        return None;
    }
    let size = objects.keys().next_back()?.checked_add(1)?;
    let mut out = data.to_vec();
    out.push(b'\n');
    let start = out.len();
    out.extend_from_slice(format!("xref\n0 {size}\n").as_bytes());
    for id in 0..size {
        let line = match objects.get(&id) {
            Some((generation, offset)) if id != 0 => format!("{offset:010} {generation:05} n\r\n"),
            _ if id == 0 => "0000000000 65535 f\r\n".to_string(),
            _ => "0000000000 00000 f\r\n".to_string(),
        };
        out.extend_from_slice(line.as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size}{trailer} >>\nstartxref\n{start}\n%%EOF\n").as_bytes(),
    );
    Some(out)
}

/// Entries of an Office document, with the expanded size counted across every
/// part read so a small archive cannot inflate past [`MAX_DOCUMENT_BYTES`].
struct OfficeArchive<'a> {
    archive: zip::ZipArchive<Cursor<&'a [u8]>>,
    expanded: u64,
    kind: &'static str,
}

impl<'a> OfficeArchive<'a> {
    fn open(data: &'a [u8], kind: &'static str) -> Result<Self, String> {
        let archive = zip::ZipArchive::new(Cursor::new(data)).map_err(|error| error.to_string())?;
        Ok(Self {
            archive,
            expanded: 0,
            kind,
        })
    }

    /// `zip.file(name)`: a file entry (not a folder) with exactly this name.
    fn has_file(&mut self, name: &str) -> bool {
        self.archive
            .by_name(name)
            .is_ok_and(|entry| !entry.is_dir())
    }

    fn names(&self) -> Vec<String> {
        self.archive
            .file_names()
            .filter_map(Result::ok)
            .map(|name| name.into_owned())
            .collect()
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let mut entry = self
            .archive
            .by_name(name)
            .map_err(|error| error.to_string())?;
        let mut contents = Vec::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let count = entry.read(&mut buffer).map_err(|error| error.to_string())?;
            if count == 0 {
                return Ok(contents);
            }
            self.expanded += count as u64;
            if self.expanded > MAX_DOCUMENT_BYTES {
                return Err(format!("Expanded {} content exceeds 20 MB.", self.kind));
            }
            contents.extend_from_slice(&buffer[..count]);
        }
    }

    /// Strict UTF-8, no document type declarations (they enable entity
    /// expansion), well-formed XML.
    fn read_xml(&mut self, name: &str) -> Result<XmlElement, String> {
        let xml = decode_utf8(self.read(name)?)?;
        static DOCTYPE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)<!DOCTYPE").expect("valid expression"));
        if DOCTYPE.is_match(&xml) {
            return Err(format!(
                "{} XML must not contain a document type declaration.",
                self.kind
            ));
        }
        parse_xml(&xml).map_err(|error| format!("Invalid XML in {name}: {error}"))
    }
}

/// Word text: every paragraph ends with a line break, tabs and breaks are kept,
/// deleted revisions are skipped. Headers, footers, footnotes and endnotes follow
/// in name order.
fn extract_docx(data: &[u8]) -> Result<String, String> {
    let mut archive = OfficeArchive::open(data, "DOCX")?;
    if !archive.has_file("word/document.xml") {
        return Err("Invalid DOCX: no document content found.".into());
    }
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^word/(?:document|header[0-9]+|footer[0-9]+|footnotes|endnotes)\.xml$")
            .expect("valid expression")
    });
    let mut parts: Vec<String> = archive
        .names()
        .into_iter()
        .filter(|name| PART.is_match(name))
        .collect();
    parts.sort_by(|a, b| js_cmp(a, b));
    parts.dedup();
    let mut texts = Vec::with_capacity(parts.len());
    for name in parts {
        let document = archive.read_xml(&name)?;
        texts.push(read_word_node(&document));
    }
    Ok(texts.join("\n"))
}

fn read_word_node(element: &XmlElement) -> String {
    if element.namespace.as_deref() == Some(WORD_NS) {
        match element.local.as_str() {
            "del" => return String::new(),
            "t" => return element.text_content(),
            "tab" => return "\t".into(),
            "br" | "cr" => return "\n".into(),
            _ => {}
        }
    }
    let mut text: String = element.child_elements().map(read_word_node).collect();
    if element.local == "p" {
        text.push('\n');
    }
    text
}

/// PowerPoint text in presentation order. Slide file names do not define the
/// order: `ppt/presentation.xml` lists slide ids, resolved through
/// `ppt/_rels/presentation.xml.rels`. Notes, hidden parts and unlisted slides are
/// never read. Each slide with text becomes `Slide <n>\n<text>`.
fn extract_pptx(data: &[u8]) -> Result<String, String> {
    fn read(archive: &mut OfficeArchive, name: &str) -> Result<XmlElement, String> {
        if !archive.has_file(name) {
            return Err(format!("Invalid PPTX: missing {name}."));
        }
        archive.read_xml(name)
    }
    let mut archive = OfficeArchive::open(data, "PPTX")?;
    let presentation = read(&mut archive, "ppt/presentation.xml")?;
    let relationships = read(&mut archive, "ppt/_rels/presentation.xml.rels")?;
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    for relation in relationships.descendants("Relationship") {
        if relation.attribute("TargetMode") == "External"
            || !relation.attribute("Type").ends_with("/slide")
        {
            continue;
        }
        let target = relation.attribute("Target");
        let resolved = posix_normalize(&match target.strip_prefix('/') {
            Some(absolute) => absolute.to_string(),
            None => format!("ppt/{target}"),
        });
        let valid = resolved
            .strip_prefix("ppt/slides/")
            .and_then(|file| file.strip_suffix(".xml"))
            .is_some_and(|stem| !stem.is_empty() && !stem.contains('/'));
        if !valid {
            return Err("Invalid PPTX slide relationship.".into());
        }
        targets.insert(relation.attribute("Id").to_string(), resolved);
    }
    let slides = presentation.descendants("sldId");
    if slides.is_empty() {
        return Err("Invalid PPTX: no slides found.".into());
    }
    let mut texts: Vec<String> = Vec::new();
    let mut characters = 0;
    for (index, slide) in slides.iter().enumerate() {
        let id = RELATIONSHIP_NS
            .iter()
            .map(|namespace| slide.attribute_ns(namespace, "id"))
            .find(|id| !id.is_empty());
        let Some(target) = id.and_then(|id| targets.get(id)) else {
            return Err("Invalid PPTX: unresolved slide relationship.".into());
        };
        let target = target.clone();
        let text = js_trim(&read_drawing_node(&read(&mut archive, &target)?)).to_string();
        if text.is_empty() {
            continue;
        }
        let section = format!("Slide {}\n{text}", index + 1);
        characters += js_len(&section) + if texts.is_empty() { 0 } else { 2 };
        if characters > MAX_CONTEXT_CHARACTERS {
            return Err(CONTEXT_LIMIT.into());
        }
        texts.push(section);
    }
    Ok(texts.join("\n\n"))
}

fn read_drawing_node(element: &XmlElement) -> String {
    let drawing = element
        .namespace
        .as_deref()
        .is_some_and(|namespace| DRAWING_NS.contains(&namespace));
    if drawing {
        match element.local.as_str() {
            "t" => return element.text_content(),
            "br" => return "\n".into(),
            _ => {}
        }
    }
    let mut text: String = element.child_elements().map(read_drawing_node).collect();
    if drawing && element.local == "p" {
        text.push('\n');
    }
    text
}

/// Node's `path.posix.normalize`.
fn posix_normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            segment => parts.push(segment),
        }
    }
    let mut body = parts.join("/");
    if body.is_empty() {
        return if absolute {
            "/".into()
        } else if trailing {
            "./".into()
        } else {
            ".".into()
        };
    }
    if trailing {
        body.push('/');
    }
    if absolute { format!("/{body}") } else { body }
}

// ---------------------------------------------------------------------------
// A minimal namespace-aware DOM, enough for the original's xmldom traversal.

enum XmlNode {
    Element(XmlElement),
    Text(String),
}

struct XmlAttribute {
    qualified: String,
    namespace: Option<String>,
    local: String,
    value: String,
}

struct XmlElement {
    namespace: Option<String>,
    local: String,
    attributes: Vec<XmlAttribute>,
    children: Vec<XmlNode>,
}

impl XmlElement {
    /// `getAttribute(qualifiedName)`: `""` when absent.
    fn attribute(&self, qualified: &str) -> &str {
        self.attributes
            .iter()
            .find(|attribute| attribute.qualified == qualified)
            .map_or("", |attribute| attribute.value.as_str())
    }

    /// `getAttributeNS(namespace, localName)`: `""` when absent.
    fn attribute_ns(&self, namespace: &str, local: &str) -> &str {
        self.attributes
            .iter()
            .find(|attribute| {
                attribute.namespace.as_deref() == Some(namespace) && attribute.local == local
            })
            .map_or("", |attribute| attribute.value.as_str())
    }

    fn child_elements(&self) -> impl Iterator<Item = &XmlElement> {
        self.children.iter().filter_map(|child| match child {
            XmlNode::Element(element) => Some(element),
            XmlNode::Text(_) => None,
        })
    }

    /// `textContent`: all descendant text and CDATA (comments and processing
    /// instructions are not kept in the tree).
    fn text_content(&self) -> String {
        let mut text = String::new();
        fn collect(element: &XmlElement, text: &mut String) {
            for child in &element.children {
                match child {
                    XmlNode::Text(value) => text.push_str(value),
                    XmlNode::Element(element) => collect(element, text),
                }
            }
        }
        collect(self, &mut text);
        text
    }

    /// `getElementsByTagNameNS("*", local)` on the document: this element and its
    /// descendants with that local name, in document order.
    fn descendants(&self, local: &str) -> Vec<&XmlElement> {
        fn collect<'e>(element: &'e XmlElement, local: &str, found: &mut Vec<&'e XmlElement>) {
            if element.local == local {
                found.push(element);
            }
            for child in element.child_elements() {
                collect(child, local, found);
            }
        }
        let mut found = Vec::new();
        collect(self, local, &mut found);
        found
    }
}

/// Parse a well-formed document and return its root element. Like xmldom with
/// `onErrorStopParsing`, mismatched or unclosed tags, undefined entities,
/// content outside the root and a missing root are errors. Unbound prefixes
/// resolve to no namespace, as in xmldom.
fn parse_xml(xml: &str) -> Result<XmlElement, String> {
    let mut reader = NsReader::from_str(xml);
    let mut stack: Vec<XmlElement> = Vec::new();
    let mut root: Option<XmlElement> = None;
    let namespace_of = |result: ResolveResult| match result {
        ResolveResult::Bound(namespace) => Some(namespace.0.to_string()),
        _ => None,
    };
    loop {
        let event = reader.read_event().map_err(|error| error.to_string())?;
        let text = match &event {
            Event::Text(text) => Some(text.xml10_content().into_owned()),
            Event::CData(data) => Some(data.xml10_content().into_owned()),
            Event::GeneralRef(reference) => Some(
                match reference
                    .resolve_char_ref()
                    .map_err(|error| error.to_string())?
                {
                    Some(character) => character.to_string(),
                    None => {
                        let name: &str = reference;
                        quick_xml::escape::resolve_predefined_entity(name)
                            .ok_or_else(|| format!("entity not found: &{name};"))?
                            .to_string()
                    }
                },
            ),
            _ => None,
        };
        if let Some(text) = text {
            match stack.last_mut() {
                Some(parent) => match parent.children.last_mut() {
                    Some(XmlNode::Text(previous)) => previous.push_str(&text),
                    _ => parent.children.push(XmlNode::Text(text)),
                },
                None if js_trim(&text).is_empty() && !matches!(event, Event::CData(_)) => {}
                None => return Err("Unexpected content outside root element".into()),
            }
            continue;
        }
        let is_empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(start) | Event::Empty(start) => {
                if stack.is_empty() && root.is_some() {
                    return Err("Unexpected content outside root element".into());
                }
                if stack.len() >= MAX_XML_DEPTH {
                    return Err("elements are nested too deeply".into());
                }
                let (namespace, local) = reader.resolver().resolve_element(start.name());
                let mut element = XmlElement {
                    namespace: namespace_of(namespace),
                    local: local.into_inner().to_string(),
                    attributes: Vec::new(),
                    children: Vec::new(),
                };
                for attribute in start.attributes() {
                    let attribute = attribute.map_err(|error| error.to_string())?;
                    let qualified = attribute.key.0;
                    if qualified == "xmlns" || qualified.starts_with("xmlns:") {
                        continue;
                    }
                    let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
                    element.attributes.push(XmlAttribute {
                        qualified: qualified.to_string(),
                        namespace: namespace_of(namespace),
                        local: local.into_inner().to_string(),
                        value: attribute
                            .normalized_value(XmlVersion::Implicit1_0)
                            .map_err(|error| error.to_string())?
                            .into_owned(),
                    });
                }
                if is_empty {
                    close(element, &mut stack, &mut root);
                } else {
                    stack.push(element);
                }
            }
            Event::End(_) => match stack.pop() {
                Some(element) => close(element, &mut stack, &mut root),
                None => return Err("unexpected end tag".into()),
            },
            Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err("unclosed xml tag(s)".into());
    }
    root.ok_or_else(|| "missing root element".into())
}

fn close(element: XmlElement, stack: &mut [XmlElement], root: &mut Option<XmlElement>) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(XmlNode::Element(element)),
        None => *root = Some(element),
    }
}

// ---------------------------------------------------------------------------
// Library

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredFile {
    id: String,
    name: String,
    path: String,
    size: u64,
    added_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl StoredFile {
    /// JS truthiness of `file.error`.
    fn failed(&self) -> bool {
        self.error.as_deref().is_some_and(|error| !error.is_empty())
    }
}

/// A library entry as the UI sees it: no path and no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextFile {
    pub id: String,
    pub name: String,
    /// File size in bytes at import (0 when it could not be read).
    pub size: u64,
    /// ISO time of the import.
    pub added_at: String,
    /// Why the document cannot be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Imported without error, and its text snapshot (or, for entries from
    /// before snapshots, the file) is still there.
    pub available: bool,
}

#[derive(Serialize)]
struct Source<'a> {
    name: &'a str,
    text: &'a str,
}

fn validate_size<'a>(texts: impl IntoIterator<Item = &'a str>, notes: &str) -> Result<(), String> {
    let total: usize = texts.into_iter().map(js_len).sum::<usize>() + js_len(notes);
    if total > MAX_CONTEXT_CHARACTERS {
        return Err("Context exceeds 120,000 characters. Remove documents or shorten the text before saving.".into());
    }
    Ok(())
}

/// Prepared off the UI thread. The single writer commits only if the library
/// has not changed and the request has not been cancelled since preparation.
pub struct PendingImport {
    write: Option<PreparedWrite>,
    files: Vec<ContextFile>,
}

impl PendingImport {
    pub fn commit(self) -> Result<Vec<ContextFile>, String> {
        if let Some(write) = self.write {
            write.commit()?;
        }
        Ok(self.files)
    }
}

/// The context library stored in one folder.
#[derive(Clone, Debug)]
pub struct ContextLibrary {
    dir: PathBuf,
}

impl ContextLibrary {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn files_path(&self) -> PathBuf {
        self.dir.join(CONTEXT_FILES_FILE)
    }

    fn text_path(&self) -> PathBuf {
        self.dir.join(CONTEXT_TEXT_FILE)
    }

    fn read(&self) -> Result<Vec<StoredFile>, String> {
        match fs::read(self.files_path()) {
            Ok(bytes) => serde_json::from_str(&String::from_utf8_lossy(&bytes))
                .map_err(|error| error.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write(&self, files: &[StoredFile]) -> Result<(), String> {
        let text = serde_json::to_string_pretty(files).map_err(|error| error.to_string())?;
        write_file_atomic(&self.files_path(), text.as_bytes())
    }

    /// `listContextFiles`.
    pub fn list(&self) -> Result<Vec<ContextFile>, String> {
        Ok(Self::metadata(self.read()?))
    }

    fn metadata(files: Vec<StoredFile>) -> Vec<ContextFile> {
        files.into_iter()
            .map(|file| ContextFile {
                available: !file.failed()
                    && (file.text.is_some() || Path::new(&file.path).exists()),
                id: file.id,
                name: file.name,
                size: file.size,
                added_at: file.added_at,
                error: file.error,
            })
            .collect()
    }

    /// `getContextText`: the shared notes, `""` when never saved.
    pub fn text(&self) -> Result<String, String> {
        match fs::read(self.text_path()) {
            Ok(bytes) => serde_json::from_str(&String::from_utf8_lossy(&bytes))
                .map_err(|error| error.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// `saveContextText`: store the shared notes if they fit with the documents.
    pub fn save_text(&self, text: &str) -> Result<String, String> {
        let files = self.read()?;
        validate_size(files.iter().filter_map(|file| file.text.as_deref()), text)?;
        let json = serde_json::to_string(text).map_err(|error| error.to_string())?;
        write_file_atomic(&self.text_path(), json.as_bytes())?;
        Ok(text.to_string())
    }

    /// `addContextFiles` with the chosen paths: snapshot each new file's text.
    /// A path already in the library is skipped. A file that cannot be read, or
    /// that would push the context over the limit, is still listed, with its
    /// error. The originals are never modified.
    pub fn add_paths(&self, paths: &[PathBuf]) -> Result<Vec<ContextFile>, String> {
        for path in paths {
            let key = document_key(path);
            if !self.has(&key)? {
                self.add(Document::read(&key))?;
            }
        }
        self.list()
    }

    /// Whether a document with this key is in the library.
    pub fn has(&self, key: &str) -> Result<bool, String> {
        Ok(self.read()?.iter().any(|file| file.path == key))
    }

    /// The second half of [`Self::add_paths`]: takes in a document that was read, at the end of the
    /// list. One that is already there, or is there meanwhile, is left out.
    pub fn add(&self, document: Document) -> Result<(), String> {
        self.prepare_add(document)?.commit().map(|_| ())
    }

    /// Prepare the snapshot and the lightweight list for the window in one pass.
    pub fn prepare_add(&self, document: Document) -> Result<PendingImport, String> {
        let mut files = self.read()?;
        if files.iter().any(|file| file.path == document.key) {
            return Ok(PendingImport { write: None, files: Self::metadata(files) });
        }
        let read = document.read.and_then(|(text, size)| {
            let texts = files
                .iter()
                .filter_map(|file| file.text.as_deref())
                .chain([text.as_str()]);
            match validate_size(texts, &self.text()?) {
                Ok(()) => Ok((Some(text), size, None)),
                Err(error) => Ok((None, size, Some(error))),
            }
        });
        let (text, size, error) = read.unwrap_or_else(|error| (None, 0, Some(error)));
        files.push(StoredFile {
            id: uuid::Uuid::new_v4().to_string(),
            name: document_name(&document.key),
            path: document.key,
            size,
            added_at: iso_string(now_ms())?,
            text,
            error,
        });
        let bytes = serde_json::to_vec_pretty(&files).map_err(|error| error.to_string())?;
        let write = prepare_write(&self.files_path(), &bytes)?;
        Ok(PendingImport { write: Some(write), files: Self::metadata(files) })
    }

    /// `getAgentContext`: a snapshot of every usable document (only those in
    /// `reference_ids` when given; an empty list keeps only the notes) plus the
    /// shared notes, as `Reference context (JSON sources):\n[...]\n\n`, or `""`
    /// when there is nothing. Entries without a snapshot are read from disk.
    pub fn agent_context(&self, reference_ids: Option<&[String]>) -> Result<String, String> {
        let files = self.read()?;
        let selected: Option<HashSet<&str>> =
            reference_ids.map(|ids| ids.iter().map(String::as_str).collect());
        let notes = self.text()?;
        let notes = js_trim(&notes);
        let mut loaded: Vec<(&str, String)> = Vec::new();
        for file in &files {
            if file.failed()
                || selected
                    .as_ref()
                    .is_some_and(|selected| !selected.contains(file.id.as_str()))
            {
                continue;
            }
            let text = match &file.text {
                Some(text) => text.clone(),
                None => extract_text(&file.path).map_err(|_| {
                    format!(
                        "Could not read context document \"{}\". Remove it and import it again.",
                        file.name
                    )
                })?,
            };
            loaded.push((file.name.as_str(), text));
        }
        validate_size(loaded.iter().map(|(_, text)| text.as_str()), notes)?;
        let mut sources: Vec<Source> = loaded
            .iter()
            .map(|(name, text)| Source { name, text })
            .collect();
        if !notes.is_empty() {
            sources.push(Source {
                name: "User notes",
                text: notes,
            });
        }
        if sources.is_empty() {
            return Ok(String::new());
        }
        let json = serde_json::to_string(&sources).map_err(|error| error.to_string())?;
        Ok(format!("Reference context (JSON sources):\n{json}\n\n"))
    }

    /// `removeContextFile`: forget a document (the original file stays).
    pub fn remove(&self, id: &str) -> Result<Vec<ContextFile>, String> {
        let files: Vec<StoredFile> = self
            .read()?
            .into_iter()
            .filter(|file| file.id != id)
            .collect();
        self.write(&files)?;
        self.list()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_import_never_replaces_newer_changes() {
        let dir = tempfile::tempdir().unwrap();
        let library = ContextLibrary::new(dir.path());
        library.add(Document::failed("first", "error")).unwrap();
        let pending = library.prepare_add(Document::failed("second", "error")).unwrap();
        let files = library.list().unwrap();
        assert_eq!(files.len(), 1);
        library.remove(&files[0].id).unwrap();
        drop(pending);
        assert!(library.list().unwrap().is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        let retried = library.prepare_add(Document::failed("second", "error")).unwrap().commit().unwrap();
        assert_eq!(retried.len(), 1);
        assert_eq!(retried, library.list().unwrap());
    }

    #[test]
    fn posix_normalize_matches_node() {
        for (input, expected) in [
            ("ppt/slides/slide1.xml", "ppt/slides/slide1.xml"),
            ("ppt/../../secrets.xml", "../secrets.xml"),
            ("ppt/slides/../slides/./a.xml", "ppt/slides/a.xml"),
            ("ppt//slides/a.xml", "ppt/slides/a.xml"),
            ("", "."),
            ("a/..", "."),
            ("a/../", "./"),
            ("/", "/"),
            ("/../a", "/a"),
            ("a/", "a/"),
        ] {
            assert_eq!(posix_normalize(input), expected, "{input:?}");
        }
    }

    #[test]
    fn xml_parser_resolves_namespaces_entities_and_rejects_malformed_input() {
        let root = parse_xml(r#"<?xml version="1.0"?><a:p xmlns:a="urn:a" xmlns:r="urn:r" r:id="x" plain="1"><a:t>A &amp; B &#65;<![CDATA[<c>]]></a:t><!-- skip --></a:p>"#).unwrap();
        assert_eq!(root.namespace.as_deref(), Some("urn:a"));
        assert_eq!(root.local, "p");
        assert_eq!(root.attribute_ns("urn:r", "id"), "x");
        assert_eq!(root.attribute("plain"), "1");
        assert_eq!(root.attribute("missing"), "");
        assert_eq!(root.text_content(), "A & B A<c>");
        for invalid in [
            "<slide><broken></slide>",
            "<a>",
            "",
            "text",
            "<a/><b/>",
            "<a/>tail",
            "<a>&nbsp;</a>",
            "<a b='1' b='2'/>",
            "</a>",
        ] {
            assert!(parse_xml(invalid).is_err(), "{invalid:?}");
        }
        assert!(parse_xml("\n<a/>\n").is_ok());
        assert!(parse_xml(&"<a>".repeat(MAX_XML_DEPTH + 1)).is_err());
    }

    #[test]
    fn decode_utf8_is_strict_and_drops_a_byte_order_mark() {
        assert_eq!(decode_utf8(b"\xEF\xBB\xBFtext".to_vec()).unwrap(), "text");
        assert_eq!(decode_utf8(vec![0xff]).unwrap_err(), INVALID_UTF8);
    }
}
