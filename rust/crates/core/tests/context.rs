//! Port of `tests/context.test.cjs` and of the context library test in
//! `tests/application.test.cjs`. The Electron file picker is replaced by
//! `add_paths`; a cancelled picker is `add_paths(&[])`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use copilot_core::context::{
    ContextLibrary, Document, MAX_CONTEXT_CHARACTERS, MAX_DOCUMENT_BYTES, document_key,
    extract_text,
};
use regex::Regex;
use serde_json::json;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures")
        .join(name)
}

fn rejects(path: &Path, pattern: &str) {
    let error = extract_text(path).expect_err(pattern);
    assert!(
        Regex::new(pattern).unwrap().is_match(&error),
        "{} -> {error:?} should match {pattern}",
        path.display()
    );
}

fn write_zip(path: &Path, entries: &BTreeMap<String, Vec<u8>>, method: CompressionMethod) {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, data) in entries {
        writer.start_file(name.as_str(), options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn extracts_real_pdf_and_docx_text_and_rejects_binary_empty_invalid_unsupported_and_oversized_documents()
 {
    assert!(
        extract_text(fixture("context.pdf"))
            .unwrap()
            .contains("PDF budget is 500 dollars")
    );
    assert!(
        extract_text(fixture("context.docx"))
            .unwrap()
            .contains("DOCX launch date is Friday")
    );
    let dir = tempfile::tempdir().unwrap();
    let long = "x".repeat(MAX_CONTEXT_CHARACTERS + 1);
    for (name, content, pattern) in [
        ("empty.txt", b"   ".to_vec(), "No readable text"),
        ("binary.txt", vec![0xff], "encoded data"),
        ("null.md", b"abc\0def".to_vec(), "UTF-8"),
        ("bad.pdf", b"not a pdf".to_vec(), "(?i)PDF"),
        ("bad.docx", b"not a zip".to_vec(), "(?i)zip"),
        ("old.doc", b"text".to_vec(), "Unsupported"),
        ("long.txt", long.into_bytes(), "context limit"),
    ] {
        let file = dir.path().join(name);
        fs::write(&file, content).unwrap();
        rejects(&file, pattern);
    }
    let huge = dir.path().join("huge.txt");
    fs::File::create(&huge)
        .unwrap()
        .set_len(MAX_DOCUMENT_BYTES + 1)
        .unwrap();
    rejects(&huge, "20 MB");
}

#[test]
fn extraction_messages_match_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let cases: [(&str, &[u8], &str); 5] = [
        (
            "empty.txt",
            b"   ",
            "No readable text found. Scanned PDFs need OCR before importing.",
        ),
        (
            "binary.txt",
            &[0xff],
            "The encoded data was not valid for encoding utf-8",
        ),
        ("null.md", b"abc\0def", "Use a UTF-8 text document."),
        ("bad.pdf", b"not a pdf", "Invalid PDF structure."),
        ("old.doc", b"text", "Unsupported document format."),
    ];
    for (name, content, message) in cases {
        let file = dir.path().join(name);
        fs::write(&file, content).unwrap();
        assert_eq!(extract_text(&file).unwrap_err(), message);
    }
    assert!(extract_text(dir.path().join("missing.txt")).is_err());
    let folder = dir.path().join("folder.txt");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        extract_text(&folder).unwrap_err(),
        "Choose a document file."
    );
    let long = dir.path().join("long.txt");
    fs::write(&long, "x".repeat(MAX_CONTEXT_CHARACTERS + 1)).unwrap();
    assert_eq!(
        extract_text(&long).unwrap_err(),
        "Document exceeds the 120,000-character context limit."
    );
    let bom = dir.path().join("bom.md");
    fs::write(&bom, b"\xEF\xBB\xBF  # Notes\n").unwrap();
    assert_eq!(extract_text(&bom).unwrap(), "# Notes");
    // Characters are counted in UTF-16 units: 60,001 emoji are 120,002 units.
    let wide = dir.path().join("wide.txt");
    fs::write(&wide, "😀".repeat(60_001)).unwrap();
    assert_eq!(
        extract_text(&wide).unwrap_err(),
        "Document exceeds the 120,000-character context limit."
    );

    let docx = dir.path().join("empty.docx");
    write_zip(
        &docx,
        &BTreeMap::from([("word/other.xml".to_string(), b"<a/>".to_vec())]),
        CompressionMethod::Stored,
    );
    assert_eq!(
        extract_text(&docx).unwrap_err(),
        "Invalid DOCX: no document content found."
    );
}

#[test]
fn word_documents_keep_paragraphs_tabs_and_breaks_and_skip_deleted_text() {
    let word = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.docx");
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="{word}"><w:body><w:p><w:r><w:t>One</w:t><w:tab/><w:t xml:space="preserve">two </w:t></w:r><w:del><w:r><w:t>gone</w:t></w:r></w:del><w:r><w:br/><w:t>three &amp; four</w:t></w:r></w:p><w:p><w:r><w:t>Next</w:t></w:r></w:p></w:body></w:document>"#
    );
    let entries = BTreeMap::from([
        ("word/document.xml".to_string(), document.into_bytes()),
        ("word/header1.xml".to_string(), format!(r#"<w:hdr xmlns:w="{word}"><w:p><w:r><w:t>Header</w:t></w:r></w:p></w:hdr>"#).into_bytes()),
        ("word/comments.xml".to_string(), format!(r#"<w:comments xmlns:w="{word}"><w:p><w:r><w:t>Hidden</w:t></w:r></w:p></w:comments>"#).into_bytes()),
    ]);
    write_zip(&file, &entries, CompressionMethod::Deflated);
    assert_eq!(
        extract_text(&file).unwrap(),
        "One\ttwo \nthree & four\nNext\n\nHeader"
    );

    let mut doctype = entries.clone();
    doctype.insert(
        "word/document.xml".into(),
        b"<!doctype w [<!ENTITY x \"y\">]><w/>".to_vec(),
    );
    write_zip(&file, &doctype, CompressionMethod::Stored);
    assert_eq!(
        extract_text(&file).unwrap_err(),
        "DOCX XML must not contain a document type declaration."
    );
    let mut large = entries;
    large.insert(
        "word/document.xml".into(),
        vec![b' '; MAX_DOCUMENT_BYTES as usize + 1],
    );
    write_zip(&file, &large, CompressionMethod::Deflated);
    assert_eq!(
        extract_text(&file).unwrap_err(),
        "Expanded DOCX content exceeds 20 MB."
    );
}

#[test]
fn mixed_sources_and_direct_text_survive_reload_combine_together_and_disappear_when_removed_or_cleared()
 {
    let dir = tempfile::tempdir().unwrap();
    let mut paths = vec![fixture("context.pdf"), fixture("context.docx")];
    for (name, text) in [
        ("notes.txt", "TXT owner is Lee"),
        ("brief.md", "# Markdown milestone"),
        ("data.csv", "name,value\nCSV,42"),
        ("data.json", r#"{"JSON":"approved"}"#),
        ("empty.txt", ""),
    ] {
        let file = dir.path().join(name);
        fs::write(&file, text).unwrap();
        paths.push(file);
    }
    let library = ContextLibrary::new(dir.path());
    library.save_text("Direct note: customer is Acme").unwrap();
    let mut selection = paths.clone();
    selection.push(paths[0].clone());
    let entries = library.add_paths(&selection).unwrap();
    assert_eq!(entries.len(), 7);
    assert_eq!(entries.iter().filter(|file| file.available).count(), 6);
    assert!(
        entries
            .last()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("No readable text")
    );
    let listed = serde_json::to_value(&entries).unwrap();
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .all(|file| file.get("path").is_none() && file.get("text").is_none())
    );

    let library = ContextLibrary::new(dir.path());
    assert_eq!(library.text().unwrap(), "Direct note: customer is Acme");
    let context = library.agent_context(None).unwrap();
    for fragment in [
        "PDF budget",
        "DOCX launch",
        "TXT owner",
        "Markdown milestone",
        "CSV",
        "JSON",
        "customer is Acme",
    ] {
        assert!(context.contains(fragment), "{fragment}");
    }
    assert!(!context.contains("empty.txt"));
    assert_eq!(library.add_paths(&[]).unwrap(), library.list().unwrap());
    library.remove(&entries[0].id).unwrap();
    library.save_text("").unwrap();
    let next = library.agent_context(None).unwrap();
    assert!(!next.contains("PDF budget"));
    assert!(!next.contains("customer is Acme"));
    assert!(paths[0].exists());
    // `saveContextText({ text: 'invalid' })` cannot be expressed: `save_text` takes a `&str`.
    assert!(
        library
            .save_text(&"x".repeat(MAX_CONTEXT_CHARACTERS))
            .unwrap_err()
            .contains("exceeds")
    );
    assert_eq!(library.text().unwrap(), "");
}

#[test]
fn size_limits_reject_only_the_overflowing_import_and_legacy_references_remain_readable() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    fs::write(&first, "a".repeat(70_000)).unwrap();
    fs::write(&second, "b".repeat(60_000)).unwrap();
    let library = ContextLibrary::new(dir.path());
    let files = library.add_paths(&[first.clone(), second.clone()]).unwrap();
    assert!(files[0].available);
    assert!(!files[1].available);
    assert_eq!(
        files[1].error.as_deref(),
        Some(
            "Context exceeds 120,000 characters. Remove documents or shorten the text before saving."
        )
    );
    assert!(
        library
            .agent_context(None)
            .unwrap()
            .contains(&"a".repeat(100))
    );
    let legacy = json!([{ "id": "legacy", "name": "first.txt", "path": first.to_string_lossy(), "size": 70_000, "addedAt": "2026-11-28T12:00:00.000Z" }]);
    fs::write(dir.path().join("context-files.json"), legacy.to_string()).unwrap();
    assert!(
        library
            .agent_context(None)
            .unwrap()
            .contains(&"a".repeat(100))
    );
    fs::remove_file(&first).unwrap();
    assert!(!library.list().unwrap()[0].available);
    let error = library.agent_context(None).unwrap_err();
    assert!(
        Regex::new("first.txt.*import it again")
            .unwrap()
            .is_match(&error),
        "{error}"
    );
    assert_eq!(
        error,
        "Could not read context document \"first.txt\". Remove it and import it again."
    );
}

#[test]
fn reading_first_and_adding_later_gives_the_same_library() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: String| {
        let path = dir.path().join(name);
        fs::write(&path, text).unwrap();
        path
    };
    let half = MAX_CONTEXT_CHARACTERS / 2 + 1;
    let paths = [
        write("first.txt", "x".repeat(half)),
        write("too-much.txt", "y".repeat(half)),
        write("empty.txt", " ".into()),
        write("last.md", "Budget: 500 dollars".into()),
        dir.path().join("missing.txt"),
    ];
    let at_once = ContextLibrary::new(dir.path().join("at-once"));
    at_once.add_paths(&paths).unwrap();
    let in_steps = ContextLibrary::new(dir.path().join("in-steps"));
    let keys = paths.each_ref().map(|path| document_key(path));
    let read = keys.each_ref().map(|key| Document::read(key));
    for document in read {
        in_steps.add(document).unwrap();
    }
    let plain = |library: &ContextLibrary| {
        let files = library.list().unwrap();
        let plain = files
            .into_iter()
            .map(|f| (f.name, f.size, f.available, f.error));
        plain.collect::<Vec<_>>()
    };
    assert_eq!(plain(&in_steps), plain(&at_once));
    assert_eq!(plain(&in_steps).len(), 5);

    // One that was removed while another was read stays away, and no file is in it twice.
    let late = Document::read(&keys[3]);
    in_steps
        .remove(&in_steps.list().unwrap()[0].id.clone())
        .unwrap();
    in_steps.add(late).unwrap();
    assert!(!in_steps.has(&keys[0]).unwrap() && in_steps.has(&keys[3]).unwrap());
    assert_eq!(in_steps.list().unwrap().len(), 4);
    in_steps
        .add(Document::failed(&keys[0], "Could not read this document."))
        .unwrap();
    let last = in_steps.list().unwrap().pop().unwrap();
    assert_eq!(
        (last.name.as_str(), last.available, last.error.as_deref()),
        ("first.txt", false, Some("Could not read this document."))
    );
}

#[test]
fn mode_references_restrict_document_context_and_preserve_shared_notes() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    fs::write(&first, "Engineering deadline on Friday").unwrap();
    fs::write(&second, "Sales review on Monday").unwrap();
    let library = ContextLibrary::new(dir.path());
    let files = library.add_paths(&[first, second]).unwrap();
    let (included, excluded) = (files[0].id.clone(), files[1].id.clone());
    library.save_text("Shared agenda").unwrap();
    let scoped = library
        .agent_context(Some(std::slice::from_ref(&included)))
        .unwrap();
    assert!(scoped.contains("Engineering deadline"));
    assert!(scoped.contains("Shared agenda"));
    assert!(!scoped.contains("Sales review"));
    assert!(
        library
            .agent_context(Some(&[excluded]))
            .unwrap()
            .contains("Sales review")
    );
    let none = library.agent_context(Some(&[])).unwrap();
    assert!(!none.contains("Sales review") && !none.contains("Engineering deadline"));
    assert_eq!(
        none,
        "Reference context (JSON sources):\n[{\"name\":\"User notes\",\"text\":\"Shared agenda\"}]\n\n"
    );
    assert!(
        library
            .agent_context(None)
            .unwrap()
            .contains("Sales review")
    );
    library.remove(&included).unwrap();
    assert!(
        !library
            .agent_context(Some(&[included]))
            .unwrap()
            .contains("Engineering deadline")
    );
    library.save_text("  ").unwrap();
    assert_eq!(library.agent_context(Some(&[])).unwrap(), "");
}

#[test]
fn context_library_saves_snapshots_deduplicates_imports_and_leaves_originals_intact() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("notes.txt");
    fs::write(&source, "Private meeting notes").unwrap();
    let library = ContextLibrary::new(dir.path());
    let files = library
        .add_paths(&[source.clone(), source.clone()])
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "notes.txt");
    assert!(files[0].available);
    assert_eq!(files[0].size, 21);
    let listed = serde_json::to_value(&files[0]).unwrap();
    assert!(listed.get("path").is_none());
    assert!(listed.get("text").is_none());
    let stored = fs::read_to_string(dir.path().join("context-files.json")).unwrap();
    assert!(stored.contains("Private meeting notes"));
    assert!(stored.starts_with("[\n  {\n    \"id\": "), "{stored}");
    let moved = dir.path().join("notes.txt.moved");
    fs::rename(&source, &moved).unwrap();
    assert!(library.list().unwrap()[0].available);
    assert!(
        library
            .agent_context(None)
            .unwrap()
            .contains("Private meeting notes")
    );
    assert_eq!(library.remove(&files[0].id).unwrap(), Vec::new());
    assert!(moved.exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("context-files.json")).unwrap(),
        "[]"
    );
    assert_eq!(library.save_text("notes").unwrap(), "notes");
    assert_eq!(
        fs::read_to_string(dir.path().join("context-text.json")).unwrap(),
        "\"notes\""
    );
}

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

#[test]
fn powerpoint_references_follow_presentation_order_and_preserve_readable_text_without_notes_or_hidden_zip_parts()
 {
    let dir = tempfile::tempdir().unwrap();
    let mut entries = BTreeMap::new();
    entries.insert(
        "ppt/presentation.xml".to_string(),
        format!(r#"<p:presentation xmlns:p="urn:presentation" xmlns:r="{OFFICE}"><p:sldIdLst><p:sldId id="1" r:id="second"/><p:sldId id="2" r:id="first"/></p:sldIdLst></p:presentation>"#).into_bytes(),
    );
    entries.insert(
        "ppt/_rels/presentation.xml.rels".to_string(),
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="first" Type="{OFFICE}/slide" Target="slides/slide1.xml"/><Relationship Id="second" Type="{OFFICE}/slide" Target="/ppt/slides/slide10.xml"/></Relationships>"#).into_bytes(),
    );
    entries.insert(
        "ppt/slides/slide1.xml".to_string(),
        format!(r#"<a:p xmlns:a="{DRAWING}"><a:r><a:t>Budget is $500</a:t></a:r><a:br/><a:r><a:t>Approved</a:t></a:r></a:p>"#).into_bytes(),
    );
    entries.insert(
        "ppt/slides/slide10.xml".to_string(),
        format!(r#"<a:p xmlns:a="{DRAWING}"><a:r><a:t>Launch </a:t></a:r><a:r><a:t>Friday &amp; Monday</a:t></a:r></a:p>"#).into_bytes(),
    );
    entries.insert(
        "ppt/notesSlides/notesSlide1.xml".to_string(),
        b"<secret>Do not include notes</secret>".to_vec(),
    );
    entries.insert(
        "ppt/slides/slide99.xml".to_string(),
        b"<secret>Unlisted slide</secret>".to_vec(),
    );
    let file = dir.path().join("brief.PPTX");
    write_zip(&file, &entries, CompressionMethod::Deflated);
    assert_eq!(
        extract_text(&file).unwrap(),
        "Slide 1\nLaunch Friday & Monday\n\nSlide 2\nBudget is $500\nApproved"
    );
    entries.insert(
        "ppt/slides/slide10.xml".to_string(),
        br#"<!DOCTYPE slide [<!ENTITY x "bad">]><slide/>"#.to_vec(),
    );
    write_zip(&file, &entries, CompressionMethod::Deflated);
    rejects(&file, "document type");
    entries.insert(
        "ppt/slides/slide10.xml".to_string(),
        format!(
            r#"<a:p xmlns:a="{DRAWING}"><a:t>{}</a:t></a:p>"#,
            "x".repeat(MAX_CONTEXT_CHARACTERS + 1)
        )
        .into_bytes(),
    );
    write_zip(&file, &entries, CompressionMethod::Deflated);
    rejects(&file, "context limit");
    entries.insert(
        "ppt/slides/slide10.xml".to_string(),
        vec![b' '; MAX_DOCUMENT_BYTES as usize + 1],
    );
    write_zip(&file, &entries, CompressionMethod::Deflated);
    rejects(&file, "Expanded PPTX");
    assert_eq!(
        extract_text(&file).unwrap_err(),
        "Expanded PPTX content exceeds 20 MB."
    );
}

#[test]
fn powerpoint_rejects_unresolved_external_invalid_and_textless_slides() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("brief.pptx");
    let mut entries = BTreeMap::new();
    entries.insert(
        "ppt/presentation.xml".to_string(),
        format!(r#"<p:presentation xmlns:p="urn:presentation" xmlns:r="{OFFICE}"><p:sldId r:id="s1"/></p:presentation>"#).into_bytes(),
    );
    let messages = [
        "Invalid PPTX slide relationship.",
        "Invalid PPTX: unresolved slide relationship.",
        "Invalid PPTX: missing ppt/slides/missing.xml.",
    ];
    for (target, message) in [
        r#"Target="../../secrets.xml""#,
        r#"Target="https://example.com/slide.xml" TargetMode="External""#,
        r#"Target="slides/missing.xml""#,
    ]
    .into_iter()
    .zip(messages)
    {
        entries.insert(
            "ppt/_rels/presentation.xml.rels".to_string(),
            format!(r#"<Relationships><Relationship Id="s1" Type="{OFFICE}/slide" {target}/></Relationships>"#).into_bytes(),
        );
        write_zip(&file, &entries, CompressionMethod::Stored);
        rejects(&file, "Invalid PPTX");
        assert_eq!(extract_text(&file).unwrap_err(), message);
    }
    entries.insert("ppt/slides/missing.xml".to_string(), b"<slide/>".to_vec());
    write_zip(&file, &entries, CompressionMethod::Stored);
    rejects(&file, "No readable text");
    entries.insert(
        "ppt/slides/missing.xml".to_string(),
        b"<slide><broken></slide>".to_vec(),
    );
    write_zip(&file, &entries, CompressionMethod::Stored);
    assert!(extract_text(&file).is_err());

    entries.insert(
        "ppt/presentation.xml".to_string(),
        b"<presentation/>".to_vec(),
    );
    write_zip(&file, &entries, CompressionMethod::Stored);
    assert_eq!(
        extract_text(&file).unwrap_err(),
        "Invalid PPTX: no slides found."
    );
    entries.remove("ppt/presentation.xml");
    write_zip(&file, &entries, CompressionMethod::Stored);
    assert_eq!(
        extract_text(&file).unwrap_err(),
        "Invalid PPTX: missing ppt/presentation.xml."
    );
}

#[test]
fn source_code_references_retain_utf8_contents_and_reject_binary_content() {
    let dir = tempfile::tempdir().unwrap();
    for extension in ["ts", "tsx", "py", "swift", "sql", "yaml"] {
        let file = dir.path().join(format!("reference.{extension}"));
        fs::write(
            &file,
            "const project = \"São Paulo\";\n  // preserve indentation",
        )
        .unwrap();
        assert_eq!(
            extract_text(&file).unwrap(),
            "const project = \"São Paulo\";\n  // preserve indentation"
        );
        fs::write(&file, [0, 1, 2]).unwrap();
        rejects(&file, "UTF-8");
    }
}
